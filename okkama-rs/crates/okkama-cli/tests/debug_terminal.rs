//! `okkama debug FILE` (#1875): the debugger in a terminal. The commands come from a pipe here; `terminal/interrupt.py` types them in
//! a pseudo-terminal and interrupts the program.
#![cfg(unix)]
mod tree;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("debug-terminal-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn with(name: &str, file: &str, text: &str) -> Self {
        let folder = Self::new(name);
        folder.file(file, text);
        folder
    }

    fn file(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// What the debugger writes to its two streams when `commands` are typed, and its status.
    fn debug(&self, args: &[&str], commands: &[&str]) -> (String, String, i32) {
        let mut child = tree::okkama().arg("debug").args(args).current_dir(&self.0)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let typed: String = commands.iter().map(|command| format!("{command}\n")).collect();
        // A debugger that has ended reads no more.
        let _ = child.stdin.take().unwrap().write_all(typed.as_bytes());
        let output = child.wait_with_output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        (text(&output.stdout), text(&output.stderr), output.status.code().unwrap())
    }

    /// It writes `expected`, nothing to its standard error, and ends with `code`.
    #[track_caller]
    fn says(&self, args: &[&str], commands: &[&str], code: i32, expected: &str) {
        let (out, err, status) = self.debug(args, commands);
        assert_eq!(out, expected);
        assert_eq!((err.as_str(), status), ("", code));
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const COUNTS: &str = "module main;
import \"io/stdout\" take Stdout;
object Counter {
    has count is int;
    Counter(:count);
    up(by is int) is Counter {
        let more = self.count + by;
        Counter(count: more);
    }
}
main() is int {
    for [1..=3] -> n {
        let counter = Counter(count: n).up(n);
        Stdout().writeln(`n {n}`);
    }
    Stdout().write(\"no end\");
    3;
}
";

#[test]
fn a_program_is_stepped_back_through() {
    let folder = Folder::with("back", "counts.ok", COUNTS);
    let commands = ["b 14", "c", "c", "back", "", "vars", "rewind", "s", "s", "s", "z", "c", "c", "q"];
    folder.says(&["counts.ok"], &commands, 0, "\
main, counts.ok:12
   12 >     for [1..=3] -> n {
Breakpoint 1 counts.ok:14
Breakpoint 1
main, counts.ok:14
   14 >         Stdout().writeln(`n {n}`);
n 1
Breakpoint 1
main, counts.ok:14
   14 >         Stdout().writeln(`n {n}`);
Looking back.
main, counts.ok:13
   13 >         let counter = Counter(count: n).up(n);
Looking back.
main, counts.ok:14
   14 >         Stdout().writeln(`n {n}`);
n is int = 1
counter is Counter = Counter { count: 2 }
Looking back: nothing before this is remembered.
main, counts.ok:12
   12 >     for [1..=3] -> n {
Looking back.
main, counts.ok:13
   13 >         let counter = Counter(count: n).up(n);
Looking back.
Counter.new, counts.ok:5
    5 >     Counter(:count);
Looking back.
Counter.up, counts.ok:7
    7 >         let more = self.count + by;
Looking back: nothing before this is remembered.
main, counts.ok:12
   12 >     for [1..=3] -> n {
Looking back.
Breakpoint 1
main, counts.ok:14
   14 >         Stdout().writeln(`n {n}`);
Breakpoint 1
main, counts.ok:14
   14 >         Stdout().writeln(`n {n}`);
");
    let (out, _, code) = folder.debug(&["--history", "0", "counts.ok"], &["back", "c"]);
    assert!(out.contains("remember nothing") && code == 3, "{out}");
    assert!(folder.debug(&["--history", "few", "counts.ok"], &[]).1.contains("--history needs a number"));
}

#[test]
fn a_program_is_stepped_through() {
    let folder = Folder::with("steps", "counts.ok", COUNTS);
    // An empty line repeats a step, and no other command.
    let commands = ["next", "", "where", "", "n", "step", "where", "vars", "frame 1", "v", "l", "f 0", "l 2", "l 99", "l x", "out", "q"];
    folder.says(&["counts.ok"], &commands, 0, "\
main, counts.ok:12
   12 >     for [1..=3] -> n {
main, counts.ok:13
   13 >         let counter = Counter(count: n).up(n);
main, counts.ok:14
   14 >         Stdout().writeln(`n {n}`);
> 0 main  counts.ok:14
n 1
main, counts.ok:13
   13 >         let counter = Counter(count: n).up(n);
Counter.new, counts.ok:5
    5 >     Counter(:count);
> 0 Counter.new  counts.ok:5
  1 main  counts.ok:13
self is Counter = Counter { count: 2 }
count is int = 2
main, counts.ok:13
   13 >         let counter = Counter(count: n).up(n);
n is int = 2
    8            Counter(count: more);
    9        }
   10    }
   11    main() is int {
   12        for [1..=3] -> n {
   13  >         let counter = Counter(count: n).up(n);
   14            Stdout().writeln(`n {n}`);
   15        }
   16        Stdout().write(\"no end\");
   17        3;
   18    }
Counter.new, counts.ok:5
    5 >     Counter(:count);
    1    module main;
    2    import \"io/stdout\" take Stdout;
    3    object Counter {
    4        has count is int;
    5  >     Counter(:count);
    6        up(by is int) is Counter {
    7            let more = self.count + by;
counts.ok has 18 lines.
`x` is no line.
main, counts.ok:13
   13 >         let counter = Counter(count: n).up(n);
");
}

#[test]
fn a_breakpoint_has_what_it_waits_for() {
    let folder = Folder::with("breakpoints", "counts.ok", COUNTS);
    let commands = ["b", "b 14 if n > 2", "break counts.ok:14 hits 2 log n is {n}", "b Counter.up hits 2", "b", "c", "p by * 2", "l", "d 3", "d 3", "b", "c", "p counter", "x counter", "x n", "c"];
    folder.says(&["counts.ok"], &commands, 3, "\
main, counts.ok:12
   12 >     for [1..=3] -> n {
There are no breakpoints.
Breakpoint 1 counts.ok:14 if n > 2
Breakpoint 2 counts.ok:14 hits 2 log n is {n}
Breakpoint 3 Counter.up hits 2
1 counts.ok:14 if n > 2
2 counts.ok:14 hits 2 log n is {n}
3 Counter.up hits 2
n 1
Breakpoint 3
Counter.up, counts.ok:7
    7 >         let more = self.count + by;
4
    2    import \"io/stdout\" take Stdout;
    3    object Counter {
    4        has count is int;
    5        Counter(:count);
    6        up(by is int) is Counter {
    7  >         let more = self.count + by;
    8            Counter(count: more);
    9        }
   10    }
   11    main() is int {
   12        for [1..=3] -> n {
Name a breakpoint by its number: `break` lists them.
1 counts.ok:14 if n > 2
2 counts.ok:14 hits 2 log n is {n}
n is 2
n 2
Breakpoint 1
main, counts.ok:14
   14 >         Stdout().writeln(`n {n}`);
Counter { count: 6 }
count is int = 6
3 has no parts.
n 3
no end
The program has ended with 3.
");
}

/// A program is started again with its breakpoints, also after it has ended and after one was set in between.
#[test]
fn a_program_runs_again() {
    let folder = Folder::with("again", "counts.ok", COUNTS);
    let commands = ["b 13", "c", "run", "c", "d 1", "c", "where", "p 1", "c", "b Counter.up", "r", "c", "q"];
    folder.says(&["counts.ok"], &commands, 0, "\
main, counts.ok:12
   12 >     for [1..=3] -> n {
Breakpoint 1 counts.ok:13
Breakpoint 1
main, counts.ok:13
   13 >         let counter = Counter(count: n).up(n);
main, counts.ok:12
   12 >     for [1..=3] -> n {
Breakpoint 1
main, counts.ok:13
   13 >         let counter = Counter(count: n).up(n);
n 1
n 2
n 3
no end
The program has ended with 3.
The program does not run: `run` starts it.
The program does not run: `run` starts it.
The program does not run: `run` starts it.
2 Counter.up
main, counts.ok:12
   12 >     for [1..=3] -> n {
Breakpoint 2
Counter.up, counts.ok:7
    7 >         let more = self.count + by;
");
}

const CATCHES: &str = "module main;
enum Small is Error = (low(by is int));
enum Large is Error = (high);
object Work {
    Work();
    low() is int { throw Small.low(1); }
    high() is int { throw Large.high; }
}
main() is int {
    let a = try? Work().low();
    let b = try? Work().high();
    Work().low();
}
";

#[test]
fn errors_stop_it() {
    let folder = Folder::with("errors", "catches.ok", CATCHES);
    let (out, err, code) = folder.debug(&["catches.ok"], &["c", "v", "c"]);
    assert_eq!((out.as_str(), code), ("\
main, catches.ok:10
   10 >     let a = try? Work().low();
Ended with an error: Small.low(1)
Work.low, catches.ok:6
    6 >     low() is int { throw Small.low(1); }
No action is in progress here, so nothing has a value.
The program has ended with 1.
", 1));
    assert!(err.contains("Small.low(1)") && err.contains("catches.ok:6"), "{err}");

    // A wrong type changes nothing, and what was asked holds in the next run.
    let (out, _, code) = folder.debug(&["catches.ok"], &["errors all Large", "errors all Larg", "errors some", "c", "v", "r", "c", "errors none", "c"]);
    assert_eq!((out.as_str(), code), ("\
main, catches.ok:10
   10 >     let a = try? Work().low();
The program has no error type `Larg`.
Write `errors all`, `errors uncaught` or `errors none`, and after the first two the types they are for: `errors all Missing, NativeFailure`, or `!Missing` for all others.
An error arose: Large.high
Work.high, catches.ok:7
    7 >     high() is int { throw Large.high; }
self is Work = Work {}
main, catches.ok:10
   10 >     let a = try? Work().low();
An error arose: Large.high
Work.high, catches.ok:7
    7 >     high() is int { throw Large.high; }
The program has ended with 1.
", 1));
}

#[test]
fn what_cannot_be_done_is_said() {
    let folder = Folder::with("wrong", "counts.ok", COUNTS);
    let commands = ["fly", "b 99", "b none.ok:3", "b Nope", "b 13 if n >", "b 13 hits x", "b", "d", "p nope", "p 1 +", "x", "f 1", "out", "v"];
    folder.says(&["counts.ok"], &commands, 3, "\
main, counts.ok:12
   12 >     for [1..=3] -> n {
There is no command `fly`: `help` lists them.
There is no statement here to stop at.
none.ok: No such file or directory (os error 2)
The program has no action `Nope`, or never calls it. An action is named as in the stack: main, Order.total, Order.new.
`n >` is no expression: Expect expression.
`x` is no hit count: write `5`, or `>= 5`, `> 5`, `<= 5`, `< 5`, or `% 5` for each fifth.
There are no breakpoints.
Name a breakpoint by its number: `break` lists them.
There is no `nope` here.
`1 +` is no expression: Expect expression.
Write what to show after it: `print order.total`.
The stack has the actions 0 to 0.
n 1
n 2
n 3
no end
The program has ended with 3.
The program does not run: `run` starts it.
");
}

/// A program that does not compile has its report, as `okkama run` writes it; what is no program is a wrong command line or a failure.
#[test]
fn a_program_that_does_not_start() {
    let folder = Folder::with("start", "wrong.ok", "module wrong;\nmain() is int { nothing; }\n");
    let ran = tree::okkama().args(["run", "wrong.ok"]).current_dir(&folder.0).output().unwrap();
    let (out, err, code) = folder.debug(&["wrong.ok"], &["c"]);
    assert_eq!((out.as_str(), err.as_str(), code), ("The program cannot be debugged.\n", &*String::from_utf8_lossy(&ran.stderr), 1));
    let (_, err, code) = folder.debug(&["none.ok"], &[]);
    assert!(err.contains("none.ok") && code == 1, "{err}");
    for (arguments, why) in [(&["--fast", "wrong.ok"][..], "--fast"), (&["--input"], "--input"), (&["--filter", "a", "wrong.ok"], "tests"), (&["--project"], "--project"), (&["--tests"], "name")] {
        let (out, err, code) = folder.debug(arguments, &[]);
        assert!(out.is_empty() && err.contains(why) && code == 2, "{arguments:?} {err}");
    }
    // One that is mended starts.
    folder.file("right.ok", "module right;\nmain() is int { 5; }\n");
    folder.says(&["right.ok"], &[], 0, "main, right.ok:2\n    2 > main() is int { 5; }\n");
}

const ASKS: &str = "module main;
import \"cli/arguments\" take ProcessArguments;
import \"io/stdin\" take Stdin;
import \"io/stdout\" take Stdout;
main() is int {
    Stdout().writeln(`{ProcessArguments().strings().join(\",\")}|{Stdin().text()}|`);
    0;
}
";

/// The commands are not the input of the program: that is a file, or nothing.
#[test]
fn a_program_has_its_own_input_and_arguments() {
    let folder = Folder::with("input", "asks.ok", ASKS);
    folder.file("typed.txt", "typed");
    for (arguments, line) in [(&["asks.ok"][..], "||"), (&["--input", "typed.txt", "asks.ok", "one", "--two"], "one,--two|typed|"), (&["asks.ok", "--", "-t", "x.ok"], "-t,x.ok||")] {
        let (out, err, code) = folder.debug(arguments, &["c", "p 1"]);
        assert!(out.contains(&format!("\n{line}\nThe program has ended with 0.\n")) && err.is_empty() && code == 0, "{out}{err}");
    }
}

const TESTS: &str = "module main;
main() is int { 0; }
test \"first\" {
    let one = 1;
    test.is(one, 1);
}
test \"second\" {
    let two = 2;
    test.is(two, 3);
}
";

#[test]
fn the_tests_of_a_file_are_debugged() {
    let folder = Folder::with("tests", "main.ok", TESTS);
    let (out, err, code) = folder.debug(&["-t", "--filter", "sec", "main.ok"], &["b 9", "c", "v", "c", "c"]);
    assert!(code == 1 && !out.contains("first"), "{out}{err}");
    assert!(out.contains("Breakpoint 1\ntest \"second\", main.ok:9\n    9 >     test.is(two, 3);\ntwo is int = 2\n"), "{out}{err}");
}

/// The files of a project are named from its directory too.
#[test]
fn a_project_is_debugged() {
    let folder = Folder::with("project", "shop/blade.toml", "[module]\nname = \"shop\"\n\n[apps.web]\nargs = [\"one\"]\n\n[apps.cli]\n");
    folder.file("shop/src/cli.ok", "module cli;\nmain() is int { 0; }\n");
    folder.file("shop/src/money.ok", "module src/money;\nobject Price {\n    has cents is int;\n    Price(:cents);\n    twice() is int {\n        cents * 2;\n    }\n}\n");
    folder.file("shop/src/web.ok", "module web;\nimport \"src/money\" take Price;\nmain() is int {\n    Price(cents: 4).twice();\n}\n");
    folder.says(&["--project", "shop", "--app", "web"], &["b src/money.ok:6", "b shop/src/web.ok:4", "c", "w", "c"], 8, "\
main, shop/src/web.ok:4
    4 >     Price(cents: 4).twice();
Breakpoint 1 shop/src/money.ok:6
Breakpoint 2 shop/src/web.ok:4
Breakpoint 1
Price.twice, shop/src/money.ok:6
    6 >         cents * 2;
> 0 Price.twice  shop/src/money.ok:6
  1 main  shop/src/web.ok:4
The program has ended with 8.
");
    let (out, err, code) = folder.debug(&["--project", "shop"], &[]);
    assert!(err.contains("2 apps") && code == 1, "{out}{err}");
}

/// The commands that `help` names are those of `okkama help debug`.
#[test]
fn the_help_names_the_commands() {
    let folder = Folder::with("help", "counts.ok", COUNTS);
    let (out, _, _) = folder.debug(&["counts.ok"], &["help"]);
    let help = tree::okkama().args(["help", "debug"]).output().unwrap();
    let commands = out.splitn(3, '\n').nth(2).unwrap();
    assert!(commands.lines().count() > 10 && String::from_utf8_lossy(&help.stdout).contains(commands), "{commands}");
}

/// The tasks are listed, and the commands are about the one that is looked at.
#[test]
fn a_task_is_looked_at() {
    let folder = Folder::with("tasks", "tasks.ok", TASKS);
    folder.says(&["tasks.ok"], &["break 6", "continue", "tasks", "task 1", "vars", "task 2", "where", "next", "task 7", "task x"], 0, "\
main, tasks.ok:14
   14 >     let two = spawn Shop().total(2);
Breakpoint 1 tasks.ok:6
Breakpoint 1
task 2: Shop.price, tasks.ok:6
    6 >         base + 1;
  1 main
> 2 task 2: Shop.total
main, tasks.ok:14
   14 >     let two = spawn Shop().total(2);
No variable has a value here.
task 2: Shop.price, tasks.ok:6
    6 >         base + 1;
> 0 Shop.price  tasks.ok:6
  1 Shop.total  tasks.ok:9
task 2: Shop.total, tasks.ok:10
   10 >         first + 1;
The program has no such task.
Name a task by its number: `tasks` lists them.
");
}

/// Ctrl-C pauses a program that waits, and ends one that cannot be paused; at the prompt it is for the line.
#[test]
fn an_interrupt_is_for_the_program() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("skipped: no python3");
        return;
    }
    let folder = Folder::with("interrupt", "waits.ok", WAITS);
    let pipe = folder.0.join("pipe");
    nix::unistd::mkfifo(&pipe, nix::sys::stat::Mode::S_IRWXU).unwrap();
    folder.file("blocked.ok", &BLOCKED.replace("PIPE", pipe.to_str().unwrap()));
    let driver = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/terminal/interrupt.py");
    let output = Command::new("python3").arg(driver).arg(tree::OKKAMA).current_dir(&folder.0)
        .env("OKKAMA_STDLIB_DIR", tree::std_dir()).env("HOME", &folder.0).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// A debugger that waits for a command from a pipe ends.
#[test]
fn an_interrupt_ends_a_debugger_without_a_terminal() {
    let folder = Folder::with("killed", "counts.ok", COUNTS);
    let mut child = tree::okkama().args(["debug", "counts.ok"]).current_dir(&folder.0).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    // The program has stopped when its line is shown.
    let shown = BufReader::new(child.stdout.as_mut().unwrap()).lines().nth(1).unwrap().unwrap();
    assert!(shown.contains("for"), "{shown}");
    let pid = nix::unistd::Pid::from_raw(child.id() as i32);
    // `wait` closes the input it finds, and the end of the commands is an end of its own.
    let commands = child.stdin.take();
    nix::sys::signal::kill(pid, nix::sys::signal::Signal::SIGINT).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(130));
    drop(commands);
}

const TASKS: &str = "module main;
object Shop {
    Shop();
    async price(id is int) is int {
        let base = id * 10;
        base + 1;
    }
    async total(count is int) is int {
        let first = await self.price(count);
        first + 1;
    }
}
async main() is int {
    let two = spawn Shop().total(2);
    await two;
    0;
}
";

const WAITS: &str = "module main;
import \"io/stdout\" take Stdout;
import \"time\" take Duration, Hour, SystemClock;
async main() is int {
    Stdout().writeln(\"waits\");
    await SystemClock().wait(Duration(Hour));
    0;
}
";

const BLOCKED: &str = "module main;
import \"fs\" take File;
import \"io/stdout\" take Stdout;
main() is int {
    Stdout().writeln(\"blocked\");
    File(\"PIPE\").text().length();
}
";
