//! #1664: a system that refuses the VM thread's whole stack (Linux with less RAM and swap than it) still runs
//! programs. `RLIMIT_DATA` refuses it as the heuristic overcommit does: it counts private writable memory.
#![cfg(target_os = "linux")]

mod tree;

use std::io::Write;
use std::process::{Command, Output, Stdio};

const DEEP: &str = "module deep;\nobject D { D(); go(n is int) is int { if n == 0 { 0; } else { 1 + self.go(n - 1); } } }\n\
                    main() is int { D().go(100000000); }\n";

/// `okkama ARGUMENTS` under a limit of `mib` MiB of private writable memory.
fn limited(mib: u64, arguments: &[&str], stdin: &str) -> Output {
    let mut child = Command::new("sh")
        .args(["-c", &format!("ulimit -d {} && exec \"$0\" \"$@\"", mib << 10), tree::OKKAMA])
        .args(arguments)
        .env("OKKAMA_STDLIB_DIR", tree::std_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A process that ended before reading closes the pipe.
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    child.wait_with_output().unwrap()
}

/// A file of this test's own holding `source`.
fn program(name: &str, source: &str) -> String {
    let path = std::env::temp_dir().join(format!("okkama-1664-{}-{name}.ok", std::process::id()));
    std::fs::write(&path, source).unwrap();
    path.to_str().unwrap().to_owned()
}

#[test]
fn a_program_runs_where_the_whole_stack_is_refused() {
    let output = limited(900, &["run", &program("seven", "module seven;\nmain() is int { 7; }\n")], "");
    assert_eq!(output.status.code(), Some(7), "{output:?}");
}

#[test]
fn deep_recursion_on_the_smaller_stack_is_a_failure_not_a_crash() {
    let output = limited(900, &["run", &program("deep", DEEP)], "");
    assert!(output.status.code().is_some(), "killed by a signal: {output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("Stack overflow"), "{output:?}");
}

#[test]
fn the_repl_survives_deep_recursion_on_the_smaller_stack() {
    let input = "object D { D(); go(n is int) is int { if n == 0 { 0; } else { 1 + self.go(n - 1); } } }\n\
                 D().go(100000000)\n20 + 1\n";
    let output = limited(900, &["repl"], input);
    assert!(String::from_utf8_lossy(&output.stderr).contains("Stack overflow"), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("21 (int)"), "{output:?}");
}
