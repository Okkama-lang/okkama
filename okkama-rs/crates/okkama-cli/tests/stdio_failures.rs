//! #1199: a write to a standard stream whose reader has gone (EPIPE) is a `NativeFailure` of `core.stdio` that a
//! program catches like any other I/O failure; uncaught, the run ends with a failure (rc 1), never a panic or a
//! signal. Each run gets a pipe whose read end is closed before the program starts.
mod tree;

use std::io::Write;
use std::os::unix::process::ExitStatusExt;
use std::process::{Output, Stdio};
use std::sync::{Mutex, PoisonError};

/// Which standard stream of the run goes to a pipe nobody reads.
#[derive(Clone, Copy)]
enum Closed {
    Stdout,
    Stderr,
}

fn run_closed(source: &str, closed: Closed) -> Output {
    // One test at a time: macOS makes a pipe and only then marks it close-on-exec, so the program that another
    // test starts in between would hold the read end, and the write would succeed.
    static STARTING: Mutex<()> = Mutex::new(());
    let starting = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
    let (reader, writer) = std::io::pipe().expect("pipe");
    drop(reader);
    let mut command = tree::okkama();
    command.args(["run", "-"]).stdin(Stdio::piped());
    match closed {
        Closed::Stdout => command.stdout(writer).stderr(Stdio::piped()),
        Closed::Stderr => command.stdout(Stdio::piped()).stderr(writer),
    };
    let mut child = command.spawn().expect("start okkama");
    child.stdin.take().expect("stdin").write_all(source.as_bytes()).expect("write the program");
    // The command keeps the pipe's write end until it is dropped: drop it so only the child holds one.
    drop(command);
    drop(starting);
    child.wait_with_output().expect("wait for okkama")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_write_to_a_closed_stderr_is_a_native_failure_the_program_catches() {
    let source = r#"module epipe_caught;
import "io/stdout" take Stdout, Stderr;
main() is int {
    try { Stderr().writeln("lost"); }
    catch failure is NativeFailure {
        Stdout().writeln(failure.domain(), " ", failure.code(), " ", failure.operation());
    }
    try { Stderr().writeln("lost again"); }
    catch e is Error { Stdout().writeln("caught as an Error"); }
    0;
}
"#;
    let output = run_closed(source, Closed::Stderr);
    assert_eq!(output.status.code(), Some(0), "stdout: {}", text(&output.stdout));
    assert_eq!(text(&output.stdout), "core.stdio broken_pipe runtime/stdio@1::stderr_write/1\ncaught as an Error\n");
}

#[test]
fn an_uncaught_write_to_a_closed_stderr_ends_the_run_with_a_failure() {
    let source = r#"module epipe_uncaught;
import "io/stdout" take Stdout, Stderr;
main() is int {
    Stdout().writeln("before");
    Stderr().writeln("lost");
    Stdout().writeln("never");
    0;
}
"#;
    let output = run_closed(source, Closed::Stderr);
    assert_eq!(output.status.signal(), None, "a signal ends the run: {:?}", output.status);
    assert_eq!(output.status.code(), Some(1), "stdout: {}", text(&output.stdout));
    assert_eq!(text(&output.stdout), "before\n");
}

#[test]
fn a_flush_to_a_closed_stdout_is_a_native_failure_the_program_catches() {
    let source = r#"module epipe_stdout;
import "io/stdout" take Stdout, Stderr;
main() is int {
    try {
        Stdout().writeln("lost");
        Stdout().flush();
    }
    catch failure is NativeFailure { Stderr().writeln(failure.domain(), " ", failure.code()); }
    0;
}
"#;
    let output = run_closed(source, Closed::Stdout);
    assert_eq!(output.status.signal(), None, "a signal ends the run: {:?}", output.status);
    let stderr = text(&output.stderr);
    assert!(stderr.starts_with("core.stdio broken_pipe\n"), "stderr: {stderr}");
    assert!(!stderr.contains("panicked"), "stderr: {stderr}");
}
