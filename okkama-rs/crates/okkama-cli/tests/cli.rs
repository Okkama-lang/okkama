//! Behaviour of the `okkama` binary: commands, options, streams and exit
//! codes.
mod tree;

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const HELLO: &str = "module app v1.0.0;\n\nmain() is int {\n    0;\n}\n";

use tree::{okkama, std_dir};

fn run(args: &[&str]) -> Output {
    okkama().args(args).output().expect("run okkama")
}

fn run_stdin(args: &[&str], input: &[u8]) -> Output {
    run_stdin_engine(args, input, &std::env::var("SPARROW_CORE_INTERPRET").unwrap_or_default())
}

fn run_stdin_engine(args: &[&str], input: &[u8], interpret: &str) -> Output {
    let mut child = okkama()
        .env("SPARROW_CORE_INTERPRET", interpret)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn okkama");
    // A usage error exits before reading stdin: the write may then meet a
    // closed pipe, which the exit status and stderr already report.
    let _ = child.stdin.take().unwrap().write_all(input);
    child.wait_with_output().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// #1692: an argument is bytes. The program gets them as given; the tool itself reports an option or a file it cannot
/// read as text like any other unknown one.
#[cfg(unix)]
#[test]
fn arguments_that_are_not_utf8_reach_the_program_as_bytes() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let source = TempFile::new("raw-arguments.ok", b"module app v1.0.0;\n\n\
        import \"cli/arguments\" take ProcessArguments;\nimport \"io/stdout\" take Stdout;\n\n\
        main() is int {\n    let arguments = ProcessArguments();\n    Stdout().write(arguments.first());\n    \
        Stdout().write(arguments.last());\n    return arguments.size();\n}\n");
    let bytecode = TempFile::absent("raw-arguments.spb");
    let built = run(&["build", source.path(), "-o", bytecode.path()]);
    assert!(built.status.success(), "{}", stderr(&built));
    let raw = OsStr::from_bytes(b"\xff\xfe=1");
    for command in [&["run", source.path()][..], &["run", source.path(), "--"], &["exec", bytecode.path()]] {
        let output = okkama().args(command).arg(raw).arg("\u{e9}").output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{command:?}: {}", stderr(&output));
        assert_eq!(output.stdout, b"\xff\xfe=1\xc3\xa9", "{command:?}");
    }
    let missing = OsStr::from_bytes(b"/nonexistent/\xff.ok");
    assert_eq!(okkama().arg(raw).output().unwrap().status.code(), Some(2));
    for command in [&[][..], &["run"], &["exec"], &["check"]] {
        let output = okkama().args(command).arg(missing).output().unwrap();
        assert_eq!(output.status.code(), Some(3), "{command:?}: {}", stderr(&output));
        assert!(stderr(&output).contains('\u{fffd}'), "{command:?}: {}", stderr(&output));
    }
}

/// #1692, #1695: a command of `cli` reports an argument that is not UTF-8 as a mistake in the command line.
#[cfg(unix)]
#[test]
fn a_command_reports_an_argument_that_is_not_utf8() {
    use std::os::unix::ffi::OsStrExt;
    let source = TempFile::new("raw-command.ok", br#"module app v1.0.0;

import "cli" take CliCommand, CliFailure, Operand, OperandCount;
import "io/stdout" take Stdout;

main() is int {
    let cat = CliCommand(
        name: "cat",
        summary: "Print files",
        operands: [Operand(name: "FILE", count: OperandCount.repeated)]
    );
    try {
        cat.invocation().texts("FILE").size();
    }
    catch CliFailure.mistake(report, index) {
        Stdout().write(report);
        10 + index;
    };
}
"#);
    let raw = std::ffi::OsStr::from_bytes(b"\xff.txt");
    let output = okkama().args(["run", source.path(), "a.txt"]).arg(raw).output().unwrap();
    assert_eq!(output.status.code(), Some(11), "{}{}", stdout(&output), stderr(&output));
    assert!(stdout(&output).starts_with("cat: argument 2 is not UTF-8 text\n"), "{}", stdout(&output));
}

/// A temporary file that is removed when dropped.
struct TempFile(PathBuf);

impl TempFile {
    fn new(name: &str, contents: &[u8]) -> TempFile {
        let path = std::env::temp_dir().join(format!(
            "okkama-cli-test-{}-{}-{name}",
            std::process::id(),
            name.len()
        ));
        std::fs::write(&path, contents).unwrap();
        TempFile(path)
    }

    fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }

    fn absent(name: &str) -> TempFile {
        let file = Self::new(name, b"");
        std::fs::remove_file(&file.0).unwrap();
        file
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn example(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name);
    path.to_str().unwrap().to_string()
}

#[test]
fn native_stdio_preserves_bytes_in_source_and_bytecode_runs() {
    let source = TempFile::new(
        "native-stdio.ok",
        br#"module app v1.0.0;
        import "runtime/stdio" take stdout_write, stderr_write, stdin_read, stdin_read_line;
        main() is int {
            let first = stdin_read_line();
            let middle = stdin_read(2);
            let tail = stdin_read_line();
            stdout_write(first); stdout_write(middle); stdout_write(tail);
            stdout_write(@byte(0, 255)); stderr_write(@byte(69, 10)); 0;
        }"#,
    );
    let bytecode = TempFile::absent("native-stdio.spb");
    let input = b"one\r\nabtail\n";
    let expected = [input.as_slice(), &[0, 255]].concat();
    let source_run = run_stdin(&["run", source.path()], input);
    assert_eq!(source_run.status.code(), Some(0), "{}", stderr(&source_run));
    assert_eq!(source_run.stdout, expected);
    assert_eq!(source_run.stderr, b"E\n");
    let build = run_stdin(
        &[
            "build",
            source.path(),
            "-o",
            bytecode.path(),
        ],
        b"",
    );
    assert!(build.status.success(), "{}", stderr(&build));
    let vm = run_stdin(&["exec", bytecode.path()], input);
    assert_eq!(vm.status.code(), Some(0), "{}", stderr(&vm));
    assert_eq!(vm.stdout, expected);
    assert_eq!(vm.stderr, b"E\n");
}

#[test]
fn standard_stdout_uses_real_native_providers_on_sparrow() {
    let source = TempFile::new("stdlib-stdout.ok", "module app v1.0.0; import \"io/stdout\" take Stdout, Stderr; main() is int { Stdout().writeln(\"Aé🙂\"); Stderr().write(\"error\"); 0; }".as_bytes());
    let output = run_stdin(&["run", source.path()], b"");
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), "Aé🙂\n");
    assert_eq!(stderr(&output), "error");
}

#[test]
fn ocs_runs_report_execution_and_limitations_without_java() {
    let source = TempFile::new("ocs-native.ok", HELLO.as_bytes());
    let request = TempFile::new("ocs-request.json", b"");
    let response = TempFile::new("ocs-response.json", b"");
    std::fs::write(
        &request.0,
        format!(
            "{{\"mode\":\"run\",\"sources\":[{}],\"args\":[]}}",
            format_args!("{:?}", source.path())
        ),
    )
    .unwrap();
    for (body, outcome, code) in [
        ("6 * 7;", "completed", 42),
        ("256;", "failed", 1),
        ("7 % 0;", "failed", 1),
        ("panic \"stop\";", "failed", 1),
        ("if -7 % 3 == -1 { 42; } else { 0; }", "completed", 42),
        (
            "let x = 1.5; if x * 2.0 == 3.0 { 42; } else { 0; }",
            "completed",
            42,
        ),
        ("let b is int = \"world\"; 0;", "rejected", 1),
    ] {
        std::fs::write(
            &source.0,
            format!("module app v1.0.0; main() is int {{ {body} }}"),
        )
        .unwrap();
        let output = okkama()
            .args([
                "--ocs-request",
                request.path(),
                "--ocs-response",
                response.path(),
            ])
            .env("PATH", "")
            .output()
            .unwrap();
        let reply = std::fs::read_to_string(&response.0).unwrap();
        assert_eq!(output.status.code(), Some(code), "{reply}");
        assert!(
            reply.contains(&format!("\"outcome\": \"{outcome}\"")),
            "{reply}"
        );
        assert!(output.stdout.is_empty());
        if body.starts_with("panic ") {
            assert!(reply.contains("\"category\": \"panic\""), "{reply}");
            assert!(reply.contains("Panic: stop"), "{reply}");
        }
        if outcome == "completed" {
            assert!(reply.contains("\"exit_status\": 42"));
            assert!(output.stderr.is_empty());
        }
    }
}

/// #1017: in a request, a high surrogate escape followed by an escape that is
/// not a low one becomes U+FFFD and the second escape stands on its own; the
/// debug build panicked on the unchecked subtraction before.
#[test]
fn ocs_request_with_an_unpaired_high_surrogate_is_read() {
    let source = TempFile::new("\u{FFFD}A-ocs-surrogate.ok", HELLO.as_bytes());
    let slash = '\\';
    let escaped = format!("{slash}uD800{slash}u0041");
    let path = source.path().replace("\u{FFFD}A", &escaped);
    let request = TempFile::new("ocs-surrogate-request.json", format!("{{\"mode\":\"parse\",\"sources\":[\"{path}\"]}}").as_bytes());
    let response = TempFile::absent("ocs-surrogate-response.json");
    let output = run(&["--ocs-request", request.path(), "--ocs-response", response.path()]);
    let reply = std::fs::read_to_string(&response.0).unwrap_or_default();
    assert_eq!(output.status.code(), Some(0), "{}{reply}", stderr(&output));
    assert!(reply.contains("\"outcome\": \"accepted\""), "the file was found and parsed: {reply}");
}

#[test]
fn ocs_capabilities_report_sparrow_with_every_mode() {
    // One engine (Tweed): the OCS adapter reports Sparrow, which runs the whole language, test mode included.
    let output = okkama().arg("--ocs-capabilities").output().unwrap();
    assert!(output.status.success());
    assert!(stdout(&output).contains("\"engine\": \"sparrow\""));
    for mode in ["\"parse\"", "\"check\"", "\"run\"", "\"test\""] {
        assert!(stdout(&output).contains(mode), "{mode}");
    }
}

#[test]
fn sparrow_build_and_exec_need_neither_source_nor_java() {
    let artifact = TempFile::absent("sparrow-roundtrip.spb");
    let output = run_stdin(
        &["build", "-", "-o", artifact.path()],
        b"module app v1.0.0; main() is int { let a = 20; a + 22; }",
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(std::fs::read(&artifact.0).unwrap().starts_with(b"SPRW"));
    let output = okkama()
        .args(["exec", artifact.path()])
        .env("PATH", "")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(42), "{}", stderr(&output));
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}

/// One engine (Tweed, 2026-11-20): every form of `run` executes on Sparrow, and a stale `OKKAMA_ENGINE` in the
/// environment changes nothing. Sparrow's statistics tell it ran.
#[test]
fn every_run_form_executes_on_sparrow_whatever_the_environment() {
    let source = TempFile::new(
        "default-engine.ok",
        br#"module app v1.0.0; main() is int { 0; } test "default" { test.ok(true); }"#,
    );
    for prefix in [&[][..], &["run"][..], &["run", "-t"][..], &["-t"][..]] {
        for environment in [None, Some(""), Some("typo"), Some("ir"), Some("jvm")] {
            let mut command = okkama();
            command.args(prefix).arg(source.path()).env("SPARROW_CORE_STATS", "1").env_remove("OKKAMA_ENGINE");
            if let Some(engine) = environment {
                command.env("OKKAMA_ENGINE", engine);
            }
            let output = command.output().unwrap();
            assert!(output.status.success(), "{prefix:?}, env={environment:?}: {}", stderr(&output));
            assert!(stderr(&output).contains("heap bytes allocated"), "{prefix:?}, env={environment:?}");
            if prefix.contains(&"-t") {
                assert!(stdout(&output).contains("--- PASS: default"), "{}", stdout(&output));
            }
        }
    }
}

#[test]
fn run_executes_source_in_process_without_java() {
    let source = TempFile::new(
        "in-process.ok",
        b"module app v1.0.0; main() is int { 6 * 7; }",
    );
    // `run` — Sparrow в процессе: java не нужна, на PATH ничего нет.
    let output = okkama()
        .args(["run", source.path()])
        .env("PATH", "")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(42), "{}", stderr(&output));
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
    let output = run_stdin(
        &["run", "-"],
        b"module app v1.0.0; main() is int { let xs = [[1, 2], [40]]; xs[0][1] + xs[1][0]; }",
    );
    assert_eq!(output.status.code(), Some(42), "{}", stderr(&output));
    let output = run_stdin(
        &["run", "-"],
        b"module app v1.0.0; main() is int { let xs = [1]; xs[2]; }",
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).starts_with("RuntimeError: Array index out of bounds: index 2, length 1\n"), "{}", stderr(&output));
}

/// A run without `main` is refused before anything executes (#1436, owner
/// 2026-12-12), on Sparrow's JIT and interpreter alike; `check` of the same
/// importable module passes and `run -t` runs its tests.
#[test]
fn a_run_without_main_is_a_semantic_error() {
    let source = TempFile::new(
        "no-main.ok",
        b"module app v1.0.0;\nobject Marker { Marker(); }\ntest \"marker\" { Marker(); test.ok(true); }\n",
    );
    let expected = format!("{}: semantic error: Program requires main() declaration\n", source.path());
    for interpret in [false, true] {
        let mut command = okkama();
        command.args(["run", source.path()]);
        if interpret {
            command.env("SPARROW_CORE_INTERPRET", "1");
        }
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
        assert!(output.stdout.is_empty());
        assert_eq!(stderr(&output), expected);
    }
    let checked = run(&["check", source.path()]);
    assert_eq!(checked.status.code(), Some(0), "{}", stderr(&checked));
    let tested = run(&["run", "-t", source.path()]);
    assert_eq!(tested.status.code(), Some(0), "{}", stderr(&tested));
    assert!(stdout(&tested).contains("--- PASS: marker"), "{}", stdout(&tested));
    // An object's own `main` is an action, not the entry point.
    let inner = run_stdin(&["run", "-"], b"module app v1.0.0; object M { M(); main() is int { 0; } }");
    assert_eq!(inner.status.code(), Some(1));
    assert!(stderr(&inner).contains("semantic error: Program requires main() declaration"), "{}", stderr(&inner));
}

#[test]
fn skipped_and_filtered_tests_report_their_outcomes() {
    // #277: a test among hidden actions is an object test; `test.skip` ends its
    // test past any `catch` and does not fail the run unless an assertion
    // failed first; `--filter` keeps the tests whose names contain a text.
    let source = TempFile::new(
        "skip.ok",
        b"module app v1.0.0;\n\
          object Account {\n\
              Account();\n\
              test \"public\" { test.ok(true); }\n\
              hidden helper() is int { 1; }\n\
              test \"among private\" { test.ok(true); }\n\
          }\n\
          test \"skipped\" { test.skip(\"not today\"); test.ok(false); }\n\
          test \"through catch\" { try { test.skip(\"uncaught\"); } catch e is Error { test.fail(\"caught\"); } }\n\
          test \"failed first\" { test.is(1, 2); test.skip(\"too late\"); }\n",
    );
    let output = run(&["run", "-t", source.path()]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "=== RUN   Account :: public\n--- PASS: Account :: public\n\
         === RUN   Account :: among private\n--- PASS: Account :: among private\n\
         === RUN   skipped\n--- SKIP: skipped\n    not today\n\
         === RUN   through catch\n--- SKIP: through catch\n    uncaught\n\
         === RUN   failed first\n--- FAIL: failed first\n    expected 2, got 1\nFAIL\n"
    );
    let output = run(&[
        "run", "-t", "--filter", "skip", "--filter", "private", source.path(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "=== RUN   Account :: among private\n--- PASS: Account :: among private\n\
         === RUN   skipped\n--- SKIP: skipped\n    not today\nPASS\n"
    );
    // A filter that selects nothing keeps its existing error behaviour
    // (owner's #339 review): exit 1, not the runner's 4.
    let output = run(&["run", "-t", "--filter", "nothing", source.path()]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stderr(&output), "okkama: no test name contains \"nothing\"\n");
    let output = run(&["run", "--filter", "skip", source.path()]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("--filter selects tests: use it with -t"));
}

/// #1280: `run -t` reads its options before the file only, and its tests take
/// no program arguments, so an argument after the files is refused instead of
/// being dropped (`--filter` there ran every test).
#[test]
fn a_test_run_refuses_arguments_after_its_files() {
    let source = TempFile::new(
        "after.ok",
        b"module app v1.0.0;\nmain() is int { 7; }\n\
          test \"chosen\" { test.ok(true); }\ntest \"other\" { test.ok(true); }\n",
    );
    let before = run(&["run", "-t", "--filter", "chosen", source.path()]);
    assert_eq!(before.status.code(), Some(0), "{}", stderr(&before));
    assert_eq!(stdout(&before), "=== RUN   chosen\n--- PASS: chosen\nPASS\n");
    for (after, message) in [
        (&["--filter", "chosen"][..], "`--filter` after the file is not read: with -t, options go before the file"),
        (&["--seed", "3"], "`--seed` after the file is not read"),
        (&["--report", "json"], "`--report` after the file is not read"),
        (&["--workers", "2"], "`--workers` after the file is not read"),
        (&["--", "--filter", "chosen"], "`--filter` after the file is not read"),
        (&["missing.ok"], "`missing.ok` is not a file: with -t, every argument after the first file is a module file"),
        (&["word"], "`word` after the file: a test run takes no program arguments"),
    ] {
        let mut args = vec!["run", "-t", source.path()];
        args.extend_from_slice(after);
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {}", stderr(&output));
        assert!(stdout(&output).is_empty(), "{args:?}: no test runs: {}", stdout(&output));
        assert!(stderr(&output).contains(message), "{args:?}: {}", stderr(&output));
    }
    // A trailing `--` alone gives no argument; without -t, what follows the
    // file stays the program's.
    let output = run(&["run", "-t", source.path(), "--"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let output = run(&["run", source.path(), "--filter", "chosen"]);
    assert_eq!(output.status.code(), Some(7), "{}", stderr(&output));
    // The help names the order.
    let help = stdout(&run(&["help", "run"]));
    assert!(help.contains("Options go before FILE; after it come only the"), "{help}");
}

const REPORTED: &str = "module app v1.0.0;\n\
    import \"random\" take PcgRandom;\n\
    import \"io/stdout\" take Stdout;\n\
    test \"first\" { test.ok(true); }\n\
    test \"second <&>\" { Stdout().writeln(\"printed by second\"); test.is(\"a\\\"b\", \"c\"); }\n\
    test \"third\" { test.skip(\"not 'today'\"); }\n\
    test \"fourth\" { test.is(PcgRandom(7).bytes(3), [byte(215), byte(136), byte(231)]); }\n";

fn run_with_std(args: &[&str]) -> Output {
    okkama().args(args).output().expect("run okkama")
}

/// #339: one report of a run, shown as people read it (the default), as one
/// JSON document or as JUnit XML; machine formats own stdout. Tests are listed
/// in declaration order, and a seed orders the run reproducibly.
#[test]
fn test_reports_list_every_test_and_a_seed_orders_the_run() {
    let source = TempFile::new("reported.ok", REPORTED.as_bytes());
    let human = run_with_std(&["run", "-t", source.path()]);
    assert_eq!(human.status.code(), Some(1), "{}", stderr(&human));
    assert_eq!(
        stdout(&human),
        "=== RUN   first\n--- PASS: first\n\
         === RUN   second <&>\nprinted by second\n--- FAIL: second <&>\n    expected \"c\", got \"a\"b\"\n\
         === RUN   third\n--- SKIP: third\n    not 'today'\n\
         === RUN   fourth\n--- PASS: fourth\nFAIL\n"
    );
    let named = run_with_std(&["run", "-t", "--report", "human", source.path()]);
    assert_eq!(stdout(&named), stdout(&human));

    let json = run_with_std(&["run", "-t", "--report", "json", source.path()]);
    assert_eq!(json.status.code(), Some(1));
    assert_eq!(stderr(&json), "printed by second\n");
    let document: serde_json::Value = serde_json::from_str(&stdout(&json)).expect("one JSON document");
    assert_eq!(document["seed"], serde_json::Value::Null);
    assert_eq!(document["passed"], false);
    assert_eq!(document["totals"], serde_json::json!({"tests": 4, "passed": 2, "failed": 1, "skipped": 1}));
    let names: Vec<&str> = document["tests"].as_array().unwrap().iter().map(|test| test["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["first", "second <&>", "third", "fourth"]);
    assert_eq!(document["tests"][1]["failures"], serde_json::json!(["expected \"c\", got \"a\"b\""]));
    assert_eq!(document["tests"][2]["reason"], "not 'today'");

    let junit = run_with_std(&["run", "-t", "--report", "junit", source.path()]);
    assert_eq!(junit.status.code(), Some(1));
    let xml = stdout(&junit);
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites tests=\"4\" failures=\"1\" errors=\"0\" skipped=\"1\">\n"));
    assert!(xml.contains("<testcase name=\"second &lt;&amp;&gt;\""));
    assert!(xml.contains("<failure message=\"expected &quot;c&quot;, got &quot;a&quot;b&quot;\">"));
    assert!(xml.contains("<skipped message=\"not &apos;today&apos;\"/>"));
    assert!(!xml.contains("printed by second"));

    let order = sparrow_core::test_report::execution_order(4, Some(3));
    assert_ne!(order, [0, 1, 2, 3], "seed 3 must reorder four tests");
    let seeded = run_with_std(&["run", "-t", "--seed", "3", source.path()]);
    let again = run_with_std(&["run", "-t", "--seed", "3", source.path()]);
    assert_eq!(stdout(&seeded), stdout(&again));
    assert!(stdout(&seeded).starts_with("=== SEED  3\n"));
    let declared = ["first", "second <&>", "third", "fourth"];
    let seeded_text = stdout(&seeded);
    let ran: Vec<&str> = seeded_text.lines().filter_map(|line| line.strip_prefix("=== RUN   ")).collect();
    let wanted: Vec<&str> = order.iter().map(|&index| declared[index]).collect();
    assert_eq!(ran, wanted);
    // The property generator's PCG stream is the run's own: fourth passes in any order.
    assert!(stdout(&seeded).contains("--- PASS: fourth\n"));
    let seeded_json: serde_json::Value =
        serde_json::from_str(&stdout(&run_with_std(&["run", "-t", "--report", "json", "--seed", "3", source.path()]))).unwrap();
    assert_eq!(seeded_json["seed"], 3);
    let executions: Vec<u64> = seeded_json["tests"].as_array().unwrap().iter().map(|test| test["execution"].as_u64().unwrap()).collect();
    for (position, &index) in order.iter().enumerate() {
        assert_eq!(executions[index], position as u64);
    }
    let filtered = run_with_std(&["run", "-t", "--seed", "3", "--filter", "i", source.path()]);
    let kept: Vec<String> = stdout(&filtered).lines().filter_map(|line| line.strip_prefix("=== RUN   ")).map(str::to_owned).collect();
    let selected = ["first", "third"];
    let wanted: Vec<String> = sparrow_core::test_report::execution_order(2, Some(3)).iter().map(|&index| selected[index].to_owned()).collect();
    assert_eq!(kept, wanted);

    for (args, message) in [
        (vec!["run", "-t", "--report", "tap"], "unknown report format `tap`: use human, json or junit"),
        (vec!["run", "-t", "--seed", "-1"], "--seed needs a whole number from 0 to 9007199254740991, not `-1`"),
        (vec!["run", "-t", "--seed", "9007199254740992"], "not `9007199254740992`"),
        (vec!["run", "-t", "--seed", "x"], "not `x`"),
        (vec!["run", "--seed", "1"], "--seed orders tests: use it with -t"),
        (vec!["run", "--report", "json"], "--report reports tests: use it with -t"),
    ] {
        let mut args = args;
        args.push(source.path());
        let output = run_with_std(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(stderr(&output).contains(message), "{args:?}: {}", stderr(&output));
    }
    let broken = TempFile::new("broken.ok", b"module app v1.0.0;\ntest \"t\" { test.ok(missing); }\n");
    assert_eq!(run_with_std(&["run", "-t", broken.path()]).status.code(), Some(4));
    // #1017: a syntax error is a source error too, found by the doctest pass first.
    let unparsable = TempFile::new("unparsable.ok", b"module app v1.0.0;\ntest \"t\" { let = 1; }\n");
    let output = run_with_std(&["run", "-t", unparsable.path()]);
    assert_eq!(output.status.code(), Some(4), "{}", stderr(&output));
    assert!(stderr(&output).contains("syntax error"), "{}", stderr(&output));
    let passing = TempFile::new("passing.ok", b"module app v1.0.0;\ntest \"t\" { test.ok(true); }\n");
    assert_eq!(run_with_std(&["run", "-t", "--report", "junit", passing.path()]).status.code(), Some(0));
}

const SUB_CASES: &str = "module app v1.0.0;\n\
    import \"io/stdout\" take Stdout;\n\
    enum NoTariff is Error = (weight(grams is int));\n\
    test \"postage\" {\n\
        for [20, 50, 100, 250] -> grams {\n\
            test.case(grams.string() + \" g\") {\n\
                Stdout().writeln(\"ran \" + grams.string());\n\
                test.is(grams % 50 == 0 || grams == 20, true);\n\
                if grams == 50 { test.is(grams, 51); }\n\
                if grams == 250 { throw NoTariff.weight(grams); }\n\
            };\n\
        }\n\
    }\n\
    test \"setup fails\" { throw NoTariff.weight(0); test.case(\"never\") { test.ok(true); }; }\n\
    test \"duplicates\" { test.case(\"a\") { test.ok(true); }; test.case(\"a\") { test.ok(false); }; test.case(\"c\") { test.ok(true); }; }\n\
    test \"skip\" { test.case(\"b\") { test.skip(\"later\"); }; test.case(\"never\") { test.ok(false); }; }\n\
    test \"nested\" { test.case(\"outer\") { test.case(\"inner\") { test.ok(true); }; }; test.case(\"never\") { test.ok(false); }; }\n\
    async test \"async cases\" { test.case(\"awaited\") { test.is(await Value().seven(), 7); }; }\n\
    object Value { Value(); async seven() is int { 7; } }\n\
    test \"plain\" { test.ok(true); }\n";

/// #809: `test.case(name) { … }` gives a test named sub-cases that the report
/// lists under it and `--filter TEST/CASE` selects; a failed or throwing
/// sub-case fails its test and the next ones still run.
#[test]
fn sub_cases_are_reported_under_their_test_and_selected_by_name() {
    let source = TempFile::new("subcases.ok", SUB_CASES.as_bytes());
    let output = run_with_std(&["run", "-t", source.path()]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "=== RUN   postage\nran 20\nran 50\nran 100\nran 250\n\
         \x20   --- PASS: postage/20 g\n\
         \x20   --- FAIL: postage/50 g\n        expected 51, got 50\n\
         \x20   --- PASS: postage/100 g\n\
         \x20   --- FAIL: postage/250 g\n        NoTariff.weight(250)\n\
         --- FAIL: postage\n\
         === RUN   setup fails\n--- FAIL: setup fails\n    NoTariff: NoTariff.weight(0)\n\
         === RUN   duplicates\n\
         \x20   --- PASS: duplicates/a\n\
         \x20   --- PASS: duplicates/c\n\
         --- FAIL: duplicates\n    duplicate sub-case \"a\": a name runs once\n\
         === RUN   skip\n\
         \x20   --- SKIP: skip/b\n        later\n\
         --- PASS: skip\n\
         === RUN   nested\n\
         \x20   --- FAIL: nested/outer\n        RuntimeError: test.case \"inner\" inside test.case \"outer\": sub-cases do not nest\n\
         --- FAIL: nested\n\
         === RUN   async cases\n    --- PASS: async cases/awaited\n--- PASS: async cases\n\
         === RUN   plain\n--- PASS: plain\nFAIL\n"
    );

    // Only the sub-cases whose names contain the text after the slash run;
    // the others' blocks do not.
    let selected = run_with_std(&["run", "-t", "--filter", "postage/100", source.path()]);
    assert_eq!(selected.status.code(), Some(0), "{}", stderr(&selected));
    assert_eq!(stdout(&selected), "=== RUN   postage\nran 100\n    --- PASS: postage/100 g\n--- PASS: postage\nPASS\n");
    let whole = run_with_std(&["run", "-t", "--filter", "postage", source.path()]);
    assert!(stdout(&whole).contains("ran 20\nran 50\nran 100\nran 250\n"));
    let none = run_with_std(&["run", "-t", "--filter", "postage/7", source.path()]);
    assert_eq!(none.status.code(), Some(0));
    assert_eq!(stdout(&none), "=== RUN   postage\n--- SKIP: postage\n    no sub-case matches the filter\nPASS\n");
    let nothing = run_with_std(&["run", "-t", "--filter", "nobody/x", source.path()]);
    assert_eq!(nothing.status.code(), Some(1));

    let json = run_with_std(&["run", "-t", "--report", "json", "--filter", "postage", source.path()]);
    let document: serde_json::Value = serde_json::from_str(&stdout(&json)).unwrap();
    let test = &document["tests"][0];
    assert_eq!(test["outcome"], "failed");
    let ids: Vec<&str> = test["cases"].as_array().unwrap().iter().map(|case| case["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["postage/20 g", "postage/50 g", "postage/100 g", "postage/250 g"]);
    assert_eq!(test["cases"][1]["failures"], serde_json::json!(["expected 51, got 50"]));
    assert_eq!(document["totals"], serde_json::json!({"tests": 4, "passed": 2, "failed": 2, "skipped": 0}));
    let junit = stdout(&run_with_std(&["run", "-t", "--report", "junit", "--filter", "duplicates", "--filter", "skip", source.path()]));
    assert!(junit.contains("<testsuites tests=\"4\" failures=\"1\" errors=\"0\" skipped=\"1\">"), "{junit}");
    assert!(junit.contains("<testcase name=\"skip/b\" classname="), "{junit}");
    assert!(junit.contains("<testcase name=\"duplicates\" classname="), "{junit}");
    assert!(!junit.contains("<testcase name=\"skip\" classname="), "{junit}");
}

/// Unequal objects, variants and nested values in a failing check show their values, not heap
/// identities (#756); Champ's test mode shows the same text (`champ_cases_tests.rs`).
const SHOWN_VALUES: &str = "module app v1.0.0;\n\
    import \"time\" take Duration, Second;\n\
    enum Shape = (dot, rect(w is int, h is int));\n\
    enum Down is Error = (unavailable(code is int));\n\
    object Point { has x is int; has label is string; Point(:x, :label); }\n\
    object Box<T> { has v is T; Box(:v); }\n\
    object Cached { has n is int; Cached(:n); twice() is int { once let doubled = n * 2; doubled; } }\n\
    test \"values\" {\n\
    \x20   test.is(Duration(Second), Duration(2 * Second));\n\
    \x20   test.is(Point(x: 1, label: \"a\\\"b\"), Point(x: 2, label: \"c\"));\n\
    \x20   test.is(Box(v: Shape.rect(1, 2)), Box(v: Shape.dot));\n\
    \x20   test.is(Box(v: [1, 2]), Box(v: [3]));\n\
    \x20   test.is(Down.unavailable(3), Down.unavailable(4));\n\
    \x20   test.isnt(Maybe.some(Point(x: 1, label: \"\")), Maybe.some(Point(x: 1, label: \"\")));\n\
    \x20   test.is([Point(x: 1, label: \"p\")], [Point(x: 2, label: \"q\")]);\n\
    \x20   let cached = Cached(n: 4);\n\
    \x20   test.is(cached.twice(), 8);\n\
    \x20   test.isnt(cached, Cached(n: 4));\n\
    }\n";

const SHOWN_VALUES_REPORT: &str = "=== RUN   values\n\
    --- FAIL: values\n\
    \x20   expected Duration(nanoseconds: 2000000000), got Duration(nanoseconds: 1000000000)\n\
    \x20   expected Point(x: 2, label: \"c\"), got Point(x: 1, label: \"a\\\"b\")\n\
    \x20   expected Box<Shape>(v: Shape.dot), got Box<Shape>(v: Shape.rect(1, 2))\n\
    \x20   expected Box<@int>(v: [3]), got Box<@int>(v: [1, 2])\n\
    \x20   expected Down.unavailable(4), got Down.unavailable(3)\n\
    \x20   expected values to differ, both were Maybe.some(Point(x: 1, label: \"\"))\n\
    \x20   expected [Point(x: 2, label: \"q\")], got [Point(x: 1, label: \"p\")]\n\
    \x20   expected values to differ, both were Cached(n: 4)\n\
    FAIL\n";

#[test]
fn failed_checks_show_objects_and_variants_by_value() {
    let source = TempFile::new("shown.ok", SHOWN_VALUES.as_bytes());
    let output = okkama()
        .args(["run", "-t", source.path()])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert_eq!(stdout(&output), SHOWN_VALUES_REPORT);
}

/// The channel examples the channel guide shows (#341) print what their
/// `.expected` files say on Sparrow.
#[test]
fn channel_examples_print_their_expected_output() {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/channels");
    let mut checked = 0;
    for entry in std::fs::read_dir(&directory).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "ok") {
            continue;
        }
        let expected = std::fs::read_to_string(path.with_extension("expected")).unwrap();
        let output = run(&["run", "--timeout", "30", path.to_str().unwrap()]);
        assert_eq!(output.status.code(), Some(0), "{}: {}", path.display(), stderr(&output));
        assert_eq!(stdout(&output), expected, "{}", path.display());
        checked += 1;
    }
    assert_eq!(checked, 5);
}

#[test]
fn uncaught_failure_prints_place_and_call_stack() {
    let source = b"module app v1.0.0;\nobject Box {\n    Box();\n    at(i is int) is int { [1, 2][i]; }\n}\nmain() is int {\n    Box().at(5);\n}\n";
    // `run` reports the place and the call stack (#10).
    let output = run_stdin(&["run", "-"], source);
    assert_eq!(output.status.code(), Some(1));
    let text = stderr(&output);
    assert!(
        text.starts_with("RuntimeError: Array index out of bounds: index 5, length 2\n"),
        "{text}"
    );
    assert!(
        text.contains(":4:27\n  |\n4 |     at(i is int) is int { [1, 2][i]; }\n"),
        "{text}"
    );
    assert!(
        text.contains("Stack trace (most recent call first):\n  at Box.at ("),
        "{text}"
    );
    assert!(text.contains(":7:5)\n"), "{text}");
    let mut command = okkama();
    command.args(["run", "-"]).env("OKKAMA_TRACE", "off");
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    child.stdin.take().unwrap().write_all(source).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(stderr(&output), "RuntimeError: Array index out of bounds: index 5, length 2\n");
}

/// #797 (language spec 9.5): a program failure passes every catch, also when a driver raises it and it reaches
/// the caller through `await`.
#[test]
fn a_drivers_program_failure_passes_a_catch_of_error() {
    let source = b"module app v1.0.0;\nimport \"io/stdout\" take Stdout;\nimport \"runtime/time\" take sleep_nanoseconds;\n\
        async main() is int {\n    let r = try { await sleep_nanoseconds(\"01\"); \"none\"; } catch e is Error { e.text(); };\n\
        Stdout().writeln(\"caught \" + r);\n    0;\n}\n";
    let mut child = okkama()
        .args(["run", "-"])
        .env("OKKAMA_TRACE", "off")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(source).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert_eq!(stdout(&output), "");
    assert_eq!(stderr(&output), "RuntimeError: Wait duration must be a canonical non-negative integer\n");
}

#[test]
fn build_has_no_target_selection() {
    // One engine, one target (owner, 2026-11-20): `--target` and `--backend` are unknown options, and a failed
    // build leaves the previous artifact as it was.
    let file = TempFile::new("target-alias.spb", b"previous");
    for flags in [&["--target", "sparrow"][..], &["--backend", "sparrow"], &["--target=sparrow"]] {
        let mut args = vec!["build", "-"];
        args.extend_from_slice(flags);
        args.extend_from_slice(&["-o", file.path()]);
        let output = run_stdin(&args, HELLO.as_bytes());
        assert_eq!(output.status.code(), Some(2), "{flags:?}");
        assert!(stderr(&output).contains("unknown option"), "{flags:?}: {}", stderr(&output));
        assert_eq!(std::fs::read(&file.0).unwrap(), b"previous");
    }
}

#[test]
fn native_run_does_not_ignore_arguments_or_fallback_to_java() {
    // `--engine` is gone with the other engines: an unknown option, a usage error.
    for args in [
        vec!["run", "--engine"],
        vec!["run", "--engine", "sparrow", "-"],
    ] {
        assert_eq!(run(&args).status.code(), Some(2));
    }
    {
        let output = run_stdin(
            &["run", "-"],
            b"module runtime/unlinked v1.0.0; native nothing() is int; main() is int { nothing(); }",
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(
            stderr(&output).contains("native provider is not implemented"),
            "{}",
            stderr(&output)
        );
    }
}

#[test]
fn sparrow_build_failure_preserves_artifact() {
    let artifact = TempFile::new("sparrow-preserved.spb", b"previous artifact");
    let output = run_stdin(
        &["build", "-", "-o", artifact.path()],
        b"module app v1.0.0; main() is int { missing_name; }",
    );
    assert_ne!(output.status.code(), Some(0));
    assert_eq!(std::fs::read(&artifact.0).unwrap(), b"previous artifact");
    // Float — часть языка Sparrow: та же программа собирается и исполняется.
    let output = run_stdin(
        &["build", "-", "-o", artifact.path()],
        b"module app v1.0.0; main() is int { let x = 1.5; (x * 4.0).int(); }",
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(run(&["exec", artifact.path()]).status.code(), Some(6));
}

#[test]
fn sparrow_exec_validates_file_and_exit_status() {
    let artifact = TempFile::new("sparrow-invalid.spb", b"SPRW");
    let output = run(&["exec", artifact.path()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("SPB"));
    for value in ["0", "255", "256", "999999999999999999999999999999999"] {
        let output = run_stdin(
            &["build", "-", "-o", artifact.path()],
            format!("module app v1.0.0; main() is int {{ {value}; }}").as_bytes(),
        );
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let output = run(&["exec", artifact.path()]);
        match value.parse::<u8>() {
            Ok(code) => {
                assert_eq!(output.status.code(), Some(code.into()));
                assert!(output.stderr.is_empty());
            }
            Err(_) => {
                assert_eq!(output.status.code(), Some(1));
                assert!(stderr(&output).contains("0..255"));
            }
        }
    }
    std::fs::File::create(&artifact.0)
        .unwrap()
        .set_len(okkama_sparrow::MAX_FILE_BYTES as u64 + 1)
        .unwrap();
    assert_eq!(run(&["exec", artifact.path()]).status.code(), Some(1));
}

#[test]
fn sparrow_exec_usage_and_io_errors() {
    for args in [&["exec"][..], &["exec", "--unknown"]] {
        assert_eq!(run(args).status.code(), Some(2));
    }
    // Аргументы после файла — аргументы программы; отсутствующий файл — I/O.
    assert_eq!(
        run(&["exec", "missing-file.spb", "b"]).status.code(),
        Some(3)
    );
    for args in [&["exec", "--help"][..], &["help", "exec"]] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(0));
        assert!(stdout(&output).contains("okkama exec"));
    }
    let absent = TempFile::absent("sparrow-missing.spb");
    assert_eq!(run(&["exec", absent.path()]).status.code(), Some(3));
}

#[test]
fn sparrow_cli_executes_control_flow_and_v2_function_calls() {
    use okkama_sparrow::{Function, Instruction::*, Program, Register as R};
    let file = TempFile::absent("sparrow-control-flow.spb");
    let source =
        b"module app v1.0.0; main() is int { for 1..=5 -> i { if i < 4 { next; } i + 1; } }";
    let output = run_stdin(
        &["build", "-", "-o", file.path()],
        source,
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let output = run(&["exec", file.path()]);
    assert_eq!(output.status.code(), Some(6), "{}", stderr(&output));
    assert!(output.stderr.is_empty());
    let function = |symbol: &str, registers: usize, params: Vec<R>, code| Function {
        symbol: symbol.into(),
        is_async: false,
        native: None,
        intrinsic: None,
        registers: vec![okkama_sparrow::TypeRef(0); registers],
        params,
        result: Some(okkama_sparrow::TypeRef(0)),
        code,
        handlers: Vec::new(),
    };
    let dst = |index| okkama_sparrow::Dst(R(index));
    let program = Program {
        module: "app".into(),
        version: "1.0.0".into(),
        types: vec![okkama_sparrow::Type::Int],
        functions: vec![
            function(
                "main",
                2,
                vec![],
                vec![
                    Const {
                        dst: dst(0),
                        value: okkama_sparrow::Constant::Int("21".into()),
                    },
                    Call {
                        dst: Some(dst(1)),
                        function: okkama_sparrow::FuncRef(1),
                        args: vec![R(0)],
                    },
                    Return { value: Some(R(1)) },
                ],
            ),
            function(
                "double",
                2,
                vec![R(0)],
                vec![
                    IntAdd {
                        dst: dst(1),
                        left: R(0),
                        right: R(0),
                    },
                    Return { value: Some(R(1)) },
                ],
            ),
        ],
        entry: Some(okkama_sparrow::FuncRef(0)),
        ..Program::default()
    };
    std::fs::write(&file.0, okkama_sparrow::encode(&program).unwrap()).unwrap();
    let output = okkama()
        .args(["exec", file.path()])
        .env("PATH", "")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(42), "{}", stderr(&output));
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}

#[test]
fn help_and_version() {
    for args in [&["--help"][..], &["-h"], &["help"]] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(0));
        assert!(stdout(&output).contains("okkama ast <FILE|->"));
        assert!(stdout(&output).contains("Run a program on Sparrow (JIT)"));
        // One engine (Tweed): nothing to select.
        assert!(!stdout(&output).contains("--engine") && !stdout(&output).contains("OKKAMA_ENGINE"));
        assert!(stdout(&output).contains("okkama ir <FILE|->"));
        assert!(stdout(&output).contains("okkama build <FILE|-> -o <FILE.spb>"));
        assert!(stderr(&output).is_empty());
    }
    let output = run(&["help", "ast"]);
    assert!(stdout(&output).contains("--prune-tests"));
    let output = run(&["ast", "--help"]);
    assert!(stdout(&output).contains("--mode production"));
    let output = run(&["tokens", "--help"]);
    assert!(stdout(&output).contains("okkama tokens"));
    for args in [&["help", "ir"][..], &["ir", "--help"]] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(0));
        assert!(stdout(&output).contains("okkama ir <FILE|->"));
        assert!(stdout(&output).contains("ret"));
        assert!(stderr(&output).is_empty());
    }
    for args in [&["help", "build"][..], &["build", "--help"]] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(0));
        assert!(!stdout(&output).contains("--target") && !stdout(&output).contains("--backend"));
        assert!(stdout(&output).contains("--output"));
        assert!(stdout(&output).contains("verified SPB"));
        assert!(stderr(&output).is_empty());
    }
}

/// #1500: `-v` is the version, `--version` (and `-V`) also what the binary was built from and its std.
#[test]
fn the_version_is_short_or_says_what_was_built() {
    let short = format!("okkama {}\n", okkama_build_info::VERSION);
    assert_eq!(stdout(&run(&["-v"])), short);
    let full = stdout(&run(&["--version"]));
    let std = full.strip_prefix(&okkama_build_info::full("okkama")).unwrap_or_else(|| panic!("{full}"));
    assert!(full.starts_with(&short) && std.starts_with("std       ") && std.contains(" files, sha256 "), "{full}");
    assert_eq!(stdout(&run(&["-V"])), full);
}

#[test]
fn the_version_tells_two_standard_libraries_apart() {
    let dir = std::env::temp_dir().join(format!("okkama-version-std-{}", std::process::id()));
    let of = |std: &std::path::Path| {
        let output = Command::new(tree::OKKAMA).arg("--version").env("OKKAMA_STDLIB_DIR", std).output().unwrap();
        assert!(output.status.success());
        stdout(&output).lines().last().unwrap().trim().to_string()
    };
    for name in ["a", "b"] {
        std::fs::create_dir_all(dir.join(name).join("io")).unwrap();
        std::fs::write(dir.join(name).join("io/one.ok"), "module one;").unwrap();
    }
    let (a, b) = (dir.join("a"), dir.join("b"));
    assert!(of(&a).starts_with("1 files, sha256 "), "{}", of(&a));
    assert_eq!(of(&a), of(&b), "the place does not count");
    std::fs::write(b.join(".DS_Store"), "x").unwrap();
    assert_eq!(of(&a), of(&b), "only modules count");
    std::fs::rename(b.join("io/one.ok"), b.join("io/two.ok")).unwrap();
    assert_ne!(of(&a), of(&b), "a name counts");
    std::fs::rename(b.join("io/two.ok"), b.join("io/one.ok")).unwrap();
    std::fs::write(b.join("io/one.ok"), "module two;").unwrap();
    assert_ne!(of(&a), of(&b), "a text counts");
    assert!(of(&dir.join("none")).ends_with("none (missing)"), "{}", of(&dir.join("none")));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn no_arguments_prints_help_and_fails() {
    let output = run(&[]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).is_empty());
    assert!(stderr(&output).contains("USAGE"));
}

#[test]
fn tokens_text_and_json() {
    let output = run(&["tokens", &example("hello.ok")]);
    assert_eq!(output.status.code(), Some(0));
    let text = stdout(&output);
    assert!(
        text.starts_with("1:1-1:7      MODULE         \"module\"\n"),
        "{text}"
    );
    assert!(
        text.contains("STRING         \"endl\"  string endl \"\\n\""),
        "{text}"
    );
    assert!(text.trim_end().ends_with("EOF            \"\""));

    let output = run(&["tokens", &example("hello.ok"), "--format", "json"]);
    assert_eq!(output.status.code(), Some(0));
    let json = stdout(&output);
    assert!(json.starts_with("[\n  {\n    \"kind\": \"MODULE\",\n    \"lexeme\": \"module\","));
    assert!(json.contains("\"kind\": \"EOF\""));
}

#[test]
fn ast_formats_spans_and_stdin() {
    let file = TempFile::new("hello.ok", HELLO.as_bytes());
    let tree = run(&["ast", file.path()]);
    assert_eq!(tree.status.code(), Some(0));
    assert!(stdout(&tree).starts_with("Program\n  module: ModuleDecl\n    path: [app]\n"));
    assert!(!stdout(&tree).contains('@'), "no spans without --spans");

    let spans = run(&["ast", file.path(), "--spans"]);
    assert!(stdout(&spans).starts_with("Program @1:1-6:1\n  module: ModuleDecl @1:1-1:19\n"));

    let json = run(&["ast", file.path(), "--format", "json"]);
    assert!(stdout(&json).starts_with("{\n  \"node\": \"Program\",\n  \"module\": {"));
    let json_spans = run(&["ast", file.path(), "--format=json", "--spans"]);
    assert!(stdout(&json_spans).contains("\"span\": {\n    \"start\": 0,"));

    let from_stdin = run_stdin(&["ast", "-"], HELLO.as_bytes());
    assert_eq!(from_stdin.status.code(), Some(0));
    assert_eq!(stdout(&from_stdin), stdout(&tree));
}

#[test]
fn ir_file_and_stdin_include_module_function_and_return() {
    let source = b"module app v1.0.0; main() is int { 1 + 1; }";
    let file = TempFile::new("ir-addition.ok", source);
    let expected = concat!(
        "oir 2 high\n",
        "module app v1.0.0\n",
        "requires core\n",
        "entry @main\n",
        "\n",
        "func @main() -> int [entry] {\n",
        "^b0:\n",
        "    %0: int = const 2\n",
        "    ret %0\n",
        "}\n",
    );
    for output in [
        run(&["ir", file.path()]),
        run_stdin(&["ir", "-", "--format=text"], source),
        run(&["ir", "--format", "text", file.path()]),
    ] {
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert_eq!(stdout(&output), expected);
        assert!(stderr(&output).is_empty());
    }
}

#[test]
fn ir_keeps_all_statements_and_nested_additions() {
    let output = run_stdin(
        &["ir", "-", "--passes", "none"],
        b"module app v1.0.0; main() is int { 7; 1 + 2 + 3; }",
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        concat!(
            "oir 2 high\n",
            "module app v1.0.0\n",
            "requires core\n",
            "entry @main\n",
            "\n",
            "func @main() -> int [entry] {\n",
            "^b0:\n",
            "    %0: int = const 7\n",
            "    %1: int = const 1\n",
            "    %2: int = const 2\n",
            "    %3: int = int.add %1, %2\n",
            "    %4: int = const 3\n",
            "    %5: int = int.add %3, %4\n",
            "    ret %5\n",
            "}\n",
        )
    );
    assert!(stderr(&output).is_empty());
}

#[test]
fn ir_explicit_return_is_canonical_and_missing_imports_are_errors() {
    let output = run_stdin(
        &["ir", "-"],
        b"module app/math v1.2.3; import \"missing/math\" take Number; main() is int { 0; }",
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        "<stdin>:1:25: semantic error: Import \"missing/math\" not found\n"
    );
    let output = run_stdin(
        &["ir", "-"],
        b"module app/math v1.2.3; main() is int { return 0x2a; }",
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        concat!(
            "oir 2 high\n",
            "module app/math v1.2.3\n",
            "requires core\n",
            "entry @main\n",
            "\n",
            "func @main() -> int [entry] {\n",
            "^b0:\n",
            "    %0: int = const 42\n",
            "    ret %0\n",
            "}\n",
        )
    );
    assert!(stderr(&output).is_empty());
}

#[test]
fn ir_control_flow_uses_blocks_and_parameters() {
    let output = run_stdin(
        &["ir", "-", "--passes", "none"],
        b"module app v1.0.0; main() is int { let x = 9223372036854775808; if x > 0 { 1; } else { 2; } }",
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(
        text.contains("%0: int = const 9223372036854775808\n"),
        "{text}"
    );
    assert!(text.contains("cond %2, ^b1, ^b2\n"), "{text}");
    assert!(text.contains("^b3(%5: int):\n    ret %5\n"), "{text}");
}

/// #1044: a name in `--passes` that selects nothing is a usage error, as in `--after`, not a warning that blames
/// `OKKAMA_IR_PASSES`.
#[test]
fn ir_refuses_an_unknown_pass_in_either_option() {
    let program = b"module app v1.0.0; main() is int { 0; }";
    for (args, named) in [
        (&["ir", "-", "--passes", "fold,hoistt"][..], "`hoistt`"),
        (&["ir", "-", "--passes", "hoistt, dce2"][..], "`hoistt`, `dce2`"),
        (&["ir", "-", "--after", "hoistt"][..], "`hoistt`"),
    ] {
        let output = run_stdin(args, program);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {}", stderr(&output));
        assert!(stdout(&output).is_empty(), "{args:?}");
        let error = stderr(&output);
        assert!(error.contains(&format!("unknown pass {named} (passes: ")), "{args:?}: {error}");
        assert!(!error.contains("OKKAMA_IR_PASSES"), "{args:?}: {error}");
    }
    for spec in ["all", "none", "fold,hoist"] {
        let output = run_stdin(&["ir", "-", "--passes", spec], program);
        assert_eq!(output.status.code(), Some(0), "{spec}: {}", stderr(&output));
        assert!(stderr(&output).is_empty(), "{spec}: {}", stderr(&output));
    }
}

#[test]
fn ir_reports_invalid_code_without_partial_output() {
    for (source, kind, expected) in [
        (
            "module app v1.0.0; main() is int { 1 + missing; }",
            "semantic error",
            "Undefined variable \"missing\"",
        ),
        (
            "module app v1.0.0; main() is int {}",
            "semantic error",
            "must produce a return value",
        ),
        (
            "module app v1.0.0; main() is string { 1; }",
            "semantic error",
            "`main() is int`",
        ),
        (
            "module app v1.0.0; object P { P(); } object W { W(); f(p is P) is int { 1; } } async main() is int { await spawn W().f(p: P()); }",
            "semantic error",
            "spawn cannot transfer value of type P",
        ),
        (
            "module app v1.0.0; main() is int { 1; } main() is int { 2; }",
            "semantic error",
            "Duplicate action name",
        ),
    ] {
        let output = run_stdin(&["ir", "-"], source.as_bytes());
        assert_eq!(
            output.status.code(),
            Some(1),
            "{source}: {}",
            stderr(&output)
        );
        assert!(stdout(&output).is_empty(), "{source}");
        assert!(
            stderr(&output).contains(&format!("{kind}:")),
            "{}",
            stderr(&output)
        );
        assert!(stderr(&output).contains(expected), "{}", stderr(&output));
    }
}

#[test]
fn ir_accepts_role_bound_actions_worker_spawn_and_native_handles() {
    for source in [
        "module app v1.0.0; main() is int { 1; } native object Handle;",
        "module app v1.0.0; role R { f() is int; } object O does R { O(); f() is int { 1; } } main() is int { let r is R = O(); let g is () is int = r.f; g(); }",
        "module app v1.0.0; object W { W(); f() is int { 1; } } async main() is int { let x = spawn W().f(); 0; }",
    ] {
        let output = run_stdin(&["ir", "-"], source.as_bytes());
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert!(!output.stdout.is_empty());
    }
}

#[test]
fn ir_lowering_error_points_at_the_offending_operand() {
    let output = run_stdin(
        &["ir", "-"],
        b"module app v1.0.0;\nmain() is int {\n    1 + missing;\n}\n",
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(stdout(&output).is_empty());
    assert!(
        stderr(&output).starts_with("<stdin>:3:9: semantic error:"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn build_dispatches_file_and_stdin_to_sparrow_and_writes_bytecode() {
    let target = TempFile::absent("build-sparrow-output.spb");
    let source = example("arithmetic.ok");
    for output in [
        run(&["build", &source, "-o", target.path()]),
        run_stdin(
            &["build", "--output", target.path(), "-"],
            HELLO.as_bytes(),
        ),
        run(&[
            "build",
            &source,
            &format!("--output={}", target.path()),
        ]),
    ] {
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert!(stdout(&output).is_empty());
        assert!(stderr(&output).is_empty());
        assert!(
            okkama_sparrow::decode(&std::fs::read(&target.0).unwrap()).is_ok()
        );
    }
}

#[test]
fn failed_build_preserves_an_existing_output_file() {
    let target = TempFile::new("build-preserved.spb", b"previous artifact");
    let output = run_stdin(
        &["build", "-", "-o", target.path()],
        b"module app v1.0.0; import \"missing\" take X; main() is int { 1; }",
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(stdout(&output).is_empty());
    assert!(stderr(&output).contains("semantic error: Import \"missing\" not found"));
    assert_eq!(std::fs::read(&target.0).unwrap(), b"previous artifact");
}

#[test]
fn build_reports_frontend_errors_before_invoking_the_backend() {
    let target = TempFile::absent("build-source-errors.spb");
    for (source, expected) in [
        ("module app v1.0.0; main() is int { 1 2; }", "syntax error"),
        (
            "module app v1.0.0; main() is int { \"open }",
            "lexical error",
        ),
        (
            "module app v1.0.0; main() is int { true; }",
            "semantic error",
        ),
    ] {
        let output = run_stdin(
            &["build", "-", "-o", target.path()],
            source.as_bytes(),
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(stdout(&output).is_empty());
        assert!(stderr(&output).contains(expected), "{}", stderr(&output));
        assert!(!stderr(&output).contains("codegen error"));
        assert!(!target.0.exists());
    }
}

#[test]
fn build_option_errors_are_usage_errors() {
    for args in [
        &["build"][..],
        &["build", "input.ok"],
        &["build", "-o", "out.spb"],
        &["build", "input.ok", "-o"],
        &["build", "input.ok", "--output="],
        // Файлы одного модуля можно перечислить, но не вместе со stdin.
        &[
            "build",
            "input.ok",
            "-",
            "-o",
            "out.spb",
        ],
        &[
            "build",
            "input.ok",
            "-o",
            "out.spb",
            "--spans",
        ],
        &[
            "build",
            "input.ok",
            "-o",
            "out.spb",
            "--format",
            "text",
        ],
        &["ir", "input.ok", "--target", "sparrow"],
        &["ast", "input.ok", "-o", "out.spb"],
    ] {
        let output = run(args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?}: {}",
            stderr(&output)
        );
        assert!(stdout(&output).is_empty(), "{args:?}");
        assert!(stderr(&output).contains("okkama:"), "{args:?}");
    }
}

#[test]
fn build_reports_input_io_errors() {
    let target = TempFile::absent("build-unreadable.spb");
    let output = run(&[
        "build",
        "/nonexistent/okkama/input.ok",
        "-o",
        target.path(),
    ]);
    assert_eq!(output.status.code(), Some(3));
    assert!(stdout(&output).is_empty());
    assert!(stderr(&output).contains("cannot read"));
    assert!(!target.0.exists());
}

#[test]
fn build_reports_output_write_errors() {
    let parent = TempFile::absent("build-missing-parent");
    let path = parent.0.join("out.spb");
    let output = run_stdin(
        &[
            "build",
            "-",
            "-o",
            path.to_str().unwrap(),
        ],
        HELLO.as_bytes(),
    );
    assert_eq!(output.status.code(), Some(3));
    assert!(stdout(&output).is_empty());
    assert!(stderr(&output).contains("cannot write"));
    assert!(!parent.0.exists());
}

/// #1486: an output path that names a directory is refused by that path, missing or existing, and nothing is
/// written: not the map beside it either.
#[test]
fn build_refuses_an_output_that_names_a_directory() {
    let missing = TempFile::absent("build-missing-dir");
    let existing = TempFile::absent("build-existing-dir");
    std::fs::create_dir_all(&existing.0).unwrap();
    for target in [format!("{}/", missing.0.display()), format!("{}/", existing.0.display()), existing.0.display().to_string()] {
        let output = run_stdin(&["build", "-", "-o", &target], HELLO.as_bytes());
        assert_eq!(output.status.code(), Some(3), "{target}");
        assert_eq!(stderr(&output), format!("okkama: cannot write `{target}`: it is a directory\n"));
        assert!(!stderr(&output).contains(".map"), "{target}");
    }
    assert!(!missing.0.exists());
    assert_eq!(std::fs::read_dir(&existing.0).unwrap().count(), 0);
    std::fs::remove_dir(&existing.0).unwrap();
}

#[test]
fn production_mode_and_pruning() {
    let path = example("tests-and-fakes.ok");
    let full = stdout(&run(&["ast", &path]));
    assert!(
        full.contains("TestDecl") && full.contains("FakeBody") && !full.contains("SkippedBody")
    );
    let production = stdout(&run(&["ast", &path, "--mode", "production"]));
    assert!(production.contains("TestDecl") && production.contains("SkippedBody"));
    let pruned = stdout(&run(&[
        "ast",
        &path,
        "--mode",
        "production",
        "--prune-tests",
    ]));
    assert!(!pruned.contains("TestDecl") && !pruned.contains("FakeDecl"));
    let pruned_full = stdout(&run(&["ast", &path, "--prune-tests"]));
    assert_eq!(pruned, pruned_full, "pruning makes both modes equal");
}

#[test]
fn syntax_errors_exit_one_with_nothing_on_stdout() {
    let file = TempFile::new(
        "bad.ok",
        b"module app v1.0.0;\nmain() is int {\n    let x = 1 2;\n}\n",
    );
    for command in ["ast", "tokens", "ir"] {
        let output = run(&[command, file.path()]);
        if command == "tokens" {
            // The token stream itself is valid.
            assert_eq!(output.status.code(), Some(0));
            continue;
        }
        assert_eq!(output.status.code(), Some(1));
        assert!(stdout(&output).is_empty());
        let message = stderr(&output);
        assert!(
            message.starts_with(&format!(
                "{}:3:15: syntax error at \"2\": Expect \";\" after let declaration.\n",
                file.path()
            )),
            "{message}"
        );
        assert!(message.contains("3 |     let x = 1 2;\n"), "{message}");
    }
}

#[test]
fn lexical_errors_exit_one_for_both_commands() {
    let file = TempFile::new("lex.ok", b"module app v1.0.0; main() is int { \"open }\n");
    for command in ["ast", "tokens", "ir"] {
        let output = run(&[command, file.path()]);
        assert_eq!(output.status.code(), Some(1), "{command}");
        assert!(stdout(&output).is_empty(), "{command}");
        assert!(
            stderr(&output).contains("lexical error: Unterminated string."),
            "{command}"
        );
    }
}

#[test]
fn invalid_utf8_is_a_source_error() {
    let file = TempFile::new("latin1.ok", b"module app v1.0.0; // caf\xe9\n");
    for command in ["ast", "ir"] {
        let output = run(&[command, file.path()]);
        assert_eq!(output.status.code(), Some(1));
        assert!(stdout(&output).is_empty());
        assert!(stderr(&output).contains("not valid UTF-8 (invalid byte at offset 25)"));
    }
}

#[test]
fn unreadable_input_exits_three() {
    for command in ["ast", "ir"] {
        let output = run(&[command, "/nonexistent/okkama/input.ok"]);
        assert_eq!(output.status.code(), Some(3));
        assert!(stdout(&output).is_empty());
        assert!(stderr(&output).contains("cannot read `/nonexistent/okkama/input.ok`"));
    }
}

#[test]
fn usage_errors_exit_two() {
    for args in [
        &["ast"][..],
        &["ast", "a.ok", "b.ok"],
        &["ast", "a.ok", "--format", "xml"],
        &["ast", "a.ok", "--mode", "debug"],
        &["ast", "a.ok", "--format"],
        &["tokens", "a.ok", "--spans"],
        &["tokens", "a.ok", "--format", "tree"],
        &["ast", "a.ok", "--colour"],
        &["ir"],
        &["ir", "-", "b.ok"],
        &["ir", "a.ok", "--format", "json"],
        &["ir", "a.ok", "--format"],
        &["ir", "a.ok", "--spans"],
        &["ir", "a.ok", "--mode", "production"],
        &["run", "--frobnicate", "a.ok"],
        &["compile", "a.ok"],
        &["jit", "a.ok"],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(stdout(&output).is_empty(), "{args:?}");
        assert!(stderr(&output).contains("okkama:"), "{args:?}");
    }
}

#[test]
fn every_project_example_parses() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut count = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "ok") {
            count += 1;
            let output = run(&["ast", path.to_str().unwrap(), "--format", "json"]);
            assert_eq!(
                output.status.code(),
                Some(0),
                "{}: {}",
                path.display(),
                stderr(&output)
            );
        }
    }
    assert!(count >= 5);
}

#[test]
fn check_reports_errors_that_only_lowering_finds() {
    // #317: what `okkama run` rejects at compile time, `okkama check` rejects.
    let grow = "module app v1.0.0; \
        object Box<T> { has value is T; Box(:value); } \
        object Grow<T> { has value is T; Grow(:value); \
        deeper(depth is int) is int { if depth == 0 { return 0; } Grow(value: Box(value: value)).deeper(depth - 1) + 1; } } \
        main() is int { Grow(value: 1).deeper(3); }";
    let output = run_stdin(&["check", "-"], grow.as_bytes());
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("semantic error: The program requests a chain of more than 256 generic specializations"),
        "{}",
        stderr(&output)
    );
    let spin = "module app v1.0.0; object Spin { Spin(); spin(n is int) is int { n + self.spin(n + 1); } } main() is int { Spin().spin(0); }";
    let output = run_stdin(&["check", "-"], spin.as_bytes());
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(stderr(&output).contains("Infinite recursion"), "{}", stderr(&output));
}

/// #1221: `okkama check` warns about a literal pattern of the standard `Regex` that is not Dialect 1, at the
/// scalar the runtime would name, and passes (exit 0); a valid literal says nothing. Checking std/regex.ok
/// itself warns about the pattern its test builds on purpose to catch the throw.
#[test]
fn check_warns_about_an_invalid_literal_regex_pattern() {
    let source = "module app v1.0.0;\n\nimport \"regex\" take Regex;\n\nmain() is int {\n    Regex(\"\\\\p{Foo}+\").found(\"a\");\n    Regex(\"\\\\d+\").found(\"1\");\n    0;\n}\n";
    let output = run_stdin(&["check", "-"], source.as_bytes());
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stderr(&output),
        "<stdin>:6:16: warning: Regex throws RegexError.pattern at offset 3: unknown Unicode property \"Foo\"\n"
    );
    let pattern = std_dir().join("regex.ok");
    let output = run(&["check", pattern.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        stderr(&output).ends_with(":28: warning: Regex throws RegexError.pattern at offset 3: invalid regex expression\n"),
        "{}",
        stderr(&output)
    );
}

/// #1215 (Fable's audit): an `Iterating` source calls the role's `cursor()` right after the source, before a
/// `reduce`'s initial value, and that call can fail: a Future awaited in the initial value is not yet awaited in the
/// handler, so it is reported.
#[test]
fn check_keeps_a_future_awaited_after_a_failing_cursor_pending_in_the_handler() {
    let program = |source: &str| format!("module app v1.0.0; \
        import \"collections/iteration\" take Cursor, Iterating; \
        enum Stop is Error = (stop); \
        object C {{ has n is int = 0; C(); async inc() is ^C {{ ^n = n + 1; }} value() is int {{ n; }} }} \
        object Bad does Iterating<int> {{ Bad(); cursor() is Cursor<int> {{ throw Stop.stop if 1 > 0; [1, 2].cursor(); }} }} \
        async main() is int {{ let items is Iterating<int> = Bad(); let pending = C().inc(); \
        let n = try {{ {source} }} catch e is Stop {{ 7; }}; n; }}");
    let reduced = program("items.reduce((await pending).value()) -> sum, x { sum + x; };");
    let output = run_stdin(&["check", "-"], reduced.as_bytes());
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("binding \"pending\" can leave scope without consumption"),
        "{}",
        stderr(&output)
    );
    // Awaited before the source is read, it is discharged in the handler.
    let awaited = program("let first = (await pending).value(); items.reduce(first) -> sum, x { sum + x; };");
    let output = run_stdin(&["check", "-"], awaited.as_bytes());
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
}

/// #1194: `okkama check` refuses a statement that drops a lazy Future and accepts the ways of using one.
#[test]
fn check_refuses_a_dropped_future_and_accepts_a_used_one() {
    let program = |body: &str| {
        format!(
            "module app v1.0.0; enum Stop is Error = (stop); \
             object W {{ W(); async run() is int {{ 1; }} give() is Future<int> {{ W().run(); }} \
               use(f is Future<int>) is int {{ 0; }} }} \
             async main() is int {{ {body} }}"
        )
    };
    let output = run_stdin(&["check", "-"], program("W().run(); 0;").as_bytes());
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("semantic error: Future result must be used: an async call runs only when its Future is awaited or spawned"),
        "{}",
        stderr(&output)
    );
    for body in [
        "await W().run();",
        "try { await W().run(); } catch e is Stop { 0; };",
        "spawn W().run(); 0;",
        "await W().give();",
        "W().use(f: W().run());",
        "let f = W().run(); f.cancel(); 0;",
    ] {
        let output = run_stdin(&["check", "-"], program(body).as_bytes());
        assert_eq!(output.status.code(), Some(0), "{body}: {}", stderr(&output));
    }
}

#[test]
fn check_reports_warnings_without_failing() {
    let source = "module app v1.0.0; main() is int { let n = 2; for 0..n -> index { index; } }";
    let output = run_stdin(&["check", "-"], source.as_bytes());
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stdout(&output).is_empty());
    assert_eq!(
        stderr(&output),
        "<stdin>:1:47: warning: For loop value is undefined when its source is empty: the body may not run\n"
    );
    let output = run_stdin(
        &["check", "-"],
        b"module app v1.0.0; main() is int { let a = 1 + true; let b = missing; 0; }",
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        "<stdin>:1:44: semantic error: Operator + cannot be applied to int and bool\n\
         <stdin>:1:62: semantic error: Undefined variable \"missing\"\n"
    );
}

#[test]
fn several_files_form_one_module() {
    // §5.1: файлы — одно пространство объявлений; ошибка — у своего файла.
    let main = TempFile::new(
        "multi-main.ok",
        b"module app v1.0.0;\nmain() is int { Greeter().code(); }\n",
    );
    let part = TempFile::new(
        "multi-part.ok",
        b"module app v1.0.0;\nobject Greeter { Greeter(); code() is int { 7; } }\n",
    );
    let output = run(&["check", main.path(), part.path()]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let output = run(&["ir", main.path(), part.path()]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stdout(&output).contains("object Greeter {"));
    let other = TempFile::new(
        "multi-other.ok",
        b"module app v1.0.1;\nobject Greeter { Greeter(); }\nmain() is int { 1; }\n",
    );
    let output = run(&["check", main.path(), other.path()]);
    assert_eq!(output.status.code(), Some(1));
    let text = stderr(&output);
    assert!(
        text.contains(&format!(
            "{}:1:1: semantic error: module \"app\" has conflicting versions \"v1.0.0\" and \"v1.0.1\"",
            other.path()
        )),
        "{text}"
    );
    assert!(
        text.contains("semantic error: Module declares main() more than once"),
        "{text}"
    );
}

/// A temporary directory tree that is removed when dropped.
struct TempTree(PathBuf);

impl TempTree {
    fn new(name: &str, files: &[(&str, &str)]) -> TempTree {
        let root =
            std::env::temp_dir().join(format!("okkama-cli-tree-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (path, text) in files {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        TempTree(root)
    }

    fn path(&self, relative: &str) -> String {
        self.0.join(relative).to_str().unwrap().to_string()
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Проект blade: зависимость `web` со своим `util` и своей зависимостью
/// `json`, плюс файлы в `pkg/`, которые не должны ничего перехватить.
fn blade_project(name: &str) -> TempTree {
    TempTree::new(
        name,
        &[
            (
                "blade.toml",
                "[module]\nname = \"app\"\n\n[dependencies]\nweb = \"12.3.0\"\n",
            ),
            (
                "src/main.ok",
                "module app;\nimport \"io/stdout\" take Stdout;\nimport \"util\" take Greeting;\n\
                 import \"pkg/web/router\" take Router;\n\
                 main() is int { Stdout().writeln(Greeting().text(), \" \", Router().route()); 0; }\n",
            ),
            (
                "src/util.ok",
                "module app/util;\nobject Greeting { Greeting(); text() is string { \"app\"; } }\n",
            ),
            (
                "pkg/web/blade.toml",
                "[module]\nname = \"web\"\n\n[dependencies]\njson = \"1.0.0\"\n",
            ),
            (
                "pkg/web/router.ok",
                "module web/router;\nimport \"util\" take Path;\nimport \"pkg/json/codec\" take Codec;\n\
                 object Router { Router(); route() is string { Path().text() + \"+\" + Codec().name(); } }\n",
            ),
            (
                "pkg/web/util.ok",
                "module web/util;\nobject Path { Path(); text() is string { \"web\"; } }\n",
            ),
            ("pkg/json/blade.toml", "[module]\nname = \"json\"\n"),
            (
                "pkg/json/codec.ok",
                "module json/codec;\nobject Codec { Codec(); name() is string { \"json\"; } }\n",
            ),
            (
                "pkg/util.ok",
                "module trap/util;\nobject Path { Path(); }\n",
            ),
            (
                "pkg/io/stream.ok",
                "module io/stream;\nobject Hijack { Hijack(); }\n",
            ),
        ],
    )
}

fn in_dir(dir: &str, args: &[&str]) -> Output {
    okkama()
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

#[test]
fn blade_project_imports_resolve_from_package_roots_and_lib() {
    let project = blade_project("resolve");
    let main = project.path("src/main.ok");
    for cwd in [
        project.path(""),
        project.path("src"),
        std::env::temp_dir().to_str().unwrap().to_string(),
    ] {
        let output = in_dir(&cwd, &["run", &main]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert_eq!(stdout(&output), "app web+json\n");
    }
}

/// #1534: the folder of a package, a folder of the project that std has too, and a folder of std; from the source and
/// from the bytecode. A package that is not a dependency is refused as for one file.
#[test]
fn folders_of_packages_the_project_and_std_are_imported() {
    let project = blade_project("folders");
    let write = |file: &str, text: &str| {
        let file = project.path(file);
        std::fs::create_dir_all(std::path::Path::new(&file).parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        file
    };
    write("src/io/mine.ok", "module app/io/mine;\nobject Mine { Mine(); text() is string { \"mine\"; } }\n");
    let main = write(
        "src/folders.ok",
        "module app;\nimport \"io/*\";\nimport \"pkg/web/*\";\nimport \"pkg/web/*\" take Path;\n\
         main() is int { io.Stdout().writeln(io.Mine().text(), \" \", web.Router().route(), \" \", Path().text()); 0; }\n",
    );
    let output = in_dir(&project.path(""), &["run", &main]);
    assert_eq!((stdout(&output).as_str(), stderr(&output).as_str()), ("mine web+json web\n", ""));
    let built = project.path("folders.spb");
    let output = in_dir(&project.path(""), &["build", &main, "-o", &built]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&in_dir(&project.path(""), &["exec", &built])), "mine web+json web\n");

    let undeclared = write("src/undeclared.ok", "module app;\nimport \"pkg/json/*\" take Codec;\nmain() is int { 0; }\n");
    let text = stderr(&in_dir(&project.path(""), &["check", &undeclared]));
    assert!(text.contains(":2:8: semantic error: \"json\" is not a dependency"), "{text}");
}

#[test]
fn blade_project_rejects_undeclared_dependencies_and_file_versions() {
    let project = blade_project("reject");
    let undeclared = project.path("src/undeclared.ok");
    std::fs::write(
        &undeclared,
        "module app;\nimport \"pkg/json/codec\" take Codec;\nmain() is int { 0; }\n",
    )
    .unwrap();
    let text = stderr(&in_dir(&project.path(""), &["check", &undeclared]));
    assert!(
        text.contains(
            ":2:8: semantic error: \"json\" is not a dependency: add it to [dependencies] in "
        ),
        "{text}"
    );

    let versioned = project.path("src/versioned.ok");
    std::fs::write(&versioned, "module app v1.0.0;\nmain() is int { 0; }\n").unwrap();
    let text = stderr(&in_dir(&project.path(""), &["check", &versioned]));
    assert!(
        text.contains(
            ":1:12: semantic error: Module version v1.0.0 is not allowed in a blade project"
        ),
        "{text}"
    );

    let codec = project.path("pkg/json/codec.ok");
    let original = std::fs::read_to_string(&codec).unwrap();
    std::fs::write(
        &codec,
        original.replace("module json/codec;", "module json/codec v1.0.0;"),
    )
    .unwrap();
    let text = stderr(&in_dir(
        &project.path(""),
        &["check", &project.path("src/main.ok")],
    ));
    assert!(
        text.contains("pkg/json/codec.ok:1:19: semantic error: Module version v1.0.0"),
        "{text}"
    );

    // Вне blade-проекта `pkg/` — обычный подкаталог.
    let loose = TempTree::new(
        "loose",
        &[
            (
                "main.ok",
                "module loose;\nimport \"pkg/shapes\" take Square;\nmain() is int { Square().side(); }\n",
            ),
            (
                "pkg/shapes.ok",
                "module pkg/shapes;\nobject Square { Square(); side() is int { 4; } }\n",
            ),
        ],
    );
    let output = in_dir(&loose.path(""), &["run", &loose.path("main.ok")]);
    assert_eq!(output.status.code(), Some(4), "{}", stderr(&output));
}

/// Sparrow refuses a function whose live registers exceed its compile budget.
#[test]
fn functions_with_huge_frames_are_refused_by_sparrow() {
    let count = 20_000;
    let lets: String = (0..count).map(|i| format!("        let v{i} = seed + {i};\n")).collect();
    let values: Vec<String> = (0..count).map(|i| format!("v{i}")).collect();
    let source = format!(
        "module app v1.0.0;\nobject Wide {{\n    Wide();\n    sum(seed is int) is int {{\n{lets}        let values is @int = [{}];\n        values.reduce(0) -> total, value {{ total + value; }};\n    }}\n}}\nmain() is int {{ let wide = Wide(); (wide.sum(1) + wide.sum(2)) % 251; }}\n",
        values.join(", ")
    );
    let file = TempFile::new("wide-frame.ok", source.as_bytes());
    let output = okkama().args(["run"]).arg(&file.0).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("Wide.sum: compiling it would take more than 256 MiB"),
        "{}",
        stderr(&output)
    );
}

/// A `cell::Cell` stays in synchronous code (#152): a field cannot hold one
/// and an async action cannot use one; a sync action that does may be called
/// from async code.
#[test]
fn a_cell_stays_in_synchronous_code() {
    let source = "module app v1.0.0;\nimport \"cell\" take Cell;\n\
        object Counter { has count is @Cell<int>; Counter() { count = []; } }\n\
        object Work {\n    Work();\n    async total(items is @int) is int { let sum = Cell(0); sum.value(); }\n\
        sum(items is @int) is int { let sum = Cell(0); for items -> item { sum.replace(sum.value() + item); } sum.value(); }\n\
        async fine(items is @int) is int { self.sum(items); }\n}\n\
        async main() is int { await Work().fine([1]); }\n";
    let mut child = okkama()
        .args(["check", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn okkama");
    child.stdin.take().unwrap().write_all(source.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    let stderr = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("Field \"count\" cannot hold a Cell"), "{stderr}");
    assert!(stderr.contains("A Cell cannot be used in an async action"), "{stderr}");
    assert_eq!(stderr.matches("error").count(), 2, "{stderr}");
}

#[test]
fn an_uncaught_error_text_keeps_its_payload_on_one_line() {
    // #306: a string payload is an Okkama literal, so a newline in it does
    // not split the report.
    let source = b"module app v1.0.0;\nenum Ferr is Error = (text(s is string));\nmain() is int { throw Ferr.text(\"line1\\nline2 \\\"q\\\"\"); }\n";
    let mut command = okkama();
    command.args(["run", "-"]).env("OKKAMA_TRACE", "off");
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    child.stdin.take().unwrap().write_all(source).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stderr(&output), "Ferr: Ferr.text(\"line1\\nline2 \\\"q\\\"\")\n");
}

/// A cancelled process worker (#359): its Future settles Cancelled once the
/// child has stopped and been reaped, as on Sparrow, and a worker cancelled
/// before its process started never starts (it used to run to its end and
/// print after the cancel).
#[test]
fn a_cancelled_worker_stops_before_its_future_settles() {
    let source = "module app v1.0.0;\n\
        import \"io/stdout\" take Stdout;\n\
        import \"time\" take Duration, Second, SystemClock;\n\
        object W {\n    W();\n\
            noisy() is int { Stdout().writeln(\"worker ran\"); 1; }\n\
            slow(count is int) is int { (0..count).reduce(0) -> total, i { total + i; }; }\n}\n\
        async main() is int {\n\
            let early = spawn W().noisy();\n\
            early.cancel();\n\
            let first = try { await early; } catch e is Cancelled { -1; };\n\
            let late = spawn W().slow(count: 100000000000);\n\
            await SystemClock().wait(Duration(Second));\n\
            late.cancel();\n\
            let second = try { await late; } catch e is Cancelled { -1; };\n\
            Stdout().writeln(first.string() + \" \" + second.string() + \" \" + early.cancelled().string() + \" \" + late.cancelled().string());\n\
            await SystemClock().wait(Duration(2 * Second));\n\
            Stdout().writeln(\"end\");\n\
            0;\n}\n";
    let file = TempFile::new("cancelled-worker.ok", source.as_bytes());
    let started = std::time::Instant::now();
    let output = okkama().args(["run"]).arg(&file.0).output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), "-1 -1 true true\nend\n");
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
}

/// #483, #484: a cursor loop owns each cursor for one step. The step's region
/// takes the cursor before `available()`, `successor()` is not tracked by the
/// scope around the loop, and the step closes keeping the new cursor: no
/// record of a past cursor stays behind, whatever the number of steps.
#[test]
fn traversal_steps_own_their_cursor_and_keep_no_record_of_past_ones() {
    let source = TempFile::new(
        "steps.ok",
        b"module app v1.0.0;\n\
          import \"collections/iteration\" take Iterating, Cursor, IterationEnded;\n\
          object Res { Res(); destroy {} }\n\
          object View does Iterating<int> { has res is Res; View(res is Res) { self.res = res; } cursor() is Cursor<int> { Step(res, 0); } }\n\
          object Step does Cursor<int> { has res is Res; has at is int; Step(res is Res, at is int) { self.res = res; self.at = at; }\n\
              available() is bool { at < 3; } item() is int { at; } successor() is Cursor<int> { Step(res, at + 1); } }\n\
          main() is int { for View(Res()) -> n { n; } 0; }\n",
    );
    let output = okkama().args(["ir", source.path()]).output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    let main = &text[text.find("func @main").expect("main")..];
    let main = &main[..main.find("\n}").expect("end of main")];
    let line = |needle: &str| {
        main.lines()
            .find(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("no {needle} in\n{main}"))
            .trim()
            .to_string()
    };
    let value = |line: &str| line.split(':').next().unwrap().trim().to_string();
    // The source is adopted by the scope around the loop.
    let source_wrap = value(&line("= role.wrap"));
    assert!(main.contains(&format!("region.adopt %0, {source_wrap}")), "{main}");
    // The step's region takes the cursor before available().
    let step_region = value(main.lines().filter(|line| line.contains("= region.enter")).nth(1).expect("a step region").trim());
    let adopt = main.find(&format!("region.adopt {step_region},")).expect("the step adopts its cursor");
    assert!(adopt < main.find("available()").unwrap(), "{main}");
    // successor() is kept by the step's close and tracked nowhere.
    let successor = value(&line("successor()"));
    assert!(main.contains(&format!("region.leave {step_region}, keep {successor}")), "{main}");
    assert!(!main.contains(&format!("region.track %0, {successor}")), "{main}");
}

// ---- okkama man (#512)

#[test]
fn man_keyword_search_covers_paths_names_and_summaries_and_validates_arguments() {
    let dir = std::env::temp_dir().join(format!("okkama-man-search-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("area")).unwrap();
    std::fs::write(dir.join("area/demo.ok"), "module area/demo;\n\n// Module overview.\n\n// Unusual résumé.\nobject Widget {\n    // Send a parcel.\n    send() is void {}\n    // Hidden needle.\n    hidden secret() is void {}\n}\n// Hidden needle.\nhidden object Secret { Secret() {} }\n").unwrap();
    let search = |args: &[&str]| okkama().arg("man").args(args)
        .env("OKKAMA_STDLIB_DIR", &dir).env_remove("OKKAMA_IMPORT_DIRS")
        .env_remove("PAGER").output().unwrap();
    for query in ["AREA/DEMO", "widget", "RÉSUMÉ", "parcel"] {
        let output = search(&["-k", query]);
        assert!(output.status.success(), "{}", stderr(&output));
        assert!(stdout(&output).contains("area/demo"), "{}", stdout(&output));
    }
    let output = search(&["--format", "markdown", "-k", "parcel"]);
    assert!(stdout(&output).contains("Widget.send"), "{}", stdout(&output));
    let output = search(&["-k", "needle"]);
    assert!(output.status.success());
    assert!(stdout(&output).contains("No matches"));
    assert!(!stdout(&output).contains("Secret"));
    for args in [&["-k"][..], &["-k", ""], &["-k", "x", "area/demo"], &["-k", "x", "-k", "y"]] {
        assert_eq!(search(args).status.code(), Some(2), "{args:?}");
    }
    assert!(stdout(&man(&["--help"])).contains("-k QUERY"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn man_declaration_links_include_external_modules_and_warn_without_failing() {
    let dir = std::env::temp_dir().join(format!("okkama-man-links-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("other.ok"), "module other;\n// The external role.\nrole Writing { write() is void; }\n").unwrap();
    let file = dir.join("app.ok");
    std::fs::write(&file, "module app;\n\n// See [Thing.write], [other.Writing], [Missing].\n\nobject Thing {\n    write(x is int) is void {}\n    write(x is string) is void {}\n}\n").unwrap();
    for format in ["text", "markdown", "man", "html", "json"] {
        let output = man(&["--format", format, file.to_str().unwrap()]);
        assert!(output.status.success(), "{}", stderr(&output));
        let page = stdout(&output);
        assert!(page.contains("okkama-doc:/app#Thing.write"), "{page}");
        assert!(page.contains("okkama-doc:/other#Writing"), "{page}");
        if format == "html" { assert!(page.contains("href=\"other.html#Writing\""), "{page}"); }
        assert!(stderr(&output).contains("warning: unresolved documentation link [Missing]"), "{}", stderr(&output));
        assert!(stderr(&output).contains("app.ok:3:"));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// A bounded protocol client for the documentation regressions (#513).
struct DocLsp {
    child: std::process::Child,
    input: std::process::ChildStdin,
    messages: std::sync::mpsc::Receiver<serde_json::Value>,
    next: u32,
}

impl DocLsp {
    fn new() -> Self {
        Self::with_stdlib(&std_dir())
    }

    fn with_stdlib(stdlib: &std::path::Path) -> Self {
        let mut child = okkama().arg("lsp").env("OKKAMA_STDLIB_DIR", stdlib)
            .env_remove("OKKAMA_IMPORT_DIRS").stdin(Stdio::piped()).stdout(Stdio::piped())
            .stderr(Stdio::null()).spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
        let (sender, messages) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(Some(message)) = lsp_server::Message::read(&mut output) {
                if sender.send(serde_json::to_value(message).unwrap()).is_err() { break; }
            }
        });
        let mut client = Self { child, input, messages, next: 0 };
        client.request("initialize", serde_json::json!({"capabilities": {}}));
        client.notify("initialized", serde_json::json!({}));
        client
    }

    fn send(&mut self, message: serde_json::Value) {
        let text = message.to_string();
        write!(self.input, "Content-Length: {}\r\n\r\n{}", text.len(), text).unwrap();
        self.input.flush().unwrap();
    }

    fn notify(&mut self, method: &str, params: serde_json::Value) {
        self.send(serde_json::json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    fn request(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        self.next += 1;
        let id = self.next;
        self.send(serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let message = self.messages.recv_timeout(std::time::Duration::from_secs(20)).expect("LSP response within 20 seconds");
            if message.get("id") == Some(&serde_json::json!(id)) {
                assert!(message.get("error").is_none(), "{message}");
                return message["result"].clone();
            }
        }
    }
}

#[test]
fn lsp_doc_std_completion_resolves_links_from_unsaved_public_model() {
    let dir = std::env::temp_dir().join(format!("okkama-lsp-std-doc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let library = "module demo;\n// See [First].\nobject First {\n    First() {}\n    // Member [First.send].\n    send(x is int = 2) is void {}\n}\nhidden object Secret { Secret() {} }\n";
    let file = dir.join("demo.ok");
    std::fs::write(&file, library).unwrap();
    let imported_uri = format!("file://{}", file.display());
    let uri = format!("file://{}", dir.join("app.ok").display());
    let text = "module app;\nmain() is int { std.demo.";
    let mut client = DocLsp::with_stdlib(&dir);
    client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": imported_uri, "version": 1, "text": library.replace("Member", "Unsaved member")}}));
    client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": uri, "version": 1, "text": text}}));
    let completion = client.request("textDocument/completion", serde_json::json!({"textDocument": {"uri": uri}, "position": {"line": 1, "character": text.lines().nth(1).unwrap().len()}}));
    let items = completion.as_array().unwrap();
    assert!(!items.iter().any(|item| item["label"] == "Secret"));
    let first = items.iter().find(|item| item["label"] == "First").unwrap();
    assert!(first["documentation"]["value"].as_str().unwrap().contains("Unsaved member"));
    let resolved = client.request("completionItem/resolve", first.clone());
    let documentation = resolved["documentation"]["value"].as_str().unwrap();
    assert!(documentation.contains("Unsaved member"), "{documentation}");
    assert!(documentation.contains("x is int = 2"));
    assert!(documentation.contains("[First.send](okkama-doc:/demo#First.send)"));
    assert!(!documentation.contains("Secret"));
    client.notify("textDocument/didChange", serde_json::json!({"textDocument": {"uri": imported_uri, "version": 2}, "contentChanges": [{"text": library.replace("object First", "hidden object First")}]}));
    let hidden = client.request("completionItem/resolve", first.clone());
    assert!(hidden.get("documentation").is_none(), "{hidden}");
    client.request("shutdown", serde_json::Value::Null);
    client.notify("exit", serde_json::Value::Null);
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

impl DocLsp {
    /// `request`, with the notifications that came before its response.
    fn request_seeing(&mut self, method: &str, params: serde_json::Value) -> Vec<serde_json::Value> {
        self.next += 1;
        let id = self.next;
        self.send(serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let mut seen = Vec::new();
        loop {
            let message = self.messages.recv_timeout(std::time::Duration::from_secs(20)).expect("LSP response within 20 seconds");
            if message.get("id") == Some(&serde_json::json!(id)) {
                return seen;
            }
            seen.push(message);
        }
    }
}

/// #1195: the language server shows an `accessor` note as Information, with its code; a warning stays a Warning.
#[test]
fn lsp_shows_an_accessor_note_as_information() {
    let dir = std::env::temp_dir().join(format!("okkama-lsp-accessor-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let text = "module wallet;\n\n// A sum of money.\nobject Wallet {\n    has cents is int;\n\n    // A wallet of cents.\n    Wallet(:cents);\n\n    // The cents.\n    cents() is int {\n        let spare = 1;\n        cents;\n    }\n\n    // The cents again.\n    amount() is int {\n        cents;\n    }\n}\n";
    std::fs::write(dir.join("wallet.ok"), text).unwrap();
    let uri = format!("file://{}", dir.join("wallet.ok").display());
    let mut client = DocLsp::with_stdlib(&std_dir());
    client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": uri, "version": 1, "text": text}}));
    let seen = client.request_seeing("textDocument/documentSymbol", serde_json::json!({"textDocument": {"uri": uri}}));
    let published = seen
        .iter()
        .find(|message| message["method"] == "textDocument/publishDiagnostics" && message["params"]["uri"] == uri.as_str())
        .expect("the file's diagnostics");
    let found: Vec<(u64, String, u64)> = published["params"]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| (d["range"]["start"]["line"].as_u64().unwrap(), d["code"].as_str().unwrap_or("").to_string(), d["severity"].as_u64().unwrap()))
        .collect();
    // LSP severities: 2 Warning, 3 Information.
    assert_eq!(found, [(11, "unused-let".to_string(), 2), (16, "accessor".to_string(), 3)], "{published}");
    client.request("shutdown", serde_json::Value::Null);
    client.notify("exit", serde_json::Value::Null);
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1634: the language server names keyed actions as declared, with the same ranges as `okkama lint`: the
/// accessor `get(=> "email")` as Information and the unused hidden `probe(=> "email")` as a Warning.
#[test]
fn lsp_names_keyed_actions_as_declared() {
    let dir = std::env::temp_dir().join(format!("okkama-lsp-keyed-lint-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let text = "module users;\n\n// A user.\nobject User {\n    has email is string;\n\n    // A user with an address.\n    User(:email);\n\n    // The address.\n    get(=> \"email\") is string {\n        email;\n    }\n\n    // Never asked.\n    hidden probe(=> \"email\") is int {\n        1;\n    }\n}\n";
    std::fs::write(dir.join("users.ok"), text).unwrap();
    let uri = format!("file://{}", dir.join("users.ok").display());
    let mut client = DocLsp::with_stdlib(&std_dir());
    client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": uri, "version": 1, "text": text}}));
    let seen = client.request_seeing("textDocument/documentSymbol", serde_json::json!({"textDocument": {"uri": uri}}));
    let published = seen
        .iter()
        .find(|message| message["method"] == "textDocument/publishDiagnostics" && message["params"]["uri"] == uri.as_str())
        .expect("the file's diagnostics");
    let found: Vec<(u64, u64, u64, String, u64, String)> = published["params"]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            let range = &d["range"];
            (
                range["start"]["line"].as_u64().unwrap(),
                range["start"]["character"].as_u64().unwrap(),
                range["end"]["character"].as_u64().unwrap(),
                d["code"].as_str().unwrap_or("").to_string(),
                d["severity"].as_u64().unwrap(),
                d["message"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(found.len(), 2, "{published}");
    let (line, start, end, code, severity, message) = &found[0];
    assert_eq!((*line, *start, *end, code.as_str(), *severity), (10, 4, 7, "accessor", 3), "{published}");
    assert!(message.starts_with("action `get(=> \"email\")` of `User` returns its stored field `email`"), "{message}");
    let (line, start, end, code, severity, message) = &found[1];
    assert_eq!((*line, *start, *end, code.as_str(), *severity), (15, 11, 16, "unused-hidden", 2), "{published}");
    assert_eq!(message, "hidden action `probe(=> \"email\")` of `User` is never called");
    client.request("shutdown", serde_json::Value::Null);
    client.notify("exit", serde_json::Value::Null);
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1640: `okkama lint` takes a file with its module's other files, as the editor and `okkama check` do: alone or
/// with them on the command line, in one directory, in another one, or listed by a project's `[build] entry`. A
/// finding is said once, under the name the file was given.
#[test]
fn lint_takes_the_files_of_a_module_together() {
    let dir = std::env::temp_dir().join(format!("okkama-lint-module-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("far")).unwrap();
    let dir = dir.canonicalize().unwrap();
    let app = "module demo;\n\n// The program.\nobject Application {\n    has port is int;\n\n    // On a port.\n    Application(:port);\n\n    // The port.\n    port() is int {\n        port;\n    }\n\n    // The answer.\n    answer() is int {\n        Service().number();\n    }\n}\n\nmain() is int {\n    Application(port: 1).answer();\n}\n";
    let services = "module demo;\n\n// A service.\nobject Service {\n    // Made.\n    Service();\n\n    // Its number.\n    number() is int {\n        let spare = 1;\n        42;\n    }\n}\n";
    let lint = |files: &[&str]| {
        let output = okkama().current_dir(&dir).arg("lint").args(files).env("OKKAMA_STDLIB_DIR", std_dir()).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stderr), "");
        let text = stdout(&output);
        let places: Vec<String> = text.lines().filter(|line| !line.starts_with(' '))
            .map(|line| line.split(": ").take(2).collect::<Vec<_>>().join(" ")).collect();
        (output.status.code(), places)
    };
    let said = |code: i32, places: &[&str]| (Some(code), places.iter().map(|place| place.to_string()).collect::<Vec<_>>());
    std::fs::write(dir.join("app.ok"), app).unwrap();
    std::fs::write(dir.join("services.ok"), services).unwrap();
    assert_eq!(lint(&["app.ok"]), said(0, &["app.ok:11:5 note[accessor]"]));
    assert_eq!(lint(&["app.ok", "services.ok"]), said(1, &["app.ok:11:5 note[accessor]", "services.ok:10:13 warning[unused-let]"]));
    assert_eq!(lint(&["services.ok", "app.ok"]), said(1, &["services.ok:10:13 warning[unused-let]", "app.ok:11:5 note[accessor]"]));
    // An error of a file both are analysed with, or are, is said once.
    std::fs::write(dir.join("services.ok"), services.replace("42;", "\"x\";")).unwrap();
    let (code, places) = lint(&["app.ok", "services.ok"]);
    assert_eq!((code, places.iter().filter(|place| place.starts_with("services.ok:11:9 error")).count()), (Some(1), 1), "{places:?}");
    // In another directory: only when it is given too.
    std::fs::remove_file(dir.join("services.ok")).unwrap();
    std::fs::write(dir.join("far/services.ok"), services).unwrap();
    let (code, places) = lint(&["app.ok"]);
    assert!(code == Some(1) && places.iter().any(|place| place.contains(" error")), "{places:?}");
    assert_eq!(lint(&["app.ok", "far/services.ok"]), said(1, &["app.ok:11:5 note[accessor]", "far/services.ok:10:13 warning[unused-let]"]));
    // A project lists its module's files.
    std::fs::write(dir.join("blade.toml"), "[module]\nname = \"demo\"\n[build]\nentry = [\"app.ok\", \"far/services.ok\"]\n").unwrap();
    assert_eq!(lint(&["app.ok"]), said(0, &["app.ok:11:5 note[accessor]"]));
    // Files of different modules stay apart.
    std::fs::remove_file(dir.join("blade.toml")).unwrap();
    std::fs::write(dir.join("far/services.ok"), services.replace("module demo;", "module other;")).unwrap();
    let (code, places) = lint(&["app.ok", "far/services.ok"]);
    assert!(code == Some(1) && places.iter().any(|place| place.starts_with("app.ok:") && place.contains(" error")), "{places:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// #1633: `okkama lint` and the language server report an idiom finding alike: the same rule, place (CLI 1-based,
/// LSP 0-based), stable code, Note severity (LSP Information), message, and the idiom's page (a line under the
/// CLI finding, the LSP `codeDescription`). An imported module's finding is its own file's, once: linting or
/// opening the importer does not repeat it. A file with tests (two passes) reports it once; an unrelated error
/// stays an error and the note stays; a generated file gets no lint finding while its errors still show.
#[test]
fn lint_and_editor_share_idiom_findings() {
    let dir = std::env::temp_dir().join(format!("okkama-idiom-parity-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let wallet = "module wallet;\n\n// A sum of money.\nobject Wallet {\n    has cents is int;\n\n    // A wallet of cents.\n    Wallet(:cents);\n\n    // The cents.\n    cents() is int {\n        cents;\n    }\n}\n";
    let app = "module app;\nimport \"wallet\" take Wallet;\n\n// A purse.\nobject Purse {\n    has wallet is Wallet;\n\n    // A purse around a wallet.\n    Purse(:wallet);\n\n    // The wallet.\n    wallet() is Wallet {\n        wallet;\n    }\n}\n\nmain() is int {\n    Purse(wallet: Wallet(cents: 1)).wallet().cents();\n}\n\ntest \"a purse keeps its wallet\" {\n    test.is(Purse(wallet: Wallet(cents: 2)).wallet().cents(), 2);\n}\n";
    std::fs::write(dir.join("wallet.ok"), wallet).unwrap();
    std::fs::write(dir.join("app.ok"), app).unwrap();
    let url = "https://github.com/Okkama-lang/okkama-idioms/blob/main/idioms/OI-002.md";
    let accessor = |what: &str, object: &str| {
        format!("action `{what}` of `{object}` returns its stored field `{what}`. Does the caller need the promised value, or is it making a decision that belongs to `{object}`? A semantic query can legitimately return a stored value (style guide 1.2)")
    };
    let lint = |name: &str| {
        let path = dir.join(name).display().to_string();
        let output = run(&["lint", &path]);
        (output.status.code(), stdout(&output).replace(&format!("{path}:"), ""))
    };
    let idiom = format!("    = idiom OI-002 (Behavioral Autonomy): {url}\n");
    assert_eq!(lint("wallet.ok"), (Some(0), format!("11:5: note[accessor]: {}\n{idiom}", accessor("cents", "Wallet"))));
    // The importer, with tests: its own accessor once, the wallet's not at all.
    assert_eq!(lint("app.ok"), (Some(0), format!("12:5: note[accessor]: {}\n{idiom}", accessor("wallet", "Purse"))));
    let partial = app.replace(".wallet().cents();\n}", ".wallet().cents() + \"x\";\n}");
    std::fs::write(dir.join("partial.ok"), &partial).unwrap();
    let (code, text) = lint("partial.ok");
    assert_eq!(code, Some(1), "{text}");
    assert!(text.starts_with("18:5: error: Operator + cannot be applied to int and string\n"), "{text}");
    assert!(text.ends_with(&format!("12:5: note[accessor]: {}\n{idiom}", accessor("wallet", "Purse"))), "{text}");
    let generated = format!("// Generated by gen.ok from wallet.txt. Do not edit.\n{wallet}");
    std::fs::write(dir.join("generated.ok"), &generated).unwrap();
    assert_eq!(lint("generated.ok"), (Some(0), String::new()));
    std::fs::write(dir.join("generated.ok"), generated.replace("        cents;", "        cents + \"x\";")).unwrap();
    let (code, text) = lint("generated.ok");
    assert_eq!((code, text.lines().count()), (Some(1), 1), "{text}");
    assert!(text.starts_with("13:9: error: "), "{text}");

    // The editor, with both files open: each file's finding once, in its own file, as lint reported it.
    let uri = |name: &str| format!("file://{}", dir.join(name).display());
    let mut client = DocLsp::with_stdlib(&std_dir());
    client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": uri("wallet.ok"), "version": 1, "text": wallet}}));
    client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": uri("app.ok"), "version": 1, "text": app}}));
    let seen = client.request_seeing("textDocument/documentSymbol", serde_json::json!({"textDocument": {"uri": uri("app.ok")}}));
    let last = |name: &str| {
        seen.iter()
            .rfind(|message| message["method"] == "textDocument/publishDiagnostics" && message["params"]["uri"] == uri(name).as_str())
            .unwrap_or_else(|| panic!("{name}'s diagnostics: {seen:?}"))["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .clone()
    };
    for (name, line, what, object) in [("wallet.ok", 10, "cents", "Wallet"), ("app.ok", 11, "wallet", "Purse")] {
        let found = last(name);
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        let d = &found[0];
        assert_eq!(d["range"]["start"], serde_json::json!({"line": line, "character": 4}), "{d}");
        assert_eq!(d["code"], "accessor", "{d}");
        assert_eq!(d["severity"], 3, "{d}");
        assert_eq!(d["message"], accessor(what, object).as_str(), "{d}");
        assert_eq!(d["codeDescription"]["href"], url, "{d}");
    }
    // A rule without an idiom has no page.
    let unused = wallet.replace("        cents;", "        let spare = 1;\n        cents;");
    client.notify("textDocument/didChange", serde_json::json!({"textDocument": {"uri": uri("wallet.ok"), "version": 2}, "contentChanges": [{"text": unused}]}));
    let seen = client.request_seeing("textDocument/documentSymbol", serde_json::json!({"textDocument": {"uri": uri("wallet.ok")}}));
    let found = seen
        .iter()
        .rfind(|message| message["method"] == "textDocument/publishDiagnostics" && message["params"]["uri"] == uri("wallet.ok").as_str())
        .expect("wallet's diagnostics")["params"]["diagnostics"]
        .clone();
    assert_eq!(found.as_array().unwrap().len(), 1, "{found}");
    assert_eq!(found[0]["code"], "unused-let", "{found}");
    assert!(found[0].get("codeDescription").is_none(), "{found}");
    client.request("shutdown", serde_json::Value::Null);
    client.notify("exit", serde_json::Value::Null);
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1017: checking a file that imports an open one does not replace the open
/// file's own diagnostics (its `unresolved-doc-link` warning; #1382: no
/// longer `missing-docs`, which the editor leaves out) with what the
/// importer's check sees of it, whichever of them is checked last.
#[test]
fn lsp_an_importer_does_not_replace_an_open_file_diagnostics() {
    let dir = std::env::temp_dir().join(format!("okkama-lsp-importer-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let library = "module a_lib;\n// See [Nowhere].\nobject Thing {\n    Thing() {}\n    bad() is int { missing; }\n}\n";
    let importer = "module z_app;\nimport \"a_lib\" take Thing;\nmain() is int { 0; }\n";
    std::fs::write(dir.join("a_lib.ok"), library).unwrap();
    std::fs::write(dir.join("z_app.ok"), importer).unwrap();
    let library_uri = format!("file://{}", dir.join("a_lib.ok").display());
    let importer_uri = format!("file://{}", dir.join("z_app.ok").display());
    let mut client = DocLsp::with_stdlib(&std_dir());
    let published = |seen: &[serde_json::Value]| -> Vec<serde_json::Value> {
        seen.iter()
            .filter(|message| message["method"] == "textDocument/publishDiagnostics" && message["params"]["uri"] == library_uri.as_str())
            .map(|message| message["params"].clone())
            .collect()
    };
    client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": library_uri, "version": 1, "text": library}}));
    client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": importer_uri, "version": 1, "text": importer}}));
    let opened = published(&client.request_seeing("textDocument/documentSymbol", serde_json::json!({"textDocument": {"uri": importer_uri}})));
    let own = opened.first().expect("the library's own diagnostics").clone();
    assert_eq!(own["version"], 1, "{own}");
    let count = own["diagnostics"].as_array().unwrap().len();
    assert!(own["diagnostics"].as_array().unwrap().iter().any(|d| d["code"] == "unresolved-doc-link"), "{own}");
    assert!(own["diagnostics"].as_array().unwrap().iter().all(|d| d["code"] != "missing-docs"), "{own}");
    // A change of the library checks it, then (sorted later) its importer.
    client.notify("textDocument/didChange", serde_json::json!({"textDocument": {"uri": library_uri, "version": 2}, "contentChanges": [{"text": library.replace("missing;", "missing; ")}]}));
    let changed = published(&client.request_seeing("textDocument/documentSymbol", serde_json::json!({"textDocument": {"uri": importer_uri}})));
    let last = changed.last().expect("the library's diagnostics again");
    assert_eq!(last["version"], 2, "{changed:?}");
    assert_eq!(last["diagnostics"].as_array().unwrap().len(), count, "{changed:?}");
    assert!(opened.iter().chain(&changed).all(|params| !params["version"].is_null()), "only the library publishes its own: {opened:?} {changed:?}");
    client.request("shutdown", serde_json::Value::Null);
    client.notify("exit", serde_json::Value::Null);
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1382: `okkama lsp` (its default invocation, over stdio) leaves out the
/// `missing-docs` warnings of undocumented public actions, an enum and its
/// cases, on open and after each edit, in the checked file and in an opened
/// import. Errors (type, syntax, an import's) and the other lint rules
/// (`unresolved-doc-link`, `unused-let`) still publish, and `okkama lint`
/// still reports `missing-docs` for the same file.
#[test]
fn lsp_leaves_out_missing_docs_and_publishes_the_rest() {
    let dir = std::env::temp_dir().join(format!("okkama-lsp-missing-docs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let library = "module shapes;\n// See [Nowhere].\nobject Shape {\n    Shape() {}\n    area() is int { 0; }\n}\nenum Kind = (round, square);\n";
    let app = "module app;\nimport \"shapes\" take Shape;\n\n// See [Missing].\nobject Box {\n    Box() {}\n    size() is int {\n        let spare = 1;\n        0;\n    }\n}\nenum Stage = (created, done);\nmain() is int { Shape().area(); }\n";
    std::fs::write(dir.join("shapes.ok"), library).unwrap();
    std::fs::write(dir.join("app.ok"), app).unwrap();
    let library_uri = format!("file://{}", dir.join("shapes.ok").display());
    let app_uri = format!("file://{}", dir.join("app.ok").display());
    let mut client = DocLsp::with_stdlib(&std_dir());
    // The last diagnostics published for `uri`: (line, code, severity, message).
    let last = |seen: &[serde_json::Value], uri: &str| -> Vec<(u64, String, u64, String)> {
        let params = seen.iter().rev()
            .find(|message| message["method"] == "textDocument/publishDiagnostics" && message["params"]["uri"] == uri)
            .unwrap_or_else(|| panic!("diagnostics of {uri}: {seen:?}"));
        params["params"]["diagnostics"].as_array().unwrap().iter().map(|d| (
            d["range"]["start"]["line"].as_u64().unwrap(),
            d["code"].as_str().unwrap_or("").to_string(),
            d["severity"].as_u64().unwrap(),
            d["message"].as_str().unwrap().to_string(),
        )).collect()
    };
    let codes = |found: &[(u64, String, u64, String)]| -> Vec<(u64, String)> {
        let mut codes: Vec<_> = found.iter().filter(|d| !d.1.is_empty()).map(|d| (d.0, d.1.clone())).collect();
        codes.sort();
        codes
    };
    let symbols = |client: &mut DocLsp, uri: &str| client.request_seeing("textDocument/documentSymbol", serde_json::json!({"textDocument": {"uri": uri}}));
    let change = |client: &mut DocLsp, uri: &str, version: i32, text: &str| client.notify("textDocument/didChange", serde_json::json!({"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": text}]}));

    client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": app_uri, "version": 1, "text": app}}));
    let opened = last(&symbols(&mut client, &app_uri), &app_uri);
    // LSP lines are 0-based: the doc link on 4, `spare` on 8.
    assert_eq!(codes(&opened), [(3, "unresolved-doc-link".to_string()), (7, "unused-let".to_string())], "{opened:?}");
    assert!(opened.iter().all(|d| d.2 != 1), "{opened:?}");

    // A type error after an edit publishes; `missing-docs` still does not.
    let typed = app.replace("main() is int { Shape().area(); }", "main() is int { let wrong is int = \"bad\"; wrong + Shape().area(); }");
    change(&mut client, &app_uri, 2, &typed);
    let found = last(&symbols(&mut client, &app_uri), &app_uri);
    assert!(found.iter().any(|d| d.0 == 12 && d.1.is_empty() && d.2 == 1), "{found:?}");
    assert!(found.iter().all(|d| d.1 != "missing-docs"), "{found:?}");
    // A syntax error publishes.
    change(&mut client, &app_uri, 3, &app.replace("let spare = 1;", "let = 1;"));
    let found = last(&symbols(&mut client, &app_uri), &app_uri);
    assert!(found.iter().any(|d| d.0 == 7 && d.2 == 1), "{found:?}");
    // Back to the documented-less text: the same set as on open.
    change(&mut client, &app_uri, 4, app);
    assert_eq!(last(&symbols(&mut client, &app_uri), &app_uri), opened);

    // An opened import publishes its own lint, without `missing-docs`.
    client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": library_uri, "version": 1, "text": library}}));
    let seen = symbols(&mut client, &library_uri);
    assert_eq!(codes(&last(&seen, &library_uri)), [(1, "unresolved-doc-link".to_string())], "{seen:?}");
    // Its error publishes on it and, copied, on the importer's import.
    change(&mut client, &library_uri, 2, &library.replace("area() is int { 0; }", "area() is int { \"text\"; }"));
    let seen = symbols(&mut client, &library_uri);
    let own = last(&seen, &library_uri);
    assert!(own.iter().any(|d| d.0 == 4 && d.2 == 1), "{own:?}");
    assert!(own.iter().all(|d| d.1 != "missing-docs"), "{own:?}");
    // The edit checks the library, then its open importer, in one batch.
    let importer = last(&seen, &app_uri);
    assert!(importer.iter().any(|d| d.0 == 1 && d.2 == 1 && d.3.contains("shapes.ok:5:")), "{importer:?}");
    assert!(importer.iter().all(|d| d.1 != "missing-docs"), "{importer:?}");
    client.request("shutdown", serde_json::Value::Null);
    client.notify("exit", serde_json::Value::Null);
    drop(client);

    // The standalone linter still reports them: the constructor and action, the enum and its cases.
    for (file, names) in [("app.ok", ["Box.Box", "Box.size", "Stage", "Stage.created", "Stage.done"]), ("shapes.ok", ["Shape.Shape", "Shape.area", "Kind", "Kind.round", "Kind.square"])] {
        let lint = okkama().args(["lint", dir.join(file).to_str().unwrap()]).env("OKKAMA_STDLIB_DIR", std_dir()).output().unwrap();
        let text = stdout(&lint);
        assert_eq!(text.matches("warning[missing-docs]").count(), names.len(), "{file}: {text}");
        for name in names {
            assert!(text.contains(&format!("warning[missing-docs]: public declaration `{name}` has no documentation")), "{file}: {name}: {text}");
        }
        assert!(text.contains("warning[unresolved-doc-link]"), "{file}: {text}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1017: copies of an imported file's errors go on the importer's first
/// import declaration, not on the first letters `import` in a comment.
#[test]
fn lsp_copies_of_imported_errors_go_on_the_first_import() {
    let dir = std::env::temp_dir().join(format!("okkama-lsp-first-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    std::fs::write(dir.join("lib.ok"), "module lib;\n// A thing.\nobject Thing {\n    // A thing.\n    Thing() {}\n    // Broken.\n    bad() is int { missing; }\n}\n").unwrap();
    let importer = "module app;\n// It is important that this comes first.\n\nimport \"lib\" take Thing;\nmain() is int { 0; }\n";
    std::fs::write(dir.join("app.ok"), importer).unwrap();
    let uri = format!("file://{}", dir.join("app.ok").display());
    let mut client = DocLsp::with_stdlib(&std_dir());
    client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": uri, "version": 1, "text": importer}}));
    let seen = client.request_seeing("textDocument/documentSymbol", serde_json::json!({"textDocument": {"uri": uri}}));
    let published = seen.iter().rev()
        .find(|message| message["method"] == "textDocument/publishDiagnostics" && message["params"]["uri"] == uri.as_str())
        .expect("the importer's diagnostics");
    let copies: Vec<&serde_json::Value> = published["params"]["diagnostics"].as_array().unwrap().iter()
        .filter(|diagnostic| diagnostic["message"].as_str().is_some_and(|text| text.starts_with("lib.ok:")))
        .collect();
    assert!(!copies.is_empty(), "{published}");
    for copy in copies {
        assert_eq!(copy["range"]["start"], serde_json::json!({"line": 3, "character": 0}), "{copy}");
    }
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1119: the copy of an imported file's error on the importer names the file as diagnostics name a found file,
/// relative to where the importer is when the file is under it (`sub/lib.ok`, not `lib.ok`), and by its path
/// otherwise.
#[test]
fn lsp_copies_of_imported_errors_name_the_file_as_diagnostics_do() {
    let dir = std::env::temp_dir().join(format!("okkama-lsp-imported-name-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let dir = dir.canonicalize().unwrap();
    let library = "module sub/lib;\n// A thing.\nobject Thing {\n    // A thing.\n    Thing() {}\n    // Broken.\n    bad() is int { missing; }\n}\n";
    std::fs::write(dir.join("sub/lib.ok"), library).unwrap();
    let elsewhere = std::env::temp_dir().join(format!("okkama-lsp-imported-elsewhere-{}", std::process::id()));
    std::fs::create_dir_all(&elsewhere).unwrap();
    let elsewhere = elsewhere.canonicalize().unwrap();
    std::fs::write(elsewhere.join("far.ok"), library.replace("module sub/lib", "module far")).unwrap();
    let mut client = DocLsp::with_stdlib(&std_dir());
    let copies = |client: &mut DocLsp, name: &str, text: &str| -> Vec<String> {
        let uri = format!("file://{}", dir.join(name).display());
        std::fs::write(dir.join(name), text).unwrap();
        client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": uri, "version": 1, "text": text}}));
        let seen = client.request_seeing("textDocument/documentSymbol", serde_json::json!({"textDocument": {"uri": uri}}));
        let published = seen.iter().rev()
            .find(|message| message["method"] == "textDocument/publishDiagnostics" && message["params"]["uri"] == uri.as_str())
            .expect("the importer's diagnostics");
        published["params"]["diagnostics"].as_array().unwrap().iter()
            .filter_map(|diagnostic| diagnostic["message"].as_str())
            .filter(|message| message.contains(".ok:"))
            .map(str::to_string)
            .collect()
    };
    let near = copies(&mut client, "app.ok", "module app;\nimport \"sub/lib\" take Thing;\nmain() is int { 0; }\n");
    assert!(!near.is_empty() && near.iter().all(|message| message.starts_with("sub/lib.ok:7: ")), "{near:?}");
    let import = format!("module other;\nimport \"{}\" take Thing;\nmain() is int {{ 0; }}\n", elsewhere.join("far").display());
    let far = copies(&mut client, "other.ok", &import);
    let expected = format!("{}:7: ", elsewhere.join("far.ok").display());
    assert!(!far.is_empty() && far.iter().all(|message| message.starts_with(&expected)), "{far:?}");
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
    std::fs::remove_dir_all(elsewhere).unwrap();
}

/// #1017: `exit` without `shutdown` ends the server with code 1; after
/// `shutdown`, with 0.
#[test]
fn lsp_exit_without_shutdown_ends_with_one() {
    for (shutdown, code) in [(false, 1), (true, 0)] {
        let mut client = DocLsp::with_stdlib(&std_dir());
        if shutdown {
            client.request("shutdown", serde_json::Value::Null);
        }
        client.notify("exit", serde_json::Value::Null);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let status = loop {
            if let Some(status) = client.child.try_wait().unwrap() {
                break status;
            }
            assert!(std::time::Instant::now() < deadline, "the server did not end");
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert_eq!(status.code(), Some(code), "shutdown first: {shutdown}");
    }
}

impl Drop for DocLsp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn lsp_doc_model_matches_man_and_tracks_open_change_and_close_of_imports() {
    let dir = std::env::temp_dir().join(format!("okkama-lsp-doc-integration-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let library = "module money;\n// Public [Money] and [Money.plus].\nobject Money {\n    // Create an amount.\n    Money() {}\n    // Integer amount.\n    plus(x is int = 1) is int { x; }\n    // Text amount.\n    plus(x is string) is string { x; }\n    // Private words.\n    hidden secret() is void {}\n}\n// Private type.\nhidden object Secret { Secret() {} }\n";
    let path = dir.join("money.ok");
    std::fs::write(&path, library).unwrap();
    let text = "module app;\nimport \"money\" take Money;\nmain() is int { let m = Money(); let _s = m.plus(\"x\"); m.plus(2); }\n";
    let uri = format!("file://{}", dir.join("app.ok").display());
    let imported_uri = format!("file://{}", path.display());
    let position = |needle: &str| serde_json::json!({"textDocument": {"uri": uri}, "position": {"line": 2, "character": text.lines().nth(2).unwrap().find(needle).unwrap() + 1}});
    let mut client = DocLsp::new();
    client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": uri, "languageId": "okkama", "version": 1, "text": text}}));
    let hover = client.request("textDocument/hover", position("plus(2)"));
    let start = text.lines().nth(2).unwrap().find("plus(2)").unwrap();
    assert_eq!(hover["range"], serde_json::json!({"start": {"line": 2, "character": start}, "end": {"line": 2, "character": start + 4}}));
    let hover = hover["contents"]["value"].as_str().unwrap();
    assert!(hover.contains("Integer amount"), "{hover}");
    assert!(hover.contains("x is int = 1"));
    assert!(!hover.contains("Text amount"));
    assert!(!hover.contains("Private"));
    let page = man(&["--format", "markdown", path.to_str().unwrap(), "Money.plus"]);
    assert!(page.status.success(), "{}", stderr(&page));
    assert!(stdout(&page).contains("Integer amount.") && stdout(&page).contains("Text amount."));
    let imported = client.request("textDocument/hover", serde_json::json!({"textDocument": {"uri": uri}, "position": {"line": 1, "character": 22}}));
    assert!(imported["contents"]["value"].as_str().unwrap().contains("[Money.plus](okkama-doc:/money#Money.plus)"));
    client.notify("textDocument/didOpen", serde_json::json!({"textDocument": {"uri": imported_uri, "languageId": "okkama", "version": 1, "text": library.replace("Integer amount", "Opened buffer")}}));
    let opened = client.request("textDocument/hover", position("plus(2)"));
    assert!(opened["contents"]["value"].as_str().unwrap().contains("Opened buffer"), "{opened}");
    client.notify("textDocument/didChange", serde_json::json!({"textDocument": {"uri": imported_uri, "version": 2}, "contentChanges": [{"text": library.replace("Integer amount", "Changed buffer")}]}));
    let changed = client.request("textDocument/hover", position("plus(2)"));
    assert!(changed["contents"]["value"].as_str().unwrap().contains("Changed buffer"), "{changed}");
    let completion = client.request("textDocument/completion", position("plus(2)"));
    let completions = completion.as_array().unwrap();
    assert!(completions.iter().any(|item| item["label"] == "plus" && item["documentation"]["value"].as_str().is_some_and(|value| value.contains("Changed buffer"))), "{completion}");
    assert!(!completions.iter().any(|item| item["label"] == "secret"));
    client.notify("textDocument/didClose", serde_json::json!({"textDocument": {"uri": imported_uri}}));
    let closed = client.request("textDocument/hover", position("plus(2)"));
    assert!(closed["contents"]["value"].as_str().unwrap().contains("Integer amount"), "{closed}");
    client.request("shutdown", serde_json::Value::Null);
    client.notify("exit", serde_json::Value::Null);
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn man_broken_links_are_lint_warnings_with_the_original_location() {
    let file = TempFile::new("doc-warning.ok", b"module example;\n\n// See [Missing].\n\nobject Public { Public() {} }\n");
    let output = run(&["lint", file.path()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stdout(&output).contains(":3:8: warning[unresolved-doc-link]: unresolved documentation link [Missing]"), "{}", stdout(&output));
    assert!(!stdout(&output).contains("error:"));
}

/// #1337: `okkama lint` reports what `okkama check` reports at every stage, at the same place: the generic
/// specialization limit, which only lowering finds (examples/bible/17-grow-rejected, documented so that nothing
/// else is reported), is an error that fails the run, and a literal Regex pattern outside Dialect 1 (#1221) is the
/// same warning on the same scalar. Before, lint printed neither and the first program passed it.
#[test]
fn lint_reports_what_check_reports_after_the_analysis() {
    let grow = "module grow;\n\n// A value in a box.\nobject Box<T> {\n    has value is T;\n\n    // Boxes value.\n    Box(:value);\n}\n\n// Grows its value box by box.\nobject Grow<T> {\n    has value is T;\n\n    // Starts from value.\n    Grow(:value);\n\n    // Depth of the boxes made.\n    deeper(depth is int) is int {\n        if depth == 0 { return 0; }\n        Grow(value: Box(value: value)).deeper(depth - 1) + 1;\n    }\n}\n\nmain() is int {\n    Grow(value: 1).deeper(3);\n}\n";
    let regex = "module app v1.0.0;\n\nimport \"regex\" take Regex;\n\nmain() is int {\n    Regex(\"\\\\p{Foo}+\").found(\"a\");\n    Regex(\"\\\\d+\").found(\"1\");\n    0;\n}\n";
    for (name, text, check_code, place) in [
        ("grow.ok", grow, 1, ":19:5: error: The program requests a chain of more than 256 generic specializations"),
        ("regex.ok", regex, 0, ":6:16: warning: Regex throws RegexError.pattern at offset 3: unknown Unicode property"),
    ] {
        let file = TempFile::new(name, text.as_bytes());
        let checked = run(&["check", file.path()]);
        assert_eq!(checked.status.code(), Some(check_code), "{name}: {}", stderr(&checked));
        let reported = stderr(&checked);
        // check's `file:line:column: kind: message` with lint's `severity: message`.
        let expected: String = reported.lines().map(|line| {
            line.replacen(": semantic error: ", ": error: ", 1) + "\n"
        }).collect();
        assert!(!expected.is_empty(), "{name}: check reports something");
        let output = run(&["lint", file.path()]);
        assert_eq!(output.status.code(), Some(1), "{name}: {}", stdout(&output));
        assert_eq!(stdout(&output), expected, "{name}");
        assert!(stdout(&output).starts_with(&format!("{}{place}", file.path())), "{name}: {}", stdout(&output));
    }
}

/// #1336: an import of a standard declaration a builtin form needs is used, though the file never names it:
/// `ordering` compares through `Comparing`, the scalars' `order` gives an `Order`, an array's `cursor` a `Cursor`.
/// Without the import each program is refused, so the import is not unused; with nothing that needs it, or with the
/// module loaded anyway (another name of the import is used, another import reaches it), the import is reported.
#[test]
fn lint_counts_an_import_a_builtin_needs_as_used() {
    for (name, import, body) in [
        ("ordering.ok", "import \"compare\" take Comparing;", "[3, 1, 2].ordering().size();"),
        ("order.ok", "import \"compare\" take Order;", "let order = 1.order(2);\n    [order].size();"),
        ("cursor.ok", "import \"collections/iteration\" take Cursor;", "let cursor = [1, 2].cursor();\n    cursor.item();"),
    ] {
        let source = format!("module app;\n\n{import}\n\nmain() is int {{\n    {body}\n}}\n");
        let file = TempFile::new(name, source.as_bytes());
        let output = run(&["lint", file.path()]);
        assert_eq!((output.status.code(), stdout(&output)), (Some(0), String::new()), "{name}: {}", stderr(&output));
        let without = TempFile::new(&format!("without-{name}"), source.replace(import, "").as_bytes());
        assert_eq!(run(&["check", without.path()]).status.code(), Some(1), "{name} needs its import");
    }
    let unused = TempFile::new("unused-role.ok", b"module app;\n\nimport \"compare\" take Comparing;\n\nmain() is int {\n    [3, 1, 2].size();\n}\n");
    let output = run(&["lint", unused.path()]);
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert_eq!(
        stdout(&output),
        format!("{}:3:23: warning[unused-import]: `Comparing` is imported but never used\n", unused.path())
    );
    // Needed only where the import loads the module: not when the same import's `Order` is used, nor when
    // another import reaches `compare` (collections/heap imports it).
    for (name, imports, body, place) in [
        ("same-import.ok", "import \"compare\" take Comparing, Order;", "let order is Order = 1.order(2);\n    [order].size() + [3, 1, 2].ordering().size();", "3:23"),
        ("other-import.ok", "import \"collections/heap\" take Heap;\nimport \"compare\" take Comparing;", "let heaps is @Heap<int> = [];\n    heaps.size() + [3, 1, 2].ordering().size();", "4:23"),
    ] {
        let source = format!("module app;\n\n{imports}\n\nmain() is int {{\n    {body}\n}}\n");
        let file = TempFile::new(name, source.as_bytes());
        let output = run(&["lint", file.path()]);
        assert_eq!(
            (output.status.code(), stdout(&output)),
            (Some(1), format!("{}:{place}: warning[unused-import]: `Comparing` is imported but never used\n", file.path())),
            "{name}: {}", stderr(&output)
        );
        let without = source.replace("Comparing, ", "").replace("\nimport \"compare\" take Comparing;", "");
        let without = TempFile::new(&format!("without-{name}"), without.as_bytes());
        assert_eq!(run(&["check", without.path()]).status.code(), Some(0), "{name} compiles without `Comparing`");
    }
}

/// #1634: a keyed action is named as its declaration spells it, `get(=> "email")`, never the internal
/// `get$key$0`, at its name. An accessor alone leaves lint's status 0; an unused hidden keyed action is a warning
/// that names its key too, and makes it 1.
#[test]
fn lint_names_a_keyed_action_as_declared() {
    let source = "module users;\n\n// A user.\nobject User {\n    has email is string;\n\n    // A user with an address.\n    User(:email);\n\n    // The address.\n    get(=> \"email\") is string {\n        email;\n    }\n}\n";
    let file = TempFile::new("keyed-accessor.ok", source.as_bytes());
    let output = run(&["lint", file.path()]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        format!(
            "{}:11:5: note[accessor]: action `get(=> \"email\")` of `User` returns its stored field `email`. Does the \
             caller need the promised value, or is it making a decision that belongs to `User`? A semantic query can \
             legitimately return a stored value (style guide 1.2)\n    = idiom OI-002 \
             (Behavioral Autonomy): https://github.com/Okkama-lang/okkama-idioms/blob/main/idioms/OI-002.md\n",
            file.path()
        )
    );
    let hidden = source.replace("\n}\n", "\n\n    // Never asked.\n    hidden probe(=> \"email\") is int {\n        1;\n    }\n}\n");
    let file = TempFile::new("keyed-hidden.ok", hidden.as_bytes());
    let output = run(&["lint", file.path()]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(
        text.contains(&format!("{}:16:12: warning[unused-hidden]: hidden action `probe(=> \"email\")` of `User` is never called", file.path())),
        "{text}"
    );
    assert!(text.contains("note[accessor]: action `get(=> \"email\")`") && !text.contains("$key$"), "{text}");
}

/// #1635: `keyed-forwarding` is a note with its idiom's page (OI-060): lint prints it and its status stays 0.
#[test]
fn lint_notes_a_forwarding_keyed_family() {
    let source = "module app;\n\n// Removes users.\nobject Users {\n    // Users.\n    Users();\n\n    // Removes one.\n    delete(id is int) is int {\n        id;\n    }\n}\n\n// Refunds.\nobject Payments {\n    // Payments.\n    Payments();\n\n    // Refunds one.\n    refund(id is int) is int {\n        id + 1;\n    }\n}\n\n// Reports.\nobject Reports {\n    // Reports.\n    Reports();\n\n    // This month's.\n    monthly() is int {\n        3;\n    }\n}\n\n// Runs commands by name.\nobject Application {\n    // An application.\n    Application();\n\n    // Removes a user.\n    execute(=> \"users/delete\", id is int) is int {\n        Users().delete(:id);\n    }\n\n    // Refunds a payment.\n    execute(=> \"payments/refund\", id is int) is int {\n        Payments().refund(:id);\n    }\n\n    // Reports the month.\n    execute(=> \"reports/monthly\") is int {\n        Reports().monthly();\n    }\n}\n\nmain() is int {\n    let app = Application();\n    app.execute(=> \"users/delete\", 1) + app.execute(=> \"payments/refund\", 2) + app.execute(=> \"reports/monthly\");\n}\n";
    let file = TempFile::new("keyed-forwarding.ok", source.as_bytes());
    let output = run(&["lint", file.path()]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        format!(
            "{}:42:5: note[keyed-forwarding]: every one of the 3 keyed variants of `Application.execute` only forwards \
             its parameters to another object's action (`Users.delete`, `Payments.refund`, `Reports.monthly`); do \
             these keys name one behavior, or should callers ask those objects directly?\n    = idiom OI-060 (No \
             Redundant Intermediaries): https://github.com/Okkama-lang/okkama-idioms/blob/main/idioms/OI-060.md\n",
            file.path()
        )
    );
}

/// #1643: a keyed action is named as declared, never by its internal symbol, wherever a name reaches the user: the
/// infinite-recursion and endless-specialization diagnostics, the trap of an action called before its object is
/// built, and every stack trace (`okkama run`, `okkama exec` with and without the map, `OKKAMA_TRACE=vm`). The key
/// reads as written, whatever its characters.
#[test]
fn keyed_actions_are_named_as_declared_in_diagnostics_and_traces() {
    // Whatever trace mode the caller's environment asks for: source frames unless `vm` is asked here.
    let run = |args: &[&str]| okkama().env_remove("OKKAMA_TRACE").args(args).output().unwrap();
    let check = |name: &str, source: &str| {
        let file = TempFile::new(name, source.as_bytes());
        let output = run(&["check", file.path()]);
        assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
        stderr(&output)
    };
    let text = check("keyed-recursion.ok", "module app;\nobject L { L(); spin(=> 1) is int { self.spin(=> 1); } }\nmain() is int { 0; }\n");
    assert!(text.contains("Infinite recursion: \"L.spin(=> 1)\" cannot complete without calling itself"), "{text}");
    let text = check(
        "keyed-specialization.ok",
        "module app;\nobject Box<T> { has value is T; Box(value is T) { self.value = value; } }\nobject Grow<T> {\n    has value is T;\n    Grow(value is T) { self.value = value; }\n    deep(=> \"a.b\", n is int) is int { if n == 0 { 0; } else { Grow(value: Box(value: value)).deep(=> \"a.b\", n - 1) + 1; } }\n}\nmain() is int { Grow(value: 1).deep(=> \"a.b\", 3); }\n",
    );
    assert!(text.contains("generic specializations") && text.contains(".deep(=> \"a.b\")") && !text.contains("$key$"), "{text}");
    let node = TempFile::new(
        "keyed-pending.ok",
        b"module app;\nobject Node { has child is Child; Node() { child = Child(self); } read(=> - /* a note */ 1) is int { 1; } }\nobject Child { Child(n is Node) { n.read(=> -1); } }\nmain() is int { Node(); 0; }\n",
    );
    let output = run(&["run", node.path()]);
    // The key as written, without the comment inside it.
    assert!(stderr(&output).contains("Action \"read(=> -1)\" on object \"Node\" was called before its construction completed"), "{}", stderr(&output));
    let source = "module app;\nconst K = \"a.b\";\nobject Box { Box(); at(=> K, i is int) is int { [1, 2][i]; } at(=> \"x y\", i is int) is int { i; } }\nmain() is int { Box().at(=> \"a.b\", 5) + Box().at(=> \"x y\", 1); }\n";
    let file = TempFile::new("keyed-trace.ok", source.as_bytes());
    let output = run(&["run", file.path()]);
    assert!(stderr(&output).contains("  at Box.at(=> K) ("), "{}", stderr(&output));
    let dir = std::env::temp_dir().join(format!("okkama-keyed-trace-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let spb = dir.join("trace.spb");
    let output = run(&["build", "-o", spb.to_str().unwrap(), file.path()]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let exec = |vm: bool| {
        let mut command = okkama();
        command.env_remove("OKKAMA_TRACE");
        if vm {
            command.env("OKKAMA_TRACE", "vm");
        }
        stderr(&command.args(["exec", spb.to_str().unwrap()]).output().unwrap())
    };
    assert!(exec(false).contains("  at Box.at(=> K) ("), "{}", exec(false));
    assert!(exec(true).contains("  at Box.at(=> K) [f"), "{}", exec(true));
    std::fs::remove_file(dir.join("trace.spb.map")).unwrap();
    let text = exec(false);
    assert!(text.contains("  at Box.at(=> K)\n") && !text.contains("$key$"), "{text}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1195: an action that only returns a field is an `accessor` note on its name. A note alone leaves lint's status
/// 0 (owner's ruling on M1); a warning or an error next to it still makes it 1. The same object with the action its
/// callers need instead is lint-clean.
#[test]
fn lint_reports_an_accessor_on_its_name() {
    let source = "module wallet;\n\n// A sum of money.\nobject Wallet {\n    has cents is int;\n\n    // A wallet of cents.\n    Wallet(:cents);\n\n    // The cents.\n    cents() is int {\n        self.cents;\n    }\n}\n";
    let file = TempFile::new("accessor.ok", source.as_bytes());
    let output = run(&["lint", file.path()]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        format!(
            "{}:11:5: note[accessor]: action `cents` of `Wallet` returns its stored field `cents`. Does the \
             caller need the promised value, or is it making a decision that belongs to `Wallet`? A semantic query can \
             legitimately return a stored value (style guide 1.2)\n    = idiom OI-002 (Behavioral \
             Autonomy): https://github.com/Okkama-lang/okkama-idioms/blob/main/idioms/OI-002.md\n",
            file.path()
        )
    );
    for (name, broken, line) in [
        ("accessor-warning.ok", source.replace("        self.cents;", "        let spare = 1;\n        self.cents;"), "12:13: warning[unused-let]"),
        ("accessor-error.ok", source.replace("        self.cents;", "        self.cents + \"x\";"), "12:9: error"),
    ] {
        let file = TempFile::new(name, broken.as_bytes());
        let output = run(&["lint", file.path()]);
        assert_eq!(output.status.code(), Some(1), "{name}: {}", stdout(&output));
        assert!(stdout(&output).contains(&format!("{}:{line}", file.path())), "{name}: {}", stdout(&output));
    }
    let told = source.replace("// The cents.\n    cents() is int {\n        self.cents;", "// Whether the wallet covers a price.\n    covers(price is int) is bool {\n        cents >= price;");
    let file = TempFile::new("told.ok", told.as_bytes());
    let output = run(&["lint", file.path()]);
    assert_eq!((output.status.code(), stdout(&output)), (Some(0), String::new()), "{}", stderr(&output));
}

/// #1736: lint's exit status by what it found: nothing, notes alone, warnings alone, both, an error. `check` of the
/// same files is 0 unless there is an error. The help says the same.
#[test]
fn lint_exits_1_for_errors_and_warnings_and_0_for_notes() {
    let note = "module invoice;\n\n// An invoice.\nobject Invoice {\n    has n is int;\n\n    // Invoice number n.\n    Invoice(:n);\n\n    // Its number.\n    id() is int {\n        n;\n    }\n}\n";
    let clean = note.replace("    // Its number.\n    id() is int {\n        n;", "    // Whether it comes after another number.\n    after(other is int) is bool {\n        n > other;");
    let undocumented = |text: &str| text.replace("// An invoice.\n", "").replace("    // Invoice number n.\n", "");
    for (name, text, severities, lint, check) in [
        ("clean", clean.clone(), &[][..], 0, 0),
        ("notes", note.to_string(), &["note[accessor]"], 0, 0),
        ("warnings", undocumented(&clean), &["warning[missing-docs]"], 1, 0),
        ("mixed", undocumented(note), &["note[accessor]", "warning[missing-docs]"], 1, 0),
        ("error", note.replace("        n;", "        n + \"x\";"), &["error"], 1, 1),
    ] {
        let file = TempFile::new(&format!("exit-{name}.ok"), text.as_bytes());
        let output = run(&["lint", file.path()]);
        let found: std::collections::BTreeSet<String> = stdout(&output)
            .lines()
            .filter_map(|line| line.strip_prefix(file.path()))
            .map(|line| line.split(": ").nth(1).unwrap().to_string())
            .collect();
        assert_eq!(found, severities.iter().map(|severity| severity.to_string()).collect(), "{name}: {}", stdout(&output));
        assert_eq!(output.status.code(), Some(lint), "{name}: {}", stdout(&output));
        assert_eq!(run(&["check", file.path()]).status.code(), Some(check), "{name}");
    }
    let flat = |args: &[&str]| stdout(&run(args)).split_whitespace().collect::<Vec<_>>().join(" ");
    let help = flat(&["--help"]);
    assert!(help.contains("with lint, an error or a warning was reported (notes alone exit 0)"), "{help}");
    assert!(help.contains("with fmt --check, a file would change"), "{help}");
    assert!(flat(&["lint", "--help"]).contains("Exit status 1 if an error or a warning was reported, 0 if there are only notes or nothing"));
}

fn man(args: &[&str]) -> Output {
    okkama()
        .arg("man")
        .args(args)
        .env_remove("OKKAMA_IMPORT_DIRS")
        .env_remove("PAGER")
        .output()
        .expect("run okkama man")
}

#[test]
fn man_shows_a_std_module_with_or_without_the_std_prefix() {
    let output = man(&["io/stdout"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let page = stdout(&output);
    assert!(page.starts_with("NAME\n    io/stdout"), "{page}");
    assert!(page.contains("\nVERSION\n    v1.0.0\n"), "{page}");
    assert!(page.contains("\nPUBLIC API\n"), "{page}");
    assert!(page.contains("    object Stdout does Writing, WritingText\n"), "{page}");
    // Through a pipe: no escapes, at most 80 columns of prose.
    assert!(!page.contains('\u{1b}'));
    assert_eq!(stdout(&man(&["std/io/stdout"])), page);
}

#[test]
fn man_shows_a_declaration_and_an_action() {
    let output = man(&["io/stdout", "Stdout"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let page = stdout(&output);
    assert!(page.starts_with("NAME\n    io/stdout Stdout"), "{page}");
    assert!(page.contains("\nDECLARATION\n    object Stdout"), "{page}");
    let output = man(&["io/stdout", "Stdout.writeln"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let page = stdout(&output);
    assert!(page.starts_with("NAME\n    io/stdout Stdout.writeln"), "{page}");
    assert!(page.contains("writeln(values is ...string) is void"), "{page}");
    assert!(!page.contains("flush() is void"), "{page}");
}

/// #1197: a group of std modules (`async` for `async/…`) lists its modules with their summaries, with or without
/// the std prefix; a name that is neither a module nor a group is still refused.
#[test]
fn man_lists_the_modules_of_a_std_group() {
    let output = man(&["async"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let page = stdout(&output);
    assert!(page.contains("    async/channel  "), "{page}");
    assert!(page.contains("    async/timeout  "), "{page}");
    assert!(!page.contains("io/stdout"), "only the group: {page}");
    assert_eq!(stdout(&man(&["std/async"])), page);
    let output = man(&["nosuchgroup"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("no module nosuchgroup"), "{}", stderr(&output));
}

/// #1196: a builtin type lists its builtin actions, from the table `okkama check` reads, and the forms with a block.
#[test]
fn man_lists_the_actions_of_a_builtin_type() {
    let output = man(&["string"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let page = stdout(&output);
    assert!(page.starts_with("string — a builtin type\n"), "{page}");
    assert!(page.contains("    length() is int "), "{page}");
    assert!(page.contains("    split(separator is string) is @string\n"), "{page}");
    assert!(page.contains("order(other is string) is Order") && page.contains("import \"compare\" take Order;"), "{page}");
    let page = stdout(&man(&["@T"]));
    assert!(page.contains("    item(index is int) is T\n") && page.contains("needs an array of string"), "{page}");
    assert!(page.contains("With a block:\n") && page.contains("    find() -> item { … }"), "{page}");
    assert_eq!(stdout(&man(&["@Reading"])), page);
    assert_eq!(stdout(&man(&["map"])), stdout(&man(&["%K:V"])));
    assert!(stdout(&man(&["Future"])).contains("    cancel() is void"));
    let one = stdout(&man(&["string", "slice"]));
    assert!(one.contains("slice(from is int, to is int) is string") && !one.contains("length()"), "{one}");
    let output = man(&["string", "size"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("builtin type string has no action `size`; it has characters, "), "{}", stderr(&output));
    let json: serde_json::Value = serde_json::from_str(&stdout(&man(&["--format", "json", "char"]))).expect("json");
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["builtin"], "char");
    assert_eq!(json["actions"][0]["name"], "code");
    assert_eq!(json["actions"][1]["import"]["module"], "compare");
    let markdown = stdout(&man(&["--format", "markdown", "bool"]));
    assert!(markdown.starts_with("# bool\n") && markdown.contains("string() is string"), "{markdown}");
    let output = man(&["--format", "man", "char"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("the page of builtin type char is text, markdown or json"), "{}", stderr(&output));
    // A module of that name: the type's page names it.
    let dir = std::env::temp_dir().join(format!("okkama-cli-man-builtin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("char.ok"), "module char v1.0.0;\n").unwrap();
    let output = okkama().current_dir(&dir).args(["man", "--no-pager", "char"]).env_remove("OKKAMA_IMPORT_DIRS").output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let page = stdout(&output);
    assert!(page.contains("a builtin type") && page.contains("A module of this name is here too: okkama man "), "{page}{}", stderr(&output));
}

/// #1196: with compare loaded, `order` is one of char's actions in the message too.
#[test]
fn check_names_the_builtin_actions_of_a_type() {
    let program = "module app;\nimport \"compare\" take Order;\nmain() is int { let n = 'a'.letter(); 0; }\n";
    let output = run_stdin(&["check", "-"], program.as_bytes());
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("Type \"char\" has no builtin action \"letter\"; its builtin actions: code, order, string"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn man_refuses_unknown_modules_and_names_clearly() {
    let output = man(&["no/such/module"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("no module no/such/module"), "{}", stderr(&output));
    let output = man(&["io/stdout", "Nope"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("has no public declaration `Nope`; it has Stdout"), "{}", stderr(&output));
    let output = man(&["io/stdout", "Stdout.nope"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("has no public member `nope`"), "{}", stderr(&output));
    // #1017: each member name once, though overloads of `write` are apart.
    let listed = stderr(&output).split("; it has ").nth(1).unwrap_or_default().trim_end().to_owned();
    let names: Vec<&str> = listed.split(", ").collect();
    assert!(names.contains(&"write") && names.iter().filter(|name| **name == "write").count() == 1, "{listed}");
    let output = man(&["../etc/passwd"]);
    assert_eq!(output.status.code(), Some(1));
    let output = man(&["io/../../etc"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("is not a module path"), "{}", stderr(&output));
    let output = man(&["--format", "pdf", "io/stdout"]);
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn man_reads_a_file_of_ones_own_and_refuses_an_ambiguous_path() {
    let dir = std::env::temp_dir().join(format!("okkama-cli-man-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("json.ok"),
        "module json;\n\n// A json of my own.\n\n// Says hello.\nobject Hello {\n    Hello() {}\n}\n",
    )
    .unwrap();
    let local = okkama()
        .args(["man", "./json.ok"])
        .current_dir(&dir)
        .env_remove("PAGER")
        .output()
        .unwrap();
    assert!(local.status.success(), "{}", stderr(&local));
    let page = stdout(&local);
    assert!(page.starts_with("NAME\n    json - A json of my own.\n"), "{page}");
    assert!(!page.contains("VERSION"), "{page}");
    let ambiguous = okkama()
        .args(["man", "json"])
        .current_dir(&dir)
        .env_remove("PAGER")
        .output()
        .unwrap();
    assert_eq!(ambiguous.status.code(), Some(1));
    assert!(stderr(&ambiguous).contains("is both"), "{}", stderr(&ambiguous));
    let std_json = okkama()
        .args(["man", "std/json"])
        .current_dir(&dir)
        .env_remove("PAGER")
        .output()
        .unwrap();
    assert!(stdout(&std_json).starts_with("NAME\n    json - "), "{}", stdout(&std_json));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn man_writes_markdown_and_an_index() {
    let output = man(&["--format", "markdown", "io/stdout"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let page = stdout(&output);
    assert!(page.starts_with("# io/stdout\n"), "{page}");
    assert!(page.contains("### object Stdout\n\n```okkama\nobject Stdout does Writing, WritingText\n```"), "{page}");
    let output = man(&[]);
    assert!(output.status.success(), "{}", stderr(&output));
    let index = stdout(&output);
    assert!(index.starts_with("OKKAMA STANDARD LIBRARY\n"), "{index}");
    assert!(index.contains("\nio\n"), "{index}");
    assert!(index.contains("    io/stdout "), "{index}");
    assert!(index.contains("\ntop level\n"), "{index}");
}

#[test]
fn man_survives_a_reader_that_leaves_early() {
    let mut child = okkama()
        .args(["man", "json"])
        .env_remove("PAGER")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();
    assert!(output.status.code().is_some(), "killed by a signal");
    assert!(!stderr(&output).contains("panicked"), "{}", stderr(&output));
}

/// A role whose fake holds a `Cell` in a field: rule #152 rejects it.
const CELL_FAKE: &str = "module app v1.0.0;
import \"cell\" take Cell;
role Shelf {
    put(id is int, title is string) is void;
    fake {
        has shelf is Cell<%int:string> = Cell([:]);
        put(id is int, title is string) is void { shelf.replace(shelf.value() + [id: title]); }
    }
}
main() is int { 0; }
";

#[test]
fn check_reports_errors_in_test_blocks() {
    // #649: code that exists only in test mode is checked too.
    let source = "module app v1.0.0;\ntest \"t\" {\n    let x is int = \"no\";\n}\nmain() is int { 0; }\n";
    let output = run_stdin(&["check", "-"], source.as_bytes());
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let text = stderr(&output);
    assert!(text.starts_with("<stdin>:3:"), "{text}");
    assert!(text.contains(": semantic error: "), "{text}");
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(stdout(&output).is_empty());
}

#[test]
fn check_reports_errors_in_fakes() {
    let output = run_stdin(&["check", "-"], CELL_FAKE.as_bytes());
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let text = stderr(&output);
    assert!(text.contains("semantic error: Field \"shelf\" cannot hold a Cell"), "{text}");
    assert_eq!(text.lines().count(), 1, "{text}");
}

#[test]
fn check_passes_valid_tests_quietly() {
    let source = "module app v1.0.0;
role Counter {
    count() is int;
    fake {
        has value is int = 3;
        count() is int { value; }
    }
}
object Twice { Twice(); of(n is int) is int { n * 2; } }
test \"twice\" {
    test.is(Twice().of(Counter.fake().count()), 6);
}
main() is int { Twice().of(0); }
";
    let output = run_stdin(&["check", "-"], source.as_bytes());
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stdout(&output).is_empty());
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    // `--tests` still checks the test profile alone.
    let output = run_stdin(&["check", "--tests", "-"], source.as_bytes());
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
}

#[test]
fn check_reports_shared_errors_once() {
    // Both profiles find the error in `main`; it is reported once, and the
    // error inside the test follows it.
    let source = "module app v1.0.0;
test \"t\" {
    let x is int = \"no\";
}
main() is int { let a = 1 + true; 0; }
";
    let output = run_stdin(&["check", "-"], source.as_bytes());
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let text = stderr(&output);
    let shared = "<stdin>:5:25: semantic error: Operator + cannot be applied to int and bool\n";
    assert_eq!(text.matches(shared).count(), 1, "{text}");
    assert!(text.starts_with(shared), "{text}");
    assert_eq!(text.lines().count(), 2, "{text}");
    assert!(text.lines().nth(1).unwrap().starts_with("<stdin>:3:"), "{text}");
    // A warning in shared code is printed once as well.
    let source = "module app v1.0.0;
test \"t\" { test.is(1, 1); }
main() is int { let n = 2; for 0..n -> index { index; } }
";
    let output = run_stdin(&["check", "-"], source.as_bytes());
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stderr(&output),
        "<stdin>:3:28: warning: For loop value is undefined when its source is empty: the body may not run\n"
    );
}

#[test]
fn check_accepts_fake_in_production_code_of_a_file_with_tests() {
    // #1494: `Role.fake()` works in every build, so production code may use it as tests do.
    let source = "module app v1.0.0;
role Counter {
    count() is int;
    fake {
        has value is int = 3;
        count() is int { value; }
    }
}
test \"fake\" {
    test.is(Counter.fake().count(), 3);
}
main() is int { Counter.fake().count(); }
";
    let output = run_stdin(&["check", "-"], source.as_bytes());
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    // `okkama lint` (and the language server, which shares its path) too.
    let file = TempFile::new("fake-in-main.ok", source.as_bytes());
    // (Its only findings are the missing-docs warnings of the undocumented role.)
    let output = run(&["lint", file.path()]);
    assert!(!stdout(&output).contains("error:") && !stdout(&output).contains("Counter.fake"), "{}", stdout(&output));
    // And it runs: the fake's default is 3.
    let output = run(&["run", file.path()]);
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
}

#[test]
fn lint_reports_errors_in_test_blocks_and_fakes() {
    let file = TempFile::new("cell-fake.ok", CELL_FAKE.as_bytes());
    let output = run(&["lint", file.path()]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("error: Field \"shelf\" cannot hold a Cell"), "{text}");
}

/// #912: `OKKAMA_DEV=runtime,lower` answers which site requests identities and how often, which site adds to
/// regions, and how many ownership operations each function has after the IR passes.
#[test]
fn devtrace_counts_ownership_by_site_and_function() {
    let source = b"module app v1.0.0;\nobject Res { has n is int; Res(:n); read() is int { n; } destroy { } }\n\
        object Maker { Maker(); make(i is int) is int { let r = Res(n: i); r.read(); } }\n\
        main() is int { Maker().make(1) + Maker().make(2) - 3; }\n";
    let out = std::env::temp_dir().join(format!("okkama-dev-{}", std::process::id()));
    let mut child = okkama()
        .args(["run", "-"])
        .env("OKKAMA_DEV", "runtime,lower")
        .env("OKKAMA_DEV_OUT", &out)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(source).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let summary = std::fs::read_to_string(out.join("summary.txt")).unwrap();
    let _ = std::fs::remove_dir_all(&out);
    let count = |name: &str| summary.lines().find(|line| line.trim_start().starts_with(name))
        .and_then(|line| line.split_whitespace().last()).and_then(|n| n.parse::<u64>().ok());
    assert_eq!(count("identity requested at Res.new#0:"), Some(2), "{summary}");
    assert!(count("ir after passes: ownership ops in Maker.make").is_some_and(|n| n > 0), "{summary}");
}

/// Runs `args` under `OKKAMA_DEV=runtime` and gives the summary's counters (#1271).
fn runtime_counters(args: &[&str], name: &str) -> String {
    runtime_counters_with(args, name, &[])
}

/// `runtime_counters` with more environment variables (#1309: collector stress).
fn runtime_counters_with(args: &[&str], name: &str, env: &[(&str, &str)]) -> String {
    let out = std::env::temp_dir().join(format!("okkama-dev-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let output = okkama().args(args).env("OKKAMA_DEV", "runtime").env("OKKAMA_DEV_OUT", &out)
        .envs(env.iter().copied()).output().unwrap();
    assert!(output.status.success(), "{}{}", stdout(&output), stderr(&output));
    let summary = std::fs::read_to_string(out.join("summary.txt")).unwrap();
    let _ = std::fs::remove_dir_all(&out);
    summary
}

/// #1271: a Future started in a group whose owner has closed outlives it and goes to the root, which keeps it until
/// the program ends, because its result has a destroy (#1939: one with nothing to close is let go); devtrace counts it
/// by function and the root's entries at shutdown.
#[test]
fn devtrace_counts_futures_left_to_the_root() {
    let source = TempFile::new(
        "root-detach.ok",
        b"module app v1.0.0;\nimport \"async/atomic\" take Atomic;\nimport \"async/scope\" take FutureGroup;\n\
        import \"time\" take Duration, Millisecond, SystemClock;\n\
        object Slow {\n    Slow();\n    async later() is Slow { await SystemClock().wait(Duration(Millisecond)); Slow(); }\n\
            destroy { }\n}\n\
        object Starter {\n    has groups is Atomic<@FutureGroup<Slow>>;\n\
            Starter() { let group is FutureGroup<Slow> = FutureGroup(); groups = Atomic([group]); }\n\
            group() is FutureGroup<Slow> { groups.value()[0]; }\n}\n\
        async main() is int { let starter = Starter(); let pending = Slow().later(); starter.group().start(pending); \
        await SystemClock().wait(Duration(20 * Millisecond)); 0; }\n",
    );
    let summary = runtime_counters(&["run", source.path()], "detach");
    let count = |name: &str| summary.lines().find(|line| line.trim_start().starts_with(name))
        .and_then(|line| line.split_whitespace().last()).and_then(|n| n.parse::<u64>().ok());
    assert_eq!(count("future detached to the root: Slow.later"), Some(1), "{summary}");
    assert_eq!(count("root entries at shutdown"), Some(1), "{summary}");
}

/// #1939: a spawned task that outlives the scope that started it is let go when it has ended, if its end has nothing to
/// close or report. The root kept each one until the program ended, so a server that starts a task per request grew
/// without a limit. `Lamp` has a destroy: a program without resources tracks no ownership. The task borrows one end of
/// the scope's channel; the scope closes first, because it takes the last item before the sender goes on.
#[test]
fn a_finished_task_that_outlived_its_scope_is_let_go() {
    let source = TempFile::new(
        "root-prune.ok",
        b"module app v1.0.0;\nimport \"async/channel\" take Channel, Sending;\n\
        object Lamp {\n    Lamp();\n    destroy { }\n}\n\
        object Filling {\n    Filling();\n\
            async run(output is Sending<int>) is int { for 1..=3 -> n { await output.send(n); } output.close(); 0; }\n}\n\
        object Round {\n    Round();\n    async one() is int {\n        let lamp = Lamp();\n\
                let channel is Channel<int> = Channel(capacity: 1);\n        let sending = channel.sending();\n\
                spawn Filling().run(sending);\n        let items = channel.receiving();\n\
                (await items.item()) + (await items.item()) + (await items.item()) - 6;\n    }\n}\n\
        async main() is int { for 1..=4000 -> n { await Round().one(); } 0; }\n",
    );
    let output = okkama().args(["run", source.path()]).env("SPARROW_CORE_STATS", "1").output().unwrap();
    assert!(output.status.success(), "{}{}", stdout(&output), stderr(&output));
    let stats = stderr(&output);
    let count = |name: &str| stats.lines().find(|line| line.trim_end().ends_with(name))
        .and_then(|line| line.split_whitespace().next()).and_then(|n| n.parse::<u64>().ok());
    assert!(count(" collections").is_some_and(|n| n > 0), "nothing was collected: {stats}");
    assert!(count("live after the last collection frame, count").is_some_and(|n| n < 100), "{stats}");
}

/// #1939: the root lets an ended Future go, it does not close it: one that something still holds gives its outcome,
/// whether or not the collector ran in between.
#[test]
fn a_finished_task_the_root_let_go_is_still_awaited() {
    let source = TempFile::new(
        "root-prune-held.ok",
        b"module app v1.0.0;\nimport \"async/atomic\" take Atomic;\nimport \"async/event\" take Event;\n\
        object Lamp {\n    Lamp();\n    destroy { }\n}\n\
        object Job {\n    Job();\n    async run(gate is Event, n is int) is string { await gate.wait(); \"job \" + n.string(); }\n}\n\
        object Desk {\n    has jobs is Atomic<@Future<string>>;\n\
            Desk() { let empty is @Future<string> = []; jobs = Atomic(empty); }\n\
            open(gate is Event, n is int) is void { let lamp = Lamp(); let job = spawn Job().run(gate, n); \
        jobs.replace(jobs.value() + [job]); }\n\
            async all() is string { let found = Atomic(\"\"); \
        for jobs.value() -> job { found.replace(found.value() + (await job) + \";\"); } found.value(); }\n}\n\
        async main() is int {\n    let desk = Desk();\n    let gate = Event();\n    desk.open(gate, 1);\n    desk.open(gate, 2);\n\
            gate.set();\n    let first = await desk.all();\n    let second = await desk.all();\n\
            confirm first == \"job 1;job 2;\" && second == first else panic first + second;\n    0;\n}\n",
    );
    for stress in [false, true] {
        let mut command = okkama();
        command.args(["run", source.path()]);
        if stress {
            command.env("SPARROW_CORE_GC_STRESS", "1");
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{stress}: {}{}", stdout(&output), stderr(&output));
    }
}

/// #1291: devtrace counts the members a DiscardingFutureGroup lets go and the values a closing scope hands it for a
/// running child (they stay until the group closes): here the box the child borrows from `start`.
#[test]
fn devtrace_counts_what_a_discarding_group_keeps_and_lets_go() {
    let source = TempFile::new(
        "discarding.ok",
        b"module app v1.0.0;\nimport \"async/internal/discarding\" take DiscardingFutureGroup;\nimport \"async/event\" take Event;\n\
        object Res {\n    Res();\n    destroy { }\n}\n\
        object Box {\n    has res is Res;\n    Box(:res);\n}\n\
        object Child {\n    Child();\n    async read(held is Box, gate is Event) is int { await gate.wait(); 1; }\n}\n\
        object Starter {\n    Starter();\n\
            start(group is DiscardingFutureGroup<int>, gate is Event) is void {\n\
                let held = Box(res: Res());\n        group.start(Child().read(held, gate));\n    }\n}\n\
        async main() is int {\n    let group is DiscardingFutureGroup<int> = DiscardingFutureGroup();\n\
            let gate = Event();\n    Starter().start(group, gate);\n    gate.set();\n    await group.wait();\n    0;\n}\n",
    );
    let summary = runtime_counters(&["run", source.path()], "discarding");
    let count = |name: &str| summary.lines().find(|line| line.trim_start().starts_with(name))
        .and_then(|line| line.split_whitespace().last()).and_then(|n| n.parse::<u64>().ok());
    assert!(count("discarding group: values kept until it closes").is_some_and(|kept| kept >= 1), "{summary}");
    assert!(!summary.contains("future detached to the root"), "{summary}");
}

/// #1271: an HTTP/1.1 exchange owns what it starts (the request's write, the response head's read): its tests leave
/// nothing to the root, which would keep each request's bytes until the program ends.
#[test]
fn an_http1_exchange_leaves_nothing_to_the_root() {
    let module = std_dir().join("http/internal/http1_conversation.ok");
    let summary = runtime_counters(&["run", "-t", module.to_str().unwrap()], "http1");
    assert!(!summary.contains("future detached to the root"), "{summary}");
}

/// #1291: what HTTP/2 does for a request ends with the connection's own tasks: no task of a client's or of a server's
/// connection goes to the root, whether its streams were read, left, reset or lost with the connection.
#[test]
fn an_http2_stream_that_ends_leaves_nothing_to_the_root() {
    for module in ["http2_conversation", "http2_server"] {
        let path = std_dir().join(format!("http/internal/{module}.ok"));
        let summary = runtime_counters(&["run", "-t", path.to_str().unwrap()], module);
        assert!(!summary.contains("future detached to the root"), "{summary}");
    }
}

/// #1291: a request whose response is left unread lets go of its body: of the twelve bodies of 60000 bytes the root keeps
/// none, and the task that sent each of them is let go.
#[test]
fn an_abandoned_http2_response_keeps_no_request_body() {
    let module = std_dir().join("http/internal/http2_conversation.ok");
    let summary = runtime_counters(
        &["run", "-t", "--filter", "keeps no request body", module.to_str().unwrap()],
        "http2-abandoned",
    );
    let count = |name: &str| summary.lines().find(|line| line.trim_start().starts_with(name))
        .and_then(|line| line.split_whitespace().last()).and_then(|n| n.parse::<u64>().ok());
    assert!(count("root reaches bytes at shutdown").unwrap_or(0) < 60000, "{summary}");
    assert_eq!(count("discarding group: member let go: Http2Conversation.uploaded"), Some(12), "{summary}");
}

/// #1309: an HTTP client's connections end with the client (Fable's ruling: a discarding group's member it cancelled
/// leaves the root when it ends). Against a local std server over HTTP/1.1 and h2c, clients speaking HTTP/1.1, HTTP/2
/// and both open, ask twice and close, or ask once and leave their scope without close (their destroy closes them
/// after the scope closed their group, so their tasks go to the root first): every transport's task is let go, the
/// root keeps nothing at shutdown, nothing is kept for the group, and no identity is left to a region that never
/// closes: the sum of `identity reclaimed while owned` and `identity left owned at shutdown` is 0, which does not depend
/// on the collector, checked also under collector stress. #1313: the opening of a connection is a task of its own, so
/// the transport's task never reaches the client's clock and resolver, and the server's peers are not kept for its
/// group either.
#[test]
fn http_clients_leave_nothing_to_the_root() {
    let summary = |count: usize, stress: &str| {
        let source = HTTP_CLIENTS.replace("COUNT", &count.to_string());
        let program = TempFile::new(&format!("clients-{count}-{stress}.ok"), source.as_bytes());
        runtime_counters_with(&["run", program.path()], &format!("clients-{count}-{stress}"),
            &[("SPARROW_CORE_GC_STRESS", stress)])
    };
    for (count, stress) in [(1, "0"), (3, "0"), (1, "1")] {
        let summary = summary(count, stress);
        let counter = |name: &str| summary.lines().find(|line| line.trim_start().starts_with(name))
            .and_then(|line| line.split_whitespace().last()).and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
        assert_eq!(counter("root entries at shutdown"), 0, "{summary}");
        // Six clients a round (three protocols, closed and dropped), one connection each. Under collector stress a step may
        // take longer than the server keeps an idle connection (5 s): the client then opens another and asks again (#1742).
        let connections = counter("discarding group: member let go after its close") as usize;
        assert!(connections == 6 * count || stress == "1" && connections > 6 * count, "{summary}");
        assert_eq!(counter("discarding group: member let go after its close: http.internal.client_pool::PoolTransport.run") as usize,
            connections, "{summary}");
        assert_eq!(counter("discarding group: values kept until it closes"), 0, "{summary}");
        // #1313: the server's peers belong to their work and end with their connections, HTTP/1.1 and h2c alike.
        assert!(counter("discarding group: member let go: http.server::HttpServerPeerWork.settled") > 0, "{summary}");
        let never_closed: u64 = summary.lines().map(str::trim_start)
            .filter(|line| line.starts_with("identity reclaimed while owned:")
                || line.starts_with("identity left owned at shutdown:"))
            .filter_map(|line| line.split_whitespace().last().and_then(|n| n.parse::<u64>().ok())).sum();
        assert_eq!(never_closed, 0, "{summary}");
    }
}

/// #1684: a connection closed in the very turn its input ends: the end belongs to the connection and is not a failure of
/// the program, whichever turn the closing takes.
#[test]
fn a_connection_closed_as_its_input_ends_leaves_no_failure() {
    let program = TempFile::new("frames-end.ok", FRAMES_END.as_bytes());
    let output = okkama().args(["run", program.path()]).output().unwrap();
    assert!(output.status.success(), "{}{}", stdout(&output), stderr(&output));
    assert_eq!(stdout(&output), "0: over\n1: over\n2: over\n3: over\n4: over\n5: over\nmain ends\n");
}

/// #1309: a client's own clock and resolver (here with a destroy) are destroyed with the client's scope, closed or
/// left: no connection's task keeps them to the end of the program.
#[test]
fn an_http_clients_clock_and_resolver_end_with_its_scope() {
    let program = TempFile::new("clients-marked.ok", HTTP_CLIENTS.replace("COUNT", "1").as_bytes());
    let output = okkama().args(["run", program.path()]).output().unwrap();
    assert!(output.status.success(), "{}{}", stdout(&output), stderr(&output));
    let printed = stdout(&output);
    let (before, after) = printed.split_once("main ends\n").expect("main ends");
    assert_eq!(before.matches("clock destroyed\n").count(), 6, "{printed}");
    assert_eq!(before.matches("resolver destroyed\n").count(), 6, "{printed}");
    assert_eq!(after, "", "{printed}");
}

/// #1313 (Fable's review of option A): a request that runs out of its connection timeout (a resolver that never
/// answers, so no socket is opened) leaves its connecting state with no group and nothing to the root: the client's
/// settle waits for the opening it borrows, on HTTP/1.1, HTTP/2 and the mixed client, closed right after the failure
/// or left in its scope. Every clock and resolver is destroyed before `main ends`, also under collector stress, and the
/// failed request's close cancels its opening: the resolver's minute never ends, so it never prints `resolver answered`.
/// That event, not the wall clock, is the oracle: a debug build under collector stress on a loaded runner may take well
/// over half a minute (run 47315196939 killed one at 40 s while it was still working); the wall limit is only a guard
/// against a hang and lies past the resolver's minute, so a missing cancellation shows as the printed line.
#[test]
fn an_http_clients_connection_timeout_leaves_nothing_behind() {
    for stress in ["0", "1"] {
        let program = TempFile::new(&format!("client-timeouts-{stress}.ok"), HTTP_CLIENT_TIMEOUTS.as_bytes());
        let out = std::env::temp_dir().join(format!("okkama-dev-{}-timeouts-{stress}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        // The devtrace summary on stderr may not fit a pipe the test does not read while it waits: to a file.
        let log = std::env::temp_dir().join(format!("okkama-timeouts-{}-{stress}.err", std::process::id()));
        let mut child = okkama().args(["run", program.path()]).env("OKKAMA_DEV", "runtime")
            .env("OKKAMA_DEV_OUT", &out).env("SPARROW_CORE_GC_STRESS", stress)
            .stdout(Stdio::piped()).stderr(std::fs::File::create(&log).unwrap()).spawn().unwrap();
        // A guard only: past the resolver's minute, so a missing cancellation is seen as `resolver answered` below.
        let started = std::time::Instant::now();
        let deadline = started + std::time::Duration::from_secs(150);
        while child.try_wait().unwrap().is_none() {
            if std::time::Instant::now() > deadline {
                child.kill().unwrap();
                let printed = stdout(&child.wait_with_output().unwrap());
                let cause = if printed.contains("resolver answered") {
                    "an opening outlived its failed request: the resolver answered"
                } else {
                    "it hung without the resolver answering"
                };
                panic!("the program did not end within 150 s (stress {stress}): {cause}\n{printed}");
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let output = child.wait_with_output().unwrap();
        let errors = std::fs::read_to_string(&log).unwrap_or_default();
        let _ = std::fs::remove_file(&log);
        assert!(output.status.success(), "{}{errors}", stdout(&output));
        let summary = std::fs::read_to_string(out.join("summary.txt")).unwrap();
        let _ = std::fs::remove_dir_all(&out);
        let counter = |name: &str| summary.lines().find(|line| line.trim_start().starts_with(name))
            .and_then(|line| line.split_whitespace().last()).and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
        assert_eq!(counter("root entries at shutdown"), 0, "{summary}");
        assert_eq!(counter("root reaches bytes at shutdown"), 0, "{summary}");
        assert_eq!(counter("discarding group: values kept until it closes"), 0, "{summary}");
        let never_closed: u64 = summary.lines().map(str::trim_start)
            .filter(|line| line.starts_with("identity reclaimed while owned:")
                || line.starts_with("identity left owned at shutdown:"))
            .filter_map(|line| line.split_whitespace().last().and_then(|n| n.parse::<u64>().ok())).sum();
        assert_eq!(never_closed, 0, "{summary}");
        let printed = stdout(&output);
        assert!(!printed.contains("resolver answered"),
            "an opening outlived its failed request ({:.1} s, stress {stress}): {printed}", started.elapsed().as_secs_f64());
        let (before, after) = printed.split_once("main ends\n").expect("main ends");
        assert_eq!(before.matches("timed out\n").count(), 12, "{printed}");
        assert_eq!(before.matches("clock destroyed\n").count(), 6, "{printed}");
        assert_eq!(before.matches("resolver destroyed\n").count(), 6, "{printed}");
        assert_eq!(after, "", "{printed}");
    }
}

/// The program of `an_http_clients_connection_timeout_leaves_nothing_behind` (#1313).
const HTTP_CLIENT_TIMEOUTS: &str = r#"module app v1.0.0;

import "http/client" take HttpClient;
import "http/client_policy" take ClientTimeouts, HttpProtocols;
import "http/endpoint" take LoopbackEndpoints;
import "collections/sequence" take Sequencing;
import "net/dns" take Resolving;
import "net/endpoint" take HostName, HostEndpoint, IpEndpoint;
import "net/ip" take IpAddress;
import "time" take Duration, Instant, Millisecond, Minute, MonotonicInstant, Second, SystemClock, Timing;
import "io/stdout" take Stdout;

// A clock of the program's own, with a destroy.
object MarkedClock does Timing {
    has inner is SystemClock;

    MarkedClock() {
        inner = SystemClock();
    }

    instant() is Instant {
        inner.instant();
    }

    monotonic_instant() is MonotonicInstant {
        inner.monotonic_instant();
    }

    async wait(duration is Duration) is void {
        await inner.wait(duration);
    }

    destroy {
        Stdout().writeln("clock destroyed");
    }
}

// A resolver that answers only after a minute: no socket is ever opened.
object SlowResolver does Resolving {
    has clock is SystemClock;

    SlowResolver() {
        clock = SystemClock();
    }

    async addresses(host is HostEndpoint) is @IpEndpoint {
        await clock.wait(Duration(Minute));
        // Reached only when no failed request's close cancelled the opening that asked.
        Stdout().writeln("resolver answered");
        Stdout().flush();
        [IpEndpoint(address: IpAddress("127.0.0.1"), port: host.port())];
    }

    async name(_address is IpAddress) is HostName {
        HostName("localhost");
    }

    destroy {
        Stdout().writeln("resolver destroyed");
    }
}

object Attempts {
    has protocols is HttpProtocols;

    Attempts(protocols is HttpProtocols) {
        self.protocols = protocols;
    }

    // One request that runs out of its connection timeout.
    async failed(client is HttpClient, path is string) is int {
        try {
            await client.get("http://localhost:9/" + path);
            0;
        }
        catch e is Error {
            Stdout().writeln("timed out");
            1;
        };
    }

    async closed() is int {
        let client = HttpClient(
            resolver: SlowResolver(),
            endpoints: LoopbackEndpoints(),
            protocols: protocols,
            timeouts: ClientTimeouts(
                connection: Duration(50 * Millisecond),
                headers: Duration(5 * Second),
                body_idle: Duration(5 * Second)
            ),
            clock: MarkedClock()
        );
        let count = (await self.failed(client, "a")) + (await self.failed(client, "b"));
        client.close();
        count;
    }

    async dropped() is int {
        let client = HttpClient(
            resolver: SlowResolver(),
            endpoints: LoopbackEndpoints(),
            protocols: protocols,
            timeouts: ClientTimeouts(
                connection: Duration(50 * Millisecond),
                headers: Duration(5 * Second),
                body_idle: Duration(5 * Second)
            ),
            clock: MarkedClock()
        );
        (await self.failed(client, "c")) + (await self.failed(client, "d"));
    }

    async both() is int {
        (await self.closed()) + (await self.dropped());
    }
}

async main() is int {
    let total = (await Attempts(HttpProtocols.http_1_1).both()) + (await Attempts(HttpProtocols.http_2).both())
        + (await Attempts(HttpProtocols.both).both());
    Stdout().writeln("main ends");
    total - 12;
}
"#;

/// #1316: two requests of a shared client (h2c, mixed; one connection) wait for one opening, and the first leaves
/// before the opening can end, by its connection timeout or cancelled. The first leaves by its own deadline, never by
/// the opening's end (it is gone while the second still waits, before the second's deadline; how long leaving takes on
/// a slow machine is not bounded: a debug JIT compiles that path on its first run), the second and a third get their
/// answers over the connection the first asked for, and the opening owns what it connects with:
/// nothing of the request that left is kept for the client's group (before: three values per case on h2c, two on
/// mixed, until the client closed). HTTP/1.1 is the control.
#[test]
fn a_shared_clients_opening_keeps_nothing_of_a_request_that_left() {
    let program = TempFile::new("shared-opening.ok", HTTP_SHARED_OPENING.as_bytes());
    let out = std::env::temp_dir().join(format!("okkama-dev-{}-shared-opening", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let output = okkama().args(["run", program.path()]).env("OKKAMA_DEV", "runtime").env("OKKAMA_DEV_OUT", &out)
        .output().unwrap();
    assert!(output.status.success(), "{}{}", stdout(&output), stderr(&output));
    let summary = std::fs::read_to_string(out.join("summary.txt")).unwrap();
    let _ = std::fs::remove_dir_all(&out);
    let expected: String = ["h2", "mixed", "h1"].iter().map(|name| format!(
        "resolver destroyed\n{name} timeout: a timed out in time, b hello, c hello\n\
         resolver destroyed\n{name} cancel: a cancelled in time, b hello, c hello\n")).collect();
    assert_eq!(stdout(&output), expected + "main ends\n");
    let counter = |name: &str| summary.lines().find(|line| line.trim_start().starts_with(name))
        .and_then(|line| line.split_whitespace().last()).and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
    assert_eq!(counter("discarding group: values kept until it closes"), 0, "{summary}");
    assert_eq!(counter("root entries at shutdown"), 0, "{summary}");
    let never_closed: u64 = summary.lines().map(str::trim_start)
        .filter(|line| line.starts_with("identity reclaimed while owned:")
            || line.starts_with("identity left owned at shutdown:"))
        .filter_map(|line| line.split_whitespace().last().and_then(|n| n.parse::<u64>().ok())).sum();
    assert_eq!(never_closed, 0, "{summary}");
}

/// The program of `a_shared_clients_opening_keeps_nothing_of_a_request_that_left` (#1316).
const HTTP_SHARED_OPENING: &str = r#"module app v1.0.0;

import "http/server" take HttpServer;
import "http/server_policy" take ServerPolicy;
import "http/client_policy" take HttpLimits, HttpProtocols, ClientTimeouts;
import "http/handler" take Handling;
import "http/request_context" take HttpRequestContext;
import "http" take Answering, Headers, HttpVersion, Request, Response, Status, TextBody;
import "http/client" take HttpClient;
import "http/exchange" take ClientError, ClientResponse;
import "http/endpoint" take LoopbackEndpoints;
import "collections/sequence" take Sequencing;
import "net/tcp" take TcpListening;
import "net/dns" take Resolving;
import "net/endpoint" take HostName, HostEndpoint, IpEndpoint;
import "net/ip" take IpAddress;
import "async/event" take Event;
import "time" take Duration, Millisecond, Second, SystemClock;
import "io/stdout" take Stdout;

object Hello does Handling {
    Hello();

    async handling(request is Request, context is HttpRequestContext) is Answering {
        Response(status: Status.ok, content: TextBody(text: "hello"));
    }
}

// Answers once its gate opens, so a connection's opening waits for the gate.
object GatedResolver does Resolving {
    has gate is Event;

    GatedResolver(gate is Event) {
        self.gate = gate;
    }

    async addresses(host is HostEndpoint) is @IpEndpoint {
        await gate.wait();
        [IpEndpoint(address: IpAddress("127.0.0.1"), port: host.port())];
    }

    async name(_address is IpAddress) is HostName {
        HostName("localhost");
    }

    destroy {
        Stdout().writeln("resolver destroyed");
    }
}

// How the first request ended.
object Left {
    has getting is Future<ClientResponse>;

    Left(getting is Future<ClientResponse>) {
        self.getting = getting;
    }

    async text() is string {
        try {
            await getting;
            "answered";
        }
        catch ClientError.timeout(_) {
            "timed out";
        }
        catch e is Cancelled {
            "cancelled";
        }
        catch e is Error {
            "failed";
        };
    }
}

// Two requests wait for one opening (one connection); the first leaves, by its
// connection timeout or cancelled, before the opening can end.
object Case {
    has base is string;
    has protocols is HttpProtocols;

    Case(base is string, protocols is HttpProtocols) {
        self.base = base;
        self.protocols = protocols;
    }

    async run(cancelled is bool) is string {
        let gate = Event();
        let limit = if cancelled {
            Duration(10 * Second);
        }
        else {
            Duration(4 * Second);
        };
        let client = HttpClient(
            resolver: GatedResolver(gate),
            endpoints: LoopbackEndpoints(),
            protocols: protocols,
            connections: 1,
            timeouts: ClientTimeouts(
                connection: limit,
                headers: Duration(10 * Second),
                body_idle: Duration(10 * Second)
            )
        );
        let clock = SystemClock();
        let get is async (string, Headers) is ClientResponse = client.get;
        let started = clock.monotonic_instant();
        let a = spawn get(base + "/a", Headers());
        if cancelled {
            await clock.wait(Duration(200 * Millisecond));
        }
        else {
            await clock.wait(Duration(3500 * Millisecond));
        }
        let b_started = clock.monotonic_instant();
        let b = spawn get(base + "/b", Headers());
        if cancelled {
            await clock.wait(Duration(200 * Millisecond));
            a.cancel();
        }
        let first = await Left(a).text();
        let left = clock.monotonic_instant();
        // By its own deadline, not before it on a timeout, and not by the
        // opening: the gate holds the opening until a has left, so a request
        // that waited for it could leave only once b gave up, at b's deadline,
        // with b done. No bound on the time a's leaving takes past its
        // deadline: a machine's speed is not the contract (a slow debug JIT
        // compiles the leaving path on its first run, #1316).
        let timely = !b.done()
            && left < b_started.plus(limit)
            && (cancelled || left >= started.plus(limit));
        gate.set();
        let second = await (await b).text();
        let third = await (await client.get(base + "/c")).text();
        client.close();
        "a " + first + (if timely {
            " in time";
        }
        else {
            " late";
        }) + ", b " + second + ", c " + third;
    }
}

object Served {
    has protocols is HttpProtocols;

    Served(protocols is HttpProtocols) {
        self.protocols = protocols;
    }

    async run(name is string) is void {
        let listener = await TcpListening(port: 0).listener();
        let base = "http://localhost:" + listener.port().string();
        let policy = ServerPolicy(protocols: protocols);
        let serving = HttpServer(listener: listener, handling: Hello(), policy: policy).started();
        Stdout().writeln(
            name + " timeout: " + (await Case(base: base, protocols: protocols).run(false))
        );
        Stdout().writeln(
            name + " cancel: " + (await Case(base: base, protocols: protocols).run(true))
        );
        await serving.drain(limit: Duration(2 * Second));
    }
}

async main() is int {
    await Served(HttpProtocols.http_2).run("h2");
    await Served(HttpProtocols.both).run("mixed");
    await Served(HttpProtocols.http_1_1).run("h1");
    Stdout().writeln("main ends");
    0;
}
"#;

/// #1313 (Fable's review of option A): a server peer belongs to its work, yet a panic in a handler still ends the
/// server as it did when the peer's own group was awaited: the next request is not served and `drain()` fails with
/// the panic, over HTTP/1.1 and over HTTP/2.
#[test]
fn a_handlers_panic_still_ends_the_server() {
    for protocol in ["http_1_1", "http_2"] {
        let source = HTTP_SERVER_PANIC.replace("PROTOCOL", protocol);
        let program = TempFile::new(&format!("server-panic-{protocol}.ok"), source.as_bytes());
        let output = okkama().args(["run", program.path()]).output().unwrap();
        let printed = stdout(&output);
        assert_eq!(output.status.code(), Some(1), "{protocol}: {printed}{}", stderr(&output));
        assert_eq!(printed, "boom: failed\nnext: failed\n", "{protocol}: {}", stderr(&output));
        assert!(stderr(&output).starts_with("Panic: boom"), "{protocol}: {}", stderr(&output));
    }
}

/// The program of `a_handlers_panic_still_ends_the_server` (#1313).
const HTTP_SERVER_PANIC: &str = r#"module app v1.0.0;

import "http/server" take HttpServer;
import "http/server_policy" take ServerPolicy;
import "http/client_policy" take HttpProtocols;
import "http/handler" take Handling;
import "http/request_context" take HttpRequestContext;
import "http" take Answering, HttpVersion, Request, Response, Status, TextBody;
import "http/client" take HttpClient;
import "http/endpoint" take LoopbackEndpoints;
import "net/tcp" take TcpListening;
import "time" take Duration, Second;
import "io/stdout" take Stdout;

// Panics on /boom, answers hello otherwise.
object Boom does Handling {
    Boom();

    async handling(request is Request, context is HttpRequestContext) is Answering {
        confirm request::Head::target.path() != "/boom" else panic "boom";
        Response(status: Status.ok, content: TextBody(text: "hello"));
    }
}

object Asking {
    has base is string;

    Asking(:base);

    async text(path is string) is string {
        let client = HttpClient(
            endpoints: LoopbackEndpoints(),
            protocols: HttpProtocols.PROTOCOL
        );
        try {
            await (await client.get(base + path)).text();
        }
        catch e is Error {
            "failed";
        };
    }
}

async main() is int {
    let listener = await TcpListening(port: 0).listener();
    let base = "http://localhost:" + listener.port().string();
    let serving = HttpServer(
        listener: listener,
        handling: Boom(),
        policy: ServerPolicy(protocols: HttpProtocols.PROTOCOL)
    ).started();
    Stdout().writeln("boom: " + (await Asking(base: base).text("/boom")));
    Stdout().writeln("next: " + (await Asking(base: base).text("/next")));
    await serving.drain(limit: Duration(2 * Second));
    Stdout().writeln("drained");
    0;
}
"#;

/// The program of `a_connection_closed_as_its_input_ends_leaves_no_failure` (#1684).
const FRAMES_END: &str = r#"module app v1.0.0;

import "async/event" take Event;
import "async/scope" take FutureGroup;
import "http" take Request;
import "http/internal/http2_conversation" take Http2Conversation;
import "io/stdout" take Stdout;
import "io/stream" take AsyncReading, AsyncWriting, ByteSource, Closing;

// A server that takes everything and leaves when its gate opens.
object Leaving does AsyncReading, AsyncWriting, Closing {
    has gate, stopped is Event;

    Leaving(gate is Event) {
        self.gate = gate;
        stopped = Event();
    }

    async bytes(limit is int) is @byte {
        await gate.wait();
        let empty is @byte = [];
        empty;
    }

    async write(source is ByteSource) is AsyncWriting {
        self;
    }

    async write(bytes is @byte) is AsyncWriting {
        self;
    }

    closed() is bool {
        stopped.ready();
    }

    close() is void {
        stopped.set();
    }
}

// Closes the connection some turns after the gate opens.
object Closer {
    has gate is Event;
    has conversation is Http2Conversation;

    Closer(:gate, :conversation);

    async run() is int {
        await gate.wait();
        conversation.close();
        0;
    }
}

// Opens the next gate one turn after its own.
object Relay {
    has gate is Event;
    has next_gate is Event;

    Relay(:gate, :next_gate);

    async run() is int {
        await gate.wait();
        next_gate.set();
        0;
    }
}

// A request that gets no answer.
object Asking {
    has conversation is Http2Conversation;

    Asking(:conversation);

    async run() is int {
        try {
            await conversation.exchange(Request(url: "http://a.test/"));
            1;
        }
        catch failure is Error {
            0;
        };
    }
}

object Round {
    has turns is int;

    Round(turns is int) {
        self.turns = turns;
    }

    async run() is string {
        let gate = Event();
        let server = Leaving(gate);
        let conversation = Http2Conversation(input: server, output: server, owner: server);
        let tasks is FutureGroup<int> = FutureGroup();
        let gates = [gate] + (0..turns).map() -> turn {
            Event();
        };
        for (0..turns) -> turn {
            tasks.start(Relay(gate: gates[turn], next_gate: gates[turn + 1]).run());
        }
        tasks.start(Closer(gate: gates[turns], conversation: conversation).run());
        tasks.start(Asking(conversation: conversation).run());
        gate.set();
        await tasks.wait();
        await conversation.settled();
        "over";
    }
}

async main() is int {
    for (0..6) -> turns {
        let outcome = await Round(turns).run();
        Stdout().writeln(turns.string() + ": " + outcome);
    }
    Stdout().writeln("main ends");
    0;
}
"#;

/// The program of `http_clients_leave_nothing_to_the_root` (#1309); `COUNT` is the number of rounds per protocol.
const HTTP_CLIENTS: &str = r#"module app v1.0.0;

import "http/server" take HttpServer;
import "http/server_policy" take ServerPolicy;
import "http/client_policy" take HttpLimits, HttpProtocols;
import "http/handler" take Handling;
import "http/request_context" take HttpRequestContext;
import "http" take Answering, HttpVersion, Request, Response, Status, TextBody;
import "http/client" take HttpClient;
import "http/endpoint" take LoopbackEndpoints;
import "collections/sequence" take Sequencing;
import "net/tcp" take TcpListening;
import "net/dns" take Resolving;
import "net/endpoint" take HostName, HostEndpoint, IpEndpoint;
import "net/ip" take IpAddress;
import "time" take Duration, Instant, Millisecond, Minute, MonotonicInstant, Second, SystemClock, Timing;
import "io/stdout" take Stdout;

object Hello does Handling {
    Hello();

    async handling(request is Request, context is HttpRequestContext) is Answering {
        Response(status: Status.ok, content: TextBody(text: "hello"));
    }
}

// A clock of the program's own, with a destroy.
object MarkedClock does Timing {
    has inner is SystemClock;

    MarkedClock() {
        inner = SystemClock();
    }

    instant() is Instant {
        inner.instant();
    }

    monotonic_instant() is MonotonicInstant {
        inner.monotonic_instant();
    }

    async wait(duration is Duration) is void {
        await inner.wait(duration);
    }

    destroy {
        Stdout().writeln("clock destroyed");
    }
}

// A resolver of the program's own, with a destroy: localhost is 127.0.0.1.
object MarkedResolver does Resolving {
    MarkedResolver();

    async addresses(host is HostEndpoint) is @IpEndpoint {
        [IpEndpoint(address: IpAddress("127.0.0.1"), port: host.port())];
    }

    async name(_address is IpAddress) is HostName {
        HostName("localhost");
    }

    destroy {
        Stdout().writeln("resolver destroyed");
    }
}

object Clients {
    has base is string;
    has protocols is HttpProtocols;

    Clients(base is string, protocols is HttpProtocols) {
        self.base = base;
        self.protocols = protocols;
    }

    async closed() is int {
        let client = HttpClient(
            resolver: MarkedResolver(),
            endpoints: LoopbackEndpoints(),
            protocols: protocols,
            clock: MarkedClock()
        );
        let first = (await (await client.get(base + "/a")).text()).length();
        let length = first + (await (await client.get(base + "/b")).text()).length();
        client.close();
        length;
    }

    async dropped() is int {
        let client = HttpClient(
            resolver: MarkedResolver(),
            endpoints: LoopbackEndpoints(),
            protocols: protocols,
            clock: MarkedClock()
        );
        (await (await client.get(base + "/c")).text()).length();
    }

    async rounds(count is int) is int {
        if count == 0 {
            return 0;
        }
        (await self.closed()) + (await self.dropped()) + (await self.rounds(count - 1));
    }
}

object Served {
    has server, client is HttpProtocols;

    Served(server is HttpProtocols, client is HttpProtocols) {
        self.server = server;
        self.client = client;
    }

    async total(count is int) is int {
        let listener = await TcpListening(port: 0).listener();
        let base = "http://localhost:" + listener.port().string();
        let policy = ServerPolicy(protocols: server);
        let serving = HttpServer(listener: listener, handling: Hello(), policy: policy).started();
        let total = await Clients(base: base, protocols: client).rounds(count);
        await serving.drain(limit: Duration(2 * Second));
        total;
    }
}

async main() is int {
    let h1 = HttpProtocols.http_1_1;
    let h2 = HttpProtocols.http_2;
    let count = COUNT;
    let total = (await Served(server: h1, client: HttpProtocols.http_1_1).total(count))
        + (await Served(server: h2, client: HttpProtocols.http_2).total(count))
        + (await Served(server: h1, client: HttpProtocols.both).total(count));
    Stdout().writeln("main ends");
    if total == 45 * count { 0; } else { 1; }
}
"#;

/// #552: an async body with many awaits keeps its registers in its frame (no copy per await). Ints, strings (heap
/// values), floats (bit-cast in the frame), a loop and a failure caught across an await keep their values, also
/// when the collector runs at every chance.
#[test]
fn a_big_async_body_keeps_its_values_in_its_frame() {
    let mut body = String::new();
    for i in 0..150 {
        body += &format!("        let v{i} = await self.leaf({i});\n");
    }
    for i in 0..20 {
        body += &format!("        let s{i} = await self.text({i});\n");
    }
    for i in 0..10 {
        body += &format!("        let x{i} is float = {i}.5;\n");
    }
    // Groups of 50 stay under the expression nesting limit.
    let ints: Vec<String> = (0..3)
        .map(|g| format!("({})", (g * 50..g * 50 + 50).map(|i| format!("v{i}")).collect::<Vec<_>>().join(" + ")))
        .collect();
    let floats: Vec<String> = (0..10).map(|i| format!("x{i}")).collect();
    let source = format!(
        "module app v1.0.0;\nimport \"io/stdout\" take Stdout;\nenum Stop is Error = (now(code is int));\n\
         object Wide {{\n    Wide();\n    async leaf(i is int) is int {{ i; }}\n\
             async text(i is int) is string {{ \"t\" + i.string(); }}\n\
             async fails(i is int) is int {{ confirm i < 0 else throw Stop.now(i); i; }}\n\
             async run() is int {{\n{body}\
                 let caught = try {{ await self.fails(7); }} catch Stop.now(code) {{ code; }};\n\
                 let looped = (0..5).reduce(0) -> acc, i {{ acc + i; }};\n\
                 let same = if s3 + s19 == \"t3t19\" {{ 1; }} else {{ 0; }};\n\
                 {} + ({}).int() + caught + looped + same;\n    }}\n}}\n\
         async main() is int {{ Stdout().writeln((await Wide().run()).string()); 0; }}\n",
        ints.join(" + "),
        floats.join(" + ")
    );
    // Σ0..150 = 11175, Σ(i + .5) over 0..10 = 50, caught 7, looped 10, same 1.
    for stress in ["0", "1"] {
        let mut child = okkama()
            .args(["run", "-"])
            .env("SPARROW_CORE_GC_STRESS", stress)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(source.as_bytes()).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "stress {stress}: {}", stderr(&output));
        assert_eq!(stdout(&output), "11243\n", "stress {stress}");
    }
}

fn doctest_run(name: &str, source: &str) -> Output {
    let file = TempFile::new(name, source.as_bytes());
    okkama().args(["run", "-t", file.path()]).output().unwrap()
}

#[test]
fn doctest_compile_default_context_and_main_never_runs_without_opt_in() {
    let out = doctest_run("doctest-context.ok", r#"module sample;
import "io/stdout" as out;
// Examples use this file's imports and declarations.
//
// ```okkama
// main() is int { out.Stdout().writeln(Value().answer().string()); panic "must not run"; }
// ```
//
// ```okkama,ignore
// incomplete …
// ```

object Value { Value(); answer() is int { 42; } }
main() is int { panic "original main must not run"; }
"#);
    assert!(out.status.success(), "{}\n{}", stdout(&out), stderr(&out));
    assert!(stdout(&out).contains("doctest") && stdout(&out).contains("compile"), "{}", stdout(&out));
    // Paths include a process id, which may itself contain "42".
    assert!(!stdout(&out).lines().any(|line| line == "42"), "{}", stdout(&out));
}

#[test]
#[cfg(unix)]
fn doctest_runnable_expected_output_and_invalid_output() {
    let source = r#"module sample;
// ```okkama,run
// import "io/stdout" take Stdout;
// main() is int { Stdout().writeln("ready"); 0; }
// ```
// ```output
// ready
// ```

object Marker { Marker(); }
"#;
    let good = doctest_run("doctest-output-good.ok", source);
    assert!(good.status.success(), "{}\n{}", stdout(&good), stderr(&good));
    assert!(stdout(&good).contains("run"), "{}", stdout(&good));
    let bad = doctest_run("doctest-output-bad.ok", &source.replace("// ready\n", "// wrong\n"));
    assert_eq!(bad.status.code(), Some(1));
    assert!(stderr(&bad).contains("expected stdout") && stderr(&bad).contains("wrong"), "{}", stderr(&bad));
}

#[test]
fn doctest_compile_failure_maps_to_original_comment_and_propagates_exit() {
    let bad = doctest_run("doctest-location.ok", "module sample;\r\n// Résumé.\r\n//\r\n// ```okkama\r\n// main() is int {\r\n//     let value is int = \"bad\";\r\n//     value;\r\n// }\r\n// ```\r\n\r\nobject Marker { Marker(); }\r\n");
    assert_eq!(bad.status.code(), Some(1));
    assert!(stderr(&bad).contains("doctest-location.ok:6:"), "{}", stderr(&bad));
    let metadata = doctest_run("doctest-metadata.ok", "module sample;\n// ```okkama,run\n// 0;\n// ```\n\nobject Marker { Marker(); }\n");
    assert_eq!(metadata.status.code(), Some(1));
    assert!(stderr(&metadata).contains("expected output"), "{}", stderr(&metadata));
}

#[test]
#[cfg(unix)]
fn doctest_timeout_output_limits_and_temporary_cleanup() {
    let root = std::env::temp_dir().join(format!("okkama-doctest-cleanup-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let file = TempFile::new("doctest-timeout.ok", b"module sample;\n// ```okkama,run\n// main() is int { loop {} }\n// ```\n// ```output\n// ```\n\nobject Marker { Marker(); }\n");
    let before = std::time::Instant::now();
    let out = okkama().args(["run", "-t", file.path()]).env("TMPDIR", &root).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("timeout (3 seconds)"), "{}", stderr(&out));
    assert!(before.elapsed().as_secs() < 15);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0, "temporary directory leaked");
    std::fs::write(&file.0, "module sample;\n// ```okkama,run\n// main() is int { 0; }\n// ```\n// ```output\n// ```\n\nobject Marker { Marker(); }\n").unwrap();
    let success = okkama().args(["run", "-t", file.path()]).env("TMPDIR", &root).output().unwrap();
    assert!(success.status.success(), "{}", stderr(&success));
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0, "success leaked temporary files");
    std::fs::remove_dir(&root).unwrap();
    let output = doctest_run("doctest-limit.ok", "module sample;\n// ```okkama,run\n// import \"runtime/stdio\" take stdout_write;\n// main() is int { loop { stdout_write(@byte(65, 66, 67, 10)); } }\n// ```\n// ```output\n// ```\n\nobject Marker { Marker(); }\n");
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("output"), "{}", stderr(&output));
}

#[test]
#[cfg(unix)]
fn doctest_sandbox_denies_host_effects_and_repository_writes() {
    for (name, import, call, permission) in [
        // The interfaces, not ip_parse: address text is pure since #1133.
        ("net", "runtime/network\" take network_interfaces", "network_interfaces()", "Net"),
        ("env", "runtime/environment\" take environment_snapshot", "environment_snapshot()", "Env"),
        ("fs", "runtime/fs\" take path_encode", "path_encode(\"must-not-create\")", "Fs"),
    ] {
        let source = format!("module sample;\n// ```okkama,run\n// import \"{import};\n// main() is int {{ let _denied = {call}; 0; }}\n// ```\n// ```output\n// ```\n\nobject Marker {{ Marker(); }}\n");
        let out = doctest_run(&format!("doctest-sandbox-{name}.ok"), &source);
        assert_eq!(out.status.code(), Some(1));
        assert!(stderr(&out).contains(&format!("{permission} permission")), "{}", stderr(&out));
    }
    assert!(!PathBuf::from("must-not-create").exists());
}

#[test]
fn missing_docs_user_warning_and_std_wave_enforcement_use_file_identity() {
    let user = TempFile::new("missing-docs-user.ok", b"module io/stdout;\nobject Undocumented { Undocumented(); }\n");
    let out = run(&["lint", user.path()]);
    assert!(stdout(&out).contains("warning[missing-docs]"), "{}", stdout(&out));
    assert!(!stdout(&out).contains("error[missing-docs]"));
    let root = std::env::temp_dir().join(format!("okkama-doc-wave-{}", std::process::id()));
    std::fs::create_dir_all(root.join("io")).unwrap();
    let module = root.join("io/stdout.ok");
    std::fs::write(&module, "module io/stdout;\nobject Undocumented { Undocumented(); }\n").unwrap();
    let out = okkama().args(["lint", module.to_str().unwrap()]).env("OKKAMA_STDLIB_DIR", &root).output().unwrap();
    assert!(stdout(&out).contains("error[missing-docs]"), "{}\n{}", stdout(&out), stderr(&out));
    let gate = okkama().args(["run", "-t", module.to_str().unwrap()]).env("OKKAMA_STDLIB_DIR", &root).output().unwrap();
    assert_eq!(gate.status.code(), Some(1));
    assert!(stderr(&gate).contains("missing-docs"), "{}", stderr(&gate));
    std::fs::write(&module, "module renamed;\nobject Undocumented { Undocumented(); }\n").unwrap();
    let renamed = okkama().args(["lint", module.to_str().unwrap()]).env("OKKAMA_STDLIB_DIR", &root).output().unwrap();
    assert!(stdout(&renamed).contains("error[missing-docs]"), "{}", stdout(&renamed));
    let outside = root.join("other.ok");
    std::fs::write(&outside, "module other;\nobject Undocumented { Undocumented(); }\n").unwrap();
    let out = okkama().args(["lint", outside.to_str().unwrap()]).env("OKKAMA_STDLIB_DIR", &root).output().unwrap();
    assert!(stdout(&out).contains("warning[missing-docs]"), "{}", stdout(&out));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn doctest_memory_limit_and_compile_only_when_isolation_cannot_start() {
    let source = r#"module sample;
// ```okkama,run
// object Grow {
//     Grow();
//     double(text is string) is int { if text == "" { return 0; } self.double(text + text); }
// }
// main() is int { Grow().double("x"); }
// ```
// ```output
// ```

object Marker { Marker(); }
"#;
    let output = doctest_run("doctest-memory.ok", source);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("memory"), "{}", stderr(&output));
    let file = TempFile::new("doctest-unavailable.ok", b"module sample;\n// ```okkama,run\n// main() is int { panic \"must not execute\"; }\n// ```\n// ```output\n// ```\n\nobject Marker { Marker(); }\n");
    let unavailable = file.0.join("nonexistent");
    let out = okkama().args(["run", "-t", file.path()]).env("TMPDIR", unavailable).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("compile-only: isolation unavailable"), "{}", stdout(&out));
}

#[test]
fn doctest_multifile_module_preserves_local_imports_and_explicit_module_context() {
    let root = std::env::temp_dir().join(format!("okkama-doctest-imports-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let first = root.join("first.ok");
    let second = root.join("second.ok");
    std::fs::write(root.join("dependency.ok"), "module dependency; object Dependency { Dependency(); answer() is int { 41; } }").unwrap();
    std::fs::write(&first, "module sample;\nimport \"dependency\" as dep;\n// ```okkama\n// main() is int { dep.Dependency().answer() + Value().answer(); }\n// ```\n//\n// ```okkama\n// module independent;\n// import \"dependency\" take Dependency;\n// main() is int { Dependency().answer(); }\n// ```\n\nobject Marker { Marker(); }\n").unwrap();
    std::fs::write(&second, "module sample; object Value { Value(); answer() is int { 1; } }").unwrap();
    let output = okkama().args(["run", "-t", first.to_str().unwrap(), second.to_str().unwrap()]).output().unwrap();
    assert!(output.status.success(), "{}\n{}", stdout(&output), stderr(&output));
    assert_eq!(stdout(&output).matches("(compile)").count(), 2);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn doctest_runtime_failure_points_to_the_original_statement() {
    let output = doctest_run("doctest-runtime-place.ok", "module sample;\n// ```okkama,run\n// main() is int {\n//     let number = 1;\n//     panic number.string();\n// }\n// ```\n// ```output\n// ```\n\nobject Marker { Marker(); }\n");
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("doctest-runtime-place.ok:5:"), "{}", stderr(&output));
}

#[test]
fn doctest_syntax_failures_keep_positions_and_filters_select_examples() {
    let source = "module sample;\n// ```okkama\n// main() is int {\n//     let = 1;\n//     0;\n// }\n// ```\n\nobject Marker { Marker(); }\n";
    let output = doctest_run("doctest-syntax.ok", source);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("doctest-syntax.ok:4:"), "{}", stderr(&output));
    let file = TempFile::new("doctest-filter.ok", b"module sample;\n// ```okkama\n// let count is int = 42;\n// ```\n\nobject Marker { Marker(); }\ntest \"inline\" { test.ok(true); }\n");
    let selected = run(&["run", "-t", "--filter", "doctest", file.path()]);
    assert!(selected.status.success(), "{}", stderr(&selected));
    assert!(stdout(&selected).contains("(compile)"));
    let inline = run(&["run", "-t", "--filter", "inline", file.path()]);
    assert!(inline.status.success(), "{}", stderr(&inline));
    assert!(!stdout(&inline).contains("(compile)"));
}

#[test]
fn doctest_compile_checks_test_and_fake_bodies_instead_of_skipping_them() {
    let output = doctest_run("doctest-test-body.ok", "module sample;\n// ```okkama\n// test \"typed\" {\n//     let number is int = \"bad\";\n//     test.is(number, 1);\n// }\n// ```\n\nobject Marker { Marker(); }\n");
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("doctest-test-body.ok:4:"), "{}", stderr(&output));
    let source = "module sample;\n// ```okkama\n// role Counter {\n//     count() is int;\n//     fake {\n//         count() is int { \"bad\"; }\n//     }\n// }\n// test \"fake\" { test.is(Counter.fake().count(), 1); }\n// ```\n\nobject Marker { Marker(); }\n";
    let fake = doctest_run("doctest-fake-body.ok", source);
    assert_eq!(fake.status.code(), Some(1));
    assert!(stderr(&fake).contains("doctest-fake-body.ok:6:"), "{}", stderr(&fake));
    let valid = source.replace("\"bad\"", "1").replace("// ```okkama\n", "// ```okkama,run\n")
        .replace("// ```\n\nobject", "// ```\n// ```output\n// ```\n\nobject");
    let compiled = doctest_run("doctest-test-profile.ok", &valid);
    assert!(compiled.status.success(), "{}", stderr(&compiled));
    assert!(stdout(&compiled).contains("compile-only: isolation unavailable"), "{}", stdout(&compiled));
}


#[test]
fn missing_docs_gate_preserves_normal_frontend_diagnostic_locations() {
    let source = TempFile::new("missing-docs-syntax.ok", b"module sample;\nmain() is int {\n    let = 1;\n}\n");
    for command in ["check", "ir", "build", "run"] {
        let mut args = vec![command, source.path()];
        let output_file = TempFile::absent("missing-docs-unused.spb");
        if command == "build" { args.extend(["-o", output_file.path()]); }
        let output = run(&args);
        assert_eq!(output.status.code(), Some(1));
        assert!(stderr(&output).contains("missing-docs-syntax.ok:3:"), "{command}: {}", stderr(&output));
    }
}


#[test]
#[cfg(not(unix))]
fn doctest_unsupported_process_monitor_falls_back_to_compile_only() {
    let output = doctest_run("doctest-platform.ok", "module sample;\n// ```okkama,run\n// main() is int { panic \"never execute without isolation\"; }\n// ```\n// ```output\n// ```\n\nobject Marker { Marker(); }\n");
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("compile-only: isolation unavailable"));
}

#[test]
fn doctest_can_import_the_documented_module_as_a_caller() {
    let root = std::env::temp_dir().join(format!("okkama-doctest-self-import-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("api.ok");
    std::fs::write(&file, "module api;\n// ```okkama\n// import \"api\" as library;\n// main() is int { library.Value().answer(); }\n// ```\n\nobject Value { Value(); answer() is int { 42; } }\n").unwrap();
    let output = run(&["run", "-t", file.to_str().unwrap()]);
    assert!(output.status.success(), "{}\n{}", stdout(&output), stderr(&output));
    assert!(stdout(&output).contains("(compile)"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn man_publishing_formats_select_public_declarations_without_running_examples() {
    let file = TempFile::new("publish.ok", b"module publishing;\n// Reference [Thing.send].\n//\n// ```okkama,run\n// main() is int { panic \"must not execute\"; }\n// ```\n// ```output\n// ```\n\n// Public thing.\nobject Thing {\n// Send an int.\nsend(value is int) is void {}\n// Send a string.\nsend(value is string) is void {}\nhidden secret() is void {}\n}\nhidden object Secret {}\n");
    for format in ["man", "html", "json"] {
        let output = man(&[file.path(), "--format", format]);
        assert!(output.status.success(), "{format}: {}", stderr(&output));
        let page = stdout(&output);
        assert!(page.contains("okkama-doc:/publishing#Thing.send"), "{page}");
        assert!(!page.contains("secret()") && !page.contains("Secret"));
        let selected = man(&[file.path(), "Thing.send", "--format", format]);
        assert!(selected.status.success(), "{}", stderr(&selected));
        assert!(stdout(&selected).contains("send(value is int)") && stdout(&selected).contains("send(value is string)"));
        assert!(!stdout(&selected).contains("must not execute"));
    }
    for args in [&["--all"][..], &["--output"], &["--format", "html", "--output", "out"], &["--all", "--format", "html"], &["--all", "--format", "html", "--output", "out", file.path()], &["--all", "-k", "x"]] {
        assert_eq!(man(args).status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn man_publishing_builds_all_std_html_man_and_versioned_json() {
    let root = std::env::temp_dir().join(format!("okkama-publish-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let export = |format: &str, dest: &std::path::Path| okkama().args(["man", "--all", "--format", format, "--output", dest.to_str().unwrap()]).env_remove("OKKAMA_IMPORT_DIRS").output().unwrap();
    let html_dir = root.join("html");
    let output = export("html", &html_dir);
    assert!(output.status.success(), "{}", stderr(&output));
    let index = std::fs::read_to_string(html_dir.join("index.html")).unwrap();
    assert!(index.contains("href=\"io-stdout.html\""));
    let page = std::fs::read_to_string(html_dir.join("io-stdout.html")).unwrap();
    assert!(page.contains("id=\"Stdout.writeln\""));
    let stream = std::fs::read_to_string(html_dir.join("io-stream.html")).unwrap();
    assert!(stream.contains("id=\"Writing\""));
    // A page for every module of std, and no other: `io/stdout.ok` is `io-stdout.html`.
    let std_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std");
    let mut modules = std::collections::BTreeSet::new();
    let mut directories = vec![std_dir.clone()];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                directories.push(path);
            } else if path.extension().is_some_and(|extension| extension == "ok") {
                let module = path.strip_prefix(&std_dir).unwrap().with_extension("");
                modules.insert(module.to_str().unwrap().replace(std::path::MAIN_SEPARATOR, "-"));
            }
        }
    }
    let pages: std::collections::BTreeSet<_> = std::fs::read_dir(&html_dir).unwrap()
        .map(|page| page.unwrap().path().file_stem().unwrap().to_str().unwrap().to_owned())
        .filter(|page| page != "index").collect();
    assert_eq!(pages, modules);
    let module_count = modules.len();
    let man_dir = root.join("man3");
    let output = export("man", &man_dir);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(std::fs::read_to_string(man_dir.join("io-stdout.3ok")).unwrap().starts_with(".TH"));
    assert_eq!(std::fs::read_dir(&man_dir).unwrap().count(), module_count);
    let json_dir = root.join("json");
    let output = export("json", &json_dir);
    assert!(output.status.success(), "{}", stderr(&output));
    let bytes = std::fs::read(json_dir.join("reference.json")).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["modules"].as_array().unwrap().len(), module_count);
    assert!(json_dir.join("schema-v1.json").is_file());
    let again = export("json", &json_dir);
    assert!(again.status.success(), "{}", stderr(&again));
    assert_eq!(std::fs::read(json_dir.join("reference.json")).unwrap(), bytes);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn man_publishing_installs_only_generated_section_three_pages() {
    let root = std::env::temp_dir().join(format!("okkama-man-install-{}", std::process::id()));
    let library = root.join("std");
    let prefix = root.join("prefix with spaces");
    std::fs::create_dir_all(library.join("io")).unwrap();
    std::fs::write(library.join("io/stdout.ok"), "module io/stdout;\n// Output reference.\n\n// Public sink.\nobject Sink {}\n").unwrap();
    let script = std_dir().parent().unwrap().join("tools/install-man.sh");
    let output = Command::new("bash").arg(&script).arg(tree::OKKAMA).arg(&library).arg(&prefix).output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(prefix.join("share/man/man3/io-stdout.3ok").is_file());
    assert_eq!(std::fs::read_to_string(prefix.join("lib/okkama/man-pages.txt")).unwrap(), "io-stdout.3ok\n");
    // A failed generation must not replace an installed page or its manifest.
    let original = std::fs::read(prefix.join("share/man/man3/io-stdout.3ok")).unwrap();
    std::fs::write(library.join("io/stdout.ok"), "module broken; object {").unwrap();
    let failed = Command::new("bash").arg(script).arg(tree::OKKAMA).arg(&library).arg(&prefix).output().unwrap();
    assert!(!failed.status.success());
    assert_eq!(std::fs::read(prefix.join("share/man/man3/io-stdout.3ok")).unwrap(), original);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn man_publishing_package_archive_installs_and_uninstalls_its_own_pages() {
    let root = std::env::temp_dir().join(format!("okkama-man-package-{}", std::process::id()));
    let target = root.join("target");
    std::fs::create_dir_all(target.join("release")).unwrap();
    for tool in ["okkama", "sparrow", "blade"] {
        std::fs::copy(tree::OKKAMA, target.join("release").join(tool)).unwrap();
    }
    let repo = std_dir().parent().unwrap().to_path_buf();
    let out = root.join("dist");
    let package = Command::new("bash").arg(repo.join("tools/package.sh"))
        .args(["--no-build", "--man-pages", "--version", "test-515", "--out"]).arg(&out)
        .env("CARGO_TARGET_DIR", &target).output().unwrap();
    assert!(package.status.success(), "{}", stderr(&package));
    // The package, not its symbols archive (#1109).
    let archive = std::fs::read_dir(&out).unwrap().map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().ends_with(".tar.gz") && !path.to_string_lossy().ends_with("-symbols.tar.gz")).unwrap();
    let unpack = root.join("unpack"); std::fs::create_dir_all(&unpack).unwrap();
    assert!(Command::new("tar").arg("-xzf").arg(archive).arg("-C").arg(&unpack).status().unwrap().success());
    let payload = std::fs::read_dir(unpack).unwrap().next().unwrap().unwrap().path();
    let prefix = root.join("prefix with spaces");
    let installed = Command::new("bash").arg(payload.join("install.sh")).arg("--prefix").arg(&prefix).output().unwrap();
    assert!(installed.status.success(), "{}", stderr(&installed));
    assert!(prefix.join("share/man/man3/io-stdout.3ok").is_file());
    // #1340: the installed prefix carries the licence texts, byte for byte as the repository's.
    let licence = prefix.join("share/doc/okkama/LICENSE");
    assert_eq!(std::fs::read(&licence).unwrap(), std::fs::read(repo.join("LICENSE")).unwrap());
    let checked = Command::new("bash").arg(repo.join("tools/check-installed-license.sh")).arg("prefix").arg(&prefix)
        .output().unwrap();
    assert!(checked.status.success(), "{}{}", stdout(&checked), stderr(&checked));
    let unrelated = prefix.join("share/man/man3/unrelated.3ok");
    std::fs::write(&unrelated, "Unrelated package").unwrap();
    let removed = Command::new("bash").arg(prefix.join("lib/okkama/uninstall.sh")).output().unwrap();
    assert!(removed.status.success(), "{}", stderr(&removed));
    assert!(!prefix.join("share/man/man3/io-stdout.3ok").exists());
    assert!(!licence.exists());
    assert!(unrelated.exists());
    // #1341: the symbols archive carries the licence and third-party texts beside the unstripped binaries; the
    // check fails when a notice is missing or substituted.
    let symbols = std::fs::read_dir(&out).unwrap().map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().ends_with("-symbols.tar.gz")).unwrap();
    let check = |archive: &std::path::Path| Command::new("bash").arg(repo.join("tools/check-installed-license.sh"))
        .arg("symbols").arg(archive).output().unwrap();
    let checked = check(&symbols);
    assert!(checked.status.success(), "{}{}", stdout(&checked), stderr(&checked));
    let unpacked = root.join("symbols");
    std::fs::create_dir_all(&unpacked).unwrap();
    assert!(Command::new("tar").arg("-xzf").arg(&symbols).arg("-C").arg(&unpacked).status().unwrap().success());
    let top = std::fs::read_dir(&unpacked).unwrap().next().unwrap().unwrap().path();
    let notices = top.join("THIRD-PARTY-NOTICES");
    let original = std::fs::read(&notices).unwrap();
    assert_eq!(original, std::fs::read(repo.join("tools/third-party/THIRD-PARTY-NOTICES")).unwrap());
    for (case, broken) in [("missing", None), ("substituted", Some(b"not the notices\n".to_vec()))] {
        match &broken {
            None => std::fs::remove_file(&notices).unwrap(),
            Some(bytes) => std::fs::write(&notices, bytes).unwrap(),
        }
        let archive = root.join(format!("{case}-symbols.tar.gz"));
        assert!(Command::new("tar").arg("-czf").arg(&archive).arg("-C").arg(&unpacked)
            .arg(top.file_name().unwrap()).status().unwrap().success());
        let failed = check(&archive);
        assert_eq!(failed.status.code(), Some(1), "{case}: {}{}", stdout(&failed), stderr(&failed));
        assert!(stderr(&failed).contains("THIRD-PARTY-NOTICES"), "{case}: {}", stderr(&failed));
        std::fs::write(&notices, &original).unwrap();
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn man_publishing_keeps_doctest_validation_and_missing_docs_lint_separate() {
    let file = TempFile::new("publish-invalid-example.ok", b"module sample;\n// ```okkama\n// let value is int = \"bad\";\n// ```\n\nobject Undocumented {}\n");
    for format in ["man", "html", "json"] {
        let output = man(&[file.path(), "--format", format]);
        assert!(output.status.success(), "{format}: {}", stderr(&output));
        assert!(stdout(&output).contains("let value is int"));
        assert!(!stderr(&output).contains("missing-docs"));
    }
    let checked = run(&["run", "-t", file.path()]);
    assert_eq!(checked.status.code(), Some(1));
    assert!(stderr(&checked).contains("compilation failed"));
    let lint = run(&["lint", file.path()]);
    assert_eq!(lint.status.code(), Some(1));
    assert!(stdout(&lint).contains("warning[missing-docs]"));
}

/// #1009: a test report shows a byte as 0..255 and a char as the character,
/// as the language prints them, not as a signed Java byte and a code point.
#[test]
fn test_reports_show_bytes_and_chars_as_the_language_prints_them() {
    let source = TempFile::new(
        "shown-values.ok",
        "module app v1.0.0;\nmain() is int { 0; }\ntest \"bytes\" { test.is(byte(200), byte(201)); }\n\
         test \"chars\" { test.is('Ж', 'Ы'); }\ntest \"arrays\" { test.is(@byte(200, 7), @byte(201, 7)); }\n"
            .as_bytes(),
    );
    let output = run(&["run", "-t", source.path()]);
    let text = format!("{}{}", stdout(&output), stderr(&output));
    assert!(text.contains("expected 201, got 200"), "{text}");
    assert!(text.contains("expected 'Ы', got 'Ж'"), "{text}");
    assert!(text.contains("[200, 7]"), "{text}");
    assert!(!text.contains("-56"), "{text}");
}

/// #1017: every command `--help` lists has a `help` page, the pages name
/// every IR pass and lint rule and the exit code 4, `check` refuses a
/// `--format` it would ignore, and the dead worker key `--stdlib` is gone.
#[test]
fn help_pages_are_complete_and_check_refuses_format() {
    for command in ["check", "run", "fmt", "lint", "env", "lsp", "repl", "exec", "man", "ir"] {
        let output = run(&["help", command]);
        assert_eq!(output.status.code(), Some(0), "help {command}: {}", stderr(&output));
        assert!(!stdout(&output).is_empty(), "help {command}");
    }
    let main = stdout(&run(&["--help"]));
    assert!(main.contains("okkama man [MODULE [NAME | NAME.ACTION] | -k QUERY | --all] [--format FORMAT]"), "{main}");
    let ir = stdout(&run(&["help", "ir"]));
    for pass in ["statics", "regions", "tail-calls", "fold", "hoist", "undef", "jumps"] {
        assert!(ir.contains(pass), "{pass}: {ir}");
    }
    let lint = stdout(&run(&["help", "lint"]));
    for rule in ["hidden-error", "non-exhaustive-match", "doc-note", "unresolved-doc-link", "accessor"] {
        assert!(lint.contains(rule), "{rule}: {lint}");
    }
    let source = TempFile::new("check-format.ok", HELLO.as_bytes());
    let output = run(&["check", "--format", "json", source.path()]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(stderr(&output).contains("check has no --format option"), "{}", stderr(&output));
    let output = run(&["run", "--stdlib", "/tmp", source.path()]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
}

/// #1198: `fmt --check` prints a unified diff of what it would change (exit status 1), nothing for a formatted file
/// (0); standard input is named `<stdin>`, and several files give their diffs in order.
#[test]
fn fmt_check_prints_what_would_change() {
    let unformatted = "module app v1.0.0;\n\nmain() is int {\n    let x = 1;\n    if x == 1 { x = 2; } else { x = 3; }\n    \
                       let h = [1,2];   \n    0;\n}";
    let file = TempFile::new("fmt-check-diff.ok", unformatted.as_bytes());
    let output = run(&["fmt", "--check", file.path()]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let name = file.path();
    assert_eq!(
        stdout(&output),
        format!(
            "--- {name}\n+++ {name}\t(formatted)\n@@ -2,7 +2,12 @@\n \n main() is int {{\n     let x = 1;\n\
             -    if x == 1 {{ x = 2; }} else {{ x = 3; }}\n-    let h = [1,2];···\n+    if x == 1 {{\n+        x = 2;\n\
             +    }}\n+    else {{\n+        x = 3;\n+    }}\n+    let h = [1, 2];\n     0;\n-}}\n\
             \\ No newline at end of file\n+}}\n"
        )
    );
    let formatted = "module app v1.0.0;\n\nmain() is int { 0; }\n";
    let clean = TempFile::new("fmt-check-clean.ok", formatted.as_bytes());
    let output = run(&["fmt", "--check", clean.path()]);
    assert_eq!((output.status.code(), stdout(&output).as_str()), (Some(0), ""), "{}", stderr(&output));
    let output = run_stdin(&["fmt", "--check", "-", clean.path(), file.path()], b"module app v1.0.0;\nmain() is int { 0; }\n");
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let text = stdout(&output);
    let headers: Vec<&str> = text.lines().filter(|line| line.starts_with("--- ")).collect();
    assert_eq!(headers, ["--- <stdin>".to_string(), format!("--- {name}")], "{text}");
    assert!(text.starts_with("--- <stdin>\n+++ <stdin>\t(formatted)\n@@ -1,2 +1,3 @@\n module app v1.0.0;\n"), "{text}");
}

/// #1296: a `match` whose remainder is `case _ { … }` is formatted, not
/// refused: `fmt --check` passes on the formatted file (0), reports a change on
/// an unformatted one (1), and `fmt` prints it with the spelling kept.
#[test]
fn fmt_keeps_a_case_remainder_block() {
    let formatted = "module fmtbug;\n\nmain() is int {\n    let x = Maybe.some(1);\n    let y = match x {\n        \
                     case Maybe.some(v): v;\n        case _ {\n            let z = 2;\n            z;\n        }\n    };\n    y;\n}\n";
    let clean = TempFile::new("fmt-case-remainder.ok", formatted.as_bytes());
    let output = run(&["fmt", "--check", clean.path()]);
    assert_eq!((output.status.code(), stdout(&output).as_str()), (Some(0), ""), "{}", stderr(&output));
    let messy = TempFile::new(
        "fmt-case-remainder-messy.ok",
        b"module fmtbug;\nmain() is int { let x = Maybe.some(1); let y = match x { case Maybe.some(v): v; case _ { let z = 2; z; } }; y; }\n",
    );
    let output = run(&["fmt", "--check", messy.path()]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(!stderr(&output).contains("formatter error"), "{}", stderr(&output));
    let output = run(&["fmt", messy.path()]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), formatted);
}

/// #1017: standard input that cannot be read as text is an input/output
/// error for `fmt -` (3), as an unreadable file is; it was 1.
#[test]
fn fmt_unreadable_standard_input_is_an_io_error() {
    let output = run_stdin(&["fmt", "-"], b"module app v1.0.0;\n\xff\n");
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert!(stderr(&output).contains("cannot read standard input"), "{}", stderr(&output));
    let file = TempFile::new("fmt-unreadable.ok", b"module app v1.0.0;\n\xff\n");
    assert_eq!(run(&["fmt", file.path()]).status.code(), Some(3));
}


#[test]
fn interactive_commands_validate_arguments_before_starting() {
    for command in ["lsp", "repl"] {
        let expected = run(&["help", command]);
        assert_eq!(expected.status.code(), Some(0));
        let output = run(&[command, "--help"]);
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(output.stdout, expected.stdout);
        assert!(output.stderr.is_empty());
        for (arguments, bad) in [
            (vec!["extra"], "extra"), (vec!["--unknown"], "--unknown"), (vec!["-h"], "-h"),
            (vec!["--help", "extra"], "extra"), (vec!["extra", "--help"], "extra"),
            (vec!["--help", "--help"], "--help"),
        ] {
            let mut args = vec![command];
            args.extend(arguments);
            let output = run(&args);
            assert_eq!(output.status.code(), Some(2), "{args:?}: {}", stderr(&output));
            assert!(output.stdout.is_empty());
            assert!(stderr(&output).contains(bad), "{}", stderr(&output));
        }
    }
}

#[test]
fn entry_result_report_is_independent_of_integer_magnitude() {
    let artifact = TempFile::new("entry-result-report.spb", b"");
    for value in ["0", "42", "255", "256", "300", "-1", "9223372036854775807", "-9223372036854775808", "1180591620717411303424", "-1180591620717411303424"] {
        let source = format!("module app; main() is int {{ {value}; }}");
        let built = run_stdin(&["build", "-", "-o", artifact.path()], source.as_bytes());
        assert_eq!(built.status.code(), Some(0), "{}", stderr(&built));
        for interpret in ["0", "1"] {
            for output in [run_stdin_engine(&["run", "-"], source.as_bytes(), interpret), okkama().args(["exec", artifact.path()]).env("SPARROW_CORE_INTERPRET", interpret).output().unwrap()] {
                let (code, report) = match value.parse::<u8>() {
                    Ok(code) => (code, String::new()),
                    Err(_) => (1, format!("RuntimeError: main() must return an int in 0..255, got {value}\n")),
                };
                assert_eq!(output.status.code(), Some(code.into()), "{value}");
                assert!(output.stdout.is_empty());
                assert_eq!(stderr(&output), report);
            }
        }
    }
}

/// #1470 (Book §14.4): an uncaught failure's report shows an array bounds failure's index and length, and cuts a long
/// message at `REPORT_TEXT_LIMIT` characters with a visible marker, its control characters still escaped; the same
/// on the JIT and the interpreter, through `run` and `exec`.
#[test]
fn uncaught_report_names_bounds_and_cuts_long_messages() {
    use okkama_runtime_core::failure::REPORT_TEXT_LIMIT;
    let kept = REPORT_TEXT_LIMIT - "E.bad(\"\\u{1b}".len();
    let long = format!("E: E.bad(\"\\u{{1b}}{}… ({} more characters)\n", "x".repeat(kept), 200_000 - kept + 2);
    for (source, report) in [
        ("module app; main() is int { let xs = [1]; let i = 5; let y = xs[i]; 0; }", "RuntimeError: Array index out of bounds: index 5, length 1\n".to_string()),
        ("module app; main() is int { let xs is @int = []; xs[-3]; }", "RuntimeError: Array index out of bounds: index -3, length 0\n".to_string()),
        (
            "module app; enum E is Error = (bad(s is string)); main() is int { throw E.bad(\"\\u{1b}\" + \"x\".repeat(200000)); }",
            long,
        ),
    ] {
        let artifact = TempFile::new("uncaught-report-1470.spb", b"");
        let built = run_stdin(&["build", "-", "-o", artifact.path()], source.as_bytes());
        assert_eq!(built.status.code(), Some(0), "{}", stderr(&built));
        for interpret in ["0", "1"] {
            let mut ran = okkama();
            ran.args(["run", "-"]).env("SPARROW_CORE_INTERPRET", interpret).env("OKKAMA_TRACE", "off");
            ran.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
            let mut child = ran.spawn().unwrap();
            child.stdin.take().unwrap().write_all(source.as_bytes()).unwrap();
            let ran = child.wait_with_output().unwrap();
            let executed = okkama()
                .args(["exec", artifact.path()])
                .env("SPARROW_CORE_INTERPRET", interpret)
                .env("OKKAMA_TRACE", "off")
                .output()
                .unwrap();
            for output in [ran, executed] {
                assert_eq!(output.status.code(), Some(1), "{source}");
                let text = stderr(&output);
                assert!(!text.contains('\u{1b}'), "a raw control character in the report");
                assert_eq!(text, report, "{source} (interpreter: {interpret})");
            }
        }
    }
}

/// #1087: `okkama env` names what else a build depends on, so Blade can
/// fingerprint it: each `OKKAMA_IMPORT_DIRS` directory in search order (empty
/// parts skipped, a missing one marked), and each set variable that changes
/// what `okkama build` produces, its value quoted; a check, a trace or an
/// unrelated variable is not named.
#[test]
fn env_names_the_import_dirs_and_the_build_environment() {
    let dir = std::env::temp_dir().join(format!("okkama-env-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let missing = dir.join("missing");
    let output = okkama()
        .arg("env")
        .env("OKKAMA_IMPORT_DIRS", format!("{}::{}", missing.display(), dir.display()))
        .env("OKKAMA_IR_PASSES", "fold,\"x\"\nnone")
        .env("OKKAMA_OWNERSHIP_PROTOTYPE", "1")
        .env("OKKAMA_VERIFY_OWNERSHIP", "1")
        .env("OKKAMA_TRACE", "0")
        .env("OKKAMA_UNRELATED", "1")
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    let extra: Vec<&str> = text.lines().filter(|line| line.starts_with("import ") || line.starts_with("build ")).collect();
    assert_eq!(
        extra,
        [
            format!("import    {} (missing)", missing.display()),
            format!("import    {}", dir.display()),
            "build     OKKAMA_IR_PASSES=\"fold,\\\"x\\\"\\nnone\"".to_string(),
            "build     OKKAMA_OWNERSHIP_PROTOTYPE=\"1\"".to_string(),
        ],
        "{text}"
    );

    let plain = okkama()
        .arg("env")
        .env_remove("OKKAMA_IMPORT_DIRS")
        .env_remove("OKKAMA_IR_PASSES")
        .env_remove("OKKAMA_OWNERSHIP_PROTOTYPE")
        .output()
        .unwrap();
    let text = stdout(&plain);
    assert!(!text.lines().any(|line| line.starts_with("import ") || line.starts_with("build ")), "{text}");
    assert!(text.starts_with("okkama ") && text.contains("\nstd       "), "{text}");
}

/// #1101: a test runs the binary with the std of this tree, whatever `CARGO_TARGET_DIR` it was built into: through
/// `tree::okkama()`, and no test file names the binary any other way (one that starts it from another program
/// passes `tree::OKKAMA` and `tree::std_dir()`).
#[test]
fn tests_run_okkama_with_the_std_of_this_tree() {
    let output = okkama().arg("env").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    let line = format!("std       {}", tree::std_dir().display());
    assert!(text.lines().any(|found| found == line), "{line:?} in\n{text}");

    let binary = concat!("CARGO_BIN_EXE", "_okkama");
    let tests = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut files = Vec::new();
    let mut directories = vec![tests.clone()];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                directories.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }
    let stray: Vec<_> = files
        .iter()
        .filter(|file| !file.ends_with("tree/mod.rs"))
        .filter(|file| std::fs::read_to_string(file).unwrap().contains(binary))
        .map(|file| file.strip_prefix(&tests).unwrap().display().to_string())
        .collect();
    assert!(files.len() > 40, "{files:?}");
    assert!(stray.is_empty(), "run the binary through tree::okkama(): {stray:?}");
}

/// #1458 F2/F4/F5: source locations, rejected fallback statements and conditional builtin actions.
#[test]
fn small_diagnostics_name_source_construct_and_import() {
    let program = TempFile::new("comparison-location.ok", br#"module app;
role Pricing { price() is int; }
object Compared<T> { Compared(); equal(a is T, b is T) is bool { a == b; } }
main() is int { let bad is Compared<Pricing> = panic "unused"; 0; }
"#);
    let output = run(&["check", program.path()]);
    let report = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert!(report.contains(&format!("at {}:3:66", program.path())), "{report}");
    assert!(report.contains("Pricing is a role"), "{report}");
    for (statement, name) in [("next", "next"), ("last", "last"), ("return 1", "return")] {
        let source = format!("module app; main() is int {{ let m is Maybe<int> = Maybe.none; let a = [m else {statement}]; 0; }}");
        let output = run_stdin(&["check", "-"], source.as_bytes());
        let report = stderr(&output);
        assert_eq!(output.status.code(), Some(1));
        assert!(report.contains(&format!("After \"else\", a fallback must be a value expression, \"throw\" or \"panic\"; \"{name}\" is a statement.")), "{report}");
    }
    let output = run_stdin(&["check", "-"], b"module app; main() is int { let c = 'a'.less('b'); 0; }");
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("its builtin actions: code, string; import \"compare\" take Order for order"), "{}", stderr(&output));
}

/// #1462: devices accept bytecode without a sidecar and keep compiler warnings.
#[cfg(unix)]
#[test]
fn build_to_a_non_regular_output_keeps_warnings() {
    let link = TempFile::absent("null-output.spb");
    std::os::unix::fs::symlink("/dev/null", &link.0).unwrap();
    for output in [std::path::Path::new("/dev/null"), link.0.as_path()] {
        let built = run_stdin(&["build", "-", "-o", output.to_str().unwrap()],
            b"module app; main() is int { let n = 2; for 0..n -> index { index; } }");
        assert_eq!(built.status.code(), Some(0), "{}", stderr(&built));
        assert!(stderr(&built).contains("warning: For loop value is undefined"), "{}", stderr(&built));
        if output != std::path::Path::new("/dev/null") {
            assert!(!PathBuf::from(format!("{}.map", output.display())).exists());
        }
    }
}

/// #1462: a refused map write neither publishes a new SPB nor overwrites an existing one.
#[test]
fn a_map_write_failure_leaves_the_artifact_unpublished_and_keeps_warnings() {
    for previous in [None, Some(b"previous artifact".as_slice())] {
        let output = TempFile::absent(if previous.is_some() { "old-map-fail.spb" } else { "new-map-fail.spb" });
        if let Some(bytes) = previous { std::fs::write(&output.0, bytes).unwrap(); }
        let map = PathBuf::from(format!("{}.map", output.path()));
        std::fs::create_dir(&map).unwrap();
        let built = run_stdin(&["build", "-", "-o", output.path()],
            b"module app; main() is int { let n = 2; for 0..n -> index { index; } }");
        std::fs::remove_dir(&map).unwrap();
        assert_eq!(built.status.code(), Some(3), "{}", stderr(&built));
        assert!(stderr(&built).contains("warning: For loop value is undefined"), "{}", stderr(&built));
        assert!(stderr(&built).contains(&format!("cannot write `{}`", map.display())), "{}", stderr(&built));
        assert_eq!(std::fs::read(&output.0).ok().as_deref(), previous);
    }
}

/// #1462 / #1205: contract mode is a strict choice.
#[test]
fn contract_cells_switch_rejects_unreadable_values() {
    let file = TempFile::new("contract-cells-env.ok", HELLO.as_bytes());
    for value in [None, Some(std::ffi::OsString::from("")), Some("scan".into())] {
        let mut command = okkama();
        command.args(["run", file.path()]).env_remove("SPARROW_CORE_CONTRACT_CELLS");
        if let Some(value) = value { command.env("SPARROW_CORE_CONTRACT_CELLS", value); }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{}", stderr(&output));
    }
    for value in ["scna", "SCAN", "scan "] {
        let output = okkama().args(["run", file.path()]).env("SPARROW_CORE_CONTRACT_CELLS", value).output().unwrap();
        assert!(!output.status.success());
        assert!(stderr(&output).contains("SPARROW_CORE_CONTRACT_CELLS: expected one of scan"), "{}", stderr(&output));
    }
}

/// #1467: the place of a #1350 comparison obligation is `file:line:col` on every path that reports it: a
/// comparison through a generic object's field (`Holder<T>` holding `any`) in the root file, in a module the root
/// imports (the place names that module's file), and a root read from stdin, under `check` and `run` alike. Never
/// a byte range.
#[test]
fn a_comparison_obligation_names_file_line_and_column_on_every_path() {
    let library = "module shelf v1.0.0;\n\nobject Holder<T> {\n    has item is T;\n    Holder(:item);\n}\n\n\
        object Compared<T> {\n    Compared();\n    equal(a is Holder<T>, b is Holder<T>) is bool { a == b; }\n}\n";
    let user = "\nmain() is int {\n    let bad is Compared<any> = Compared();\n    0;\n}\n";
    let dir = std::env::temp_dir().join(format!("okkama-cli-1467-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let root = dir.join("root.ok");
    std::fs::write(&root, format!("{}{user}", library.replace("module shelf v1.0.0;", "module app v1.0.0;"))).unwrap();
    std::fs::write(dir.join("shelf.ok"), library).unwrap();
    let main = dir.join("main.ok");
    std::fs::write(&main, format!("module app v1.0.0;\nimport \"shelf\" take Compared;\n{user}")).unwrap();
    for command in ["check", "run"] {
        for (file, at) in [(&root, format!("comparison of Holder<T> at {}:10:53)", root.display())), (&main, "shelf.ok:10:53)".to_string())] {
            let output = run(&[command, file.to_str().unwrap()]);
            let report = stderr(&output);
            assert_eq!(output.status.code(), Some(1), "{report}");
            assert!(report.contains(&at), "{command} {}: {report}", file.display());
            assert!(!report.contains("..") && !report.contains("at app:"), "{report}");
        }
    }
    let source = std::fs::read(&root).unwrap();
    let output = run_stdin(&["check", "-"], &source);
    assert!(stderr(&output).contains("comparison of Holder<T> at <stdin>:10:53)"), "{}", stderr(&output));
    let _ = std::fs::remove_dir_all(&dir);
}
