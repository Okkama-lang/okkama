//! Failures of tasks that nothing awaits any more (#1943, Bible 20.13): written to stderr while the program runs, and let go of.
mod tree;

use std::process::Output;

const SENDERS: &str = r#"module main;
import "io/stdout" take Stdout;
import "time" take Duration, Millisecond, SystemClock;
enum Gone is Error = (left(by is int));
object Sender {
    Sender();
    async sent(n is int) is int {
        let text = [1..=200];
        throw Gone.left(n) if text.size() > 1;
        n;
    }
    async other() is int {
        throw Gone.left(0);
    }
}
object Work {
    Work();
    // Garbage, so that the collector runs, and a pause, so that the scheduler has its turn.
    async done(turns is int) is int {
        for [1..=turns] -> n {
            let many = [1..=20000];
            await SystemClock().wait(Duration(1 * Millisecond)) if many.size() > n;
        }
        turns;
    }
}
"#;

fn run(name: &str, main: &str, options: &[&str], environment: &[(&str, &str)]) -> Output {
    let folder = std::env::temp_dir().join(format!("okkama-lost-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("main.ok");
    std::fs::write(&file, format!("{SENDERS}async main() is int {{\n{main}\n}}\n")).unwrap();
    let output = tree::okkama().arg("run").args(options).arg("main.ok").current_dir(&folder).envs(environment.iter().copied()).output().unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    output
}

fn error(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

const TOLD: &str = "A task failed and nothing awaits it:\n";

/// The first of a kind in full with its place, the others as a count, and the end is what it would be without all that.
#[test]
fn a_lost_failure_is_told_while_the_program_runs() {
    let output = run("told", r#"    for [1..=2000] -> n { spawn Sender().sent(n); }
    spawn Sender().other();
    await Work().done(100);
    Stdout().writeln("main ends");
    0;"#, &[], &[]);
    let error = error(&output);
    assert_eq!((output.status.code(), output.stdout.as_slice()), (Some(1), &b"main ends\n"[..]), "{error}");
    let (running, end) = error.rsplit_once("\nGone: Gone.left(1)\n").expect(&error);
    assert_eq!(running.matches(TOLD).count(), 2, "{error}");
    assert!(running.starts_with(&format!("{TOLD}Gone: Gone.left(1)\n --> main.ok:9:9\n")), "{error}");
    assert!(running.contains(&format!("{TOLD}Gone: Gone.left(0)\n  --> main.ok:13:9\n")), "{error}");
    let counted = running.lines().filter(|line| line.contains(" times so far: Gone: Gone.left(1)")).count();
    assert!((1..=3).contains(&counted), "{error}");
    assert!(end.starts_with(" --> main.ok:9:9\n"), "{error}");
}

/// Only the text with `OKKAMA_TRACE=off`, as for any failure.
#[test]
fn a_lost_failure_is_told_without_its_stack() {
    let output = run("plain", "    spawn Sender().other();\n    await Work().done(60);\n    0;", &[], &[("OKKAMA_TRACE", "off")]);
    assert_eq!(error(&output), format!("{TOLD}Gone: Gone.left(0)\nGone: Gone.left(0)\n"));
}

/// A program that holds the Future may still await it, or something that gets the failure with its own.
#[test]
fn a_failure_that_may_be_awaited_is_not_lost() {
    let caught = r#"    await Work().done(60);
    try { await held; } catch error is Gone { Stdout().writeln("caught"); }
    0;"#;
    for stress in ["0", "1"] {
        let turns = if stress == "1" { caught.replace("60", "3") } else { caught.to_string() };
        let output = run("held", &format!("    let held = spawn Sender().sent(1);\n{turns}"), &[], &[("SPARROW_CORE_GC_STRESS", stress)]);
        assert_eq!((output.status.code(), output.stdout.as_slice(), error(&output).as_str()), (Some(0), &b"caught\n"[..], ""));
    }
}

/// What the failed tasks held does not pile up: each has an array of its own, and together they need far more than there is.
#[test]
fn lost_tasks_are_let_go_of() {
    let output = run("memory", r#"    for [1..=300] -> round {
        for [1..=100] -> n { spawn Sender().sent(n); }
        await SystemClock().wait(Duration(1 * Millisecond)) if round > 0;
    }
    Stdout().writeln("main ends");
    0;"#, &["--max-memory", "16M"], &[]);
    assert_eq!((output.status.code(), output.stdout.as_slice()), (Some(1), &b"main ends\n"[..]), "{}", error(&output));
}
