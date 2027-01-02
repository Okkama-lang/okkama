//! `okkama debug --listen` and `--attach` (#1877): debuggers come to a program that runs, leave it, and it goes on.
#![cfg(unix)]
mod editor;
mod tree;

use editor::{Editor, LIMIT};
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use serde_json::{Value, json};
use std::fs::Permissions;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// What a test keeps to itself: its files, and the directory of the sockets. The path of a socket is short.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("oa{}{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn okkama(&self) -> Command {
        let mut okkama = tree::okkama();
        okkama.env("XDG_RUNTIME_DIR", &self.0).env("TMPDIR", &self.0).current_dir(&self.0);
        okkama
    }

    /// A program that runs, and says on its standard error that it can be debugged.
    fn listens(&self, args: &[&str]) -> Program {
        let mut child = self.okkama().args(["debug", "--listen"]).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let (output, errors) = (lines(child.stdout.take().unwrap()), lines(child.stderr.take().unwrap()));
        let program = Program { input: child.stdin.take(), output, errors, child };
        let (number, what) = (program.number(), if args.contains(&"--wait") { "waits for a debugger" } else { "can be debugged" });
        assert_eq!(program.errors.recv_timeout(LIMIT).unwrap(), format!("okkama debug: process {number} {what}: okkama debug --attach {number}"));
        program
    }

    fn editor(&self) -> Editor {
        Editor::of(self.okkama())
    }

    /// An editor that is attached and may set breakpoints.
    fn attached(&self, arguments: Value) -> Editor {
        let mut editor = self.editor();
        editor.ask("attach", arguments);
        editor.event("initialized");
        editor
    }

    /// What `okkama debug ARGS` writes when `commands` are typed, and its status.
    fn debug(&self, args: &[&str], commands: &str) -> (String, i32) {
        let mut child = self.okkama().arg("debug").args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let _ = child.stdin.take().unwrap().write_all(commands.as_bytes());
        let output = child.wait_with_output().unwrap();
        (String::from_utf8([output.stdout, output.stderr].concat()).unwrap(), output.status.code().unwrap())
    }

    fn sockets(&self) -> PathBuf {
        self.0.join("okkama-debug")
    }

    /// A connection as anybody may open it, after the line that the program says.
    fn connected(&self, program: &Program) -> (UnixStream, Value) {
        let mut stream = UnixStream::connect(self.sockets().join(format!("{}.sock", program.number()))).unwrap();
        stream.set_read_timeout(Some(LIMIT)).unwrap();
        let mut line = Vec::new();
        while !line.ends_with(b"\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            line.extend(byte);
        }
        (stream, serde_json::from_slice(&line).unwrap())
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn lines(stream: impl Read + Send + 'static) -> Receiver<String> {
    let (sender, lines) = channel();
    std::thread::spawn(move || BufReader::new(stream).lines().map_while(Result::ok).all(|line| sender.send(line).is_ok()));
    lines
}

struct Program {
    child: Child,
    input: Option<ChildStdin>,
    output: Receiver<String>,
    errors: Receiver<String>,
}

impl Program {
    fn number(&self) -> u32 {
        self.child.id()
    }

    fn write(&mut self, line: &str) {
        self.input.as_mut().unwrap().write_all(format!("{line}\n").as_bytes()).unwrap();
    }

    #[track_caller]
    fn says(&self, line: &str) {
        assert_eq!(self.output.recv_timeout(LIMIT).unwrap(), line);
    }

    #[track_caller]
    fn echoes(&mut self, word: &str) {
        self.write(word);
        self.says(&format!("{word} {}", word.len()));
    }

    /// It ends by itself with `code`, and leaves no socket.
    #[track_caller]
    fn ends(&mut self, place: &Place, code: i32) {
        let begun = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            assert!(begun.elapsed() < LIMIT, "the program does not end");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(self.child.wait().unwrap().code(), Some(code));
        assert!(!place.sockets().join(format!("{}.sock", self.number())).exists());
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// It answers each line of its input.
const ECHO: &str = "module main;
import \"io/stdin\" take Stdin;
import \"io/stdout\" take Stdout;
main() is int {
    for Stdin() -> line {
        let length = line.length();
        Stdout().writeln(`{line} {length}`);
    }
    7;
}
";

#[test]
fn debuggers_come_and_go() {
    let place = Place::new("go");
    let file = place.file("echo.ok", ECHO);
    let mut program = place.listens(&["echo.ok"]);
    program.echoes("alone");

    let mut editor = place.attached(json!({ "process": program.number() }));
    assert_eq!(editor.breakpoints(&file, &[7]), [Ok(7)]);
    editor.start();
    program.write("first");
    editor.stop("breakpoint");
    assert_eq!(editor.stack(), ["main echo.ok:7:9"]);
    assert_eq!(editor.watch("length + 1"), Ok("6".to_string()));
    editor.go("continue");
    program.says("first 5");
    // One that leaves a stopped program lets it go, and takes its breakpoints away.
    program.write("second");
    editor.stop("breakpoint");
    // What it has passed since the debugger came is remembered, and who leaves while looking back leaves the program where it stands.
    editor.go("stepBack");
    assert_eq!(editor.event("stopped")["description"], "Looking back");
    assert_eq!(editor.stack(), ["main echo.ok:6:9"]);
    editor.go("reverseContinue");
    editor.event("stopped");
    editor.leaves();
    program.says("second 6");
    program.echoes("alone");

    // The next comes at once, and finds nothing of the one before. The process may be a text, as an editor's input is.
    let mut editor = place.attached(json!({ "process": program.number().to_string() }));
    editor.start();
    program.echoes("third");
    editor.breakpoints(&file, &[6]);
    program.write("fourth");
    editor.stop("breakpoint");
    // One that is killed is one that leaves.
    drop(editor);
    program.says("fourth 6");

    // The only program needs no number.
    let mut editor = place.attached(json!({}));
    editor.start();
    program.echoes("fifth");
    program.input = None;
    editor.exits(7);
    // What the program writes is in its own terminal.
    assert_eq!(editor.output, Default::default());
    program.ends(&place, 7);
}

#[test]
fn there_is_one_debugger_at_a_time() {
    let place = Place::new("one");
    place.file("echo.ok", ECHO);
    let mut program = place.listens(&["echo.ok"]);
    let mut first = place.attached(json!({}));
    first.start();
    let mut second = place.editor();
    assert_eq!(second.tries("attach", json!({})), Err("Another debugger is attached to this program.".to_string()));
    second.event("terminated");
    second.leaves();
    // It is still the first one's.
    first.ask("threads", json!({}));
    program.echoes("on");
    first.leaves();
    for _ in 0..5 {
        let mut next = place.attached(json!({}));
        next.start();
        next.leaves();
    }
    program.input = None;
    program.ends(&place, 7);
}

#[test]
fn a_program_is_found_by_its_process() {
    let place = Place::new("find");
    let (one, two) = (place.file("one.ok", ECHO), place.file("two.ok", ECHO));
    assert_eq!(place.debug(&["--list"], ""), (String::new(), 0));
    let mut editor = place.editor();
    assert!(editor.tries("attach", json!({})).unwrap_err().contains("No program of yours"));
    let (mut first, mut second) = (place.listens(&["one.ok"]), place.listens(&["two.ok"]));
    let mut both = [(first.number(), &one), (second.number(), &two)];
    both.sort();
    let named = both.map(|(number, path)| format!("{number} {}", path.display()));
    assert_eq!(place.debug(&["--list"], ""), (format!("{}\n{}\n", named[0], named[1]), 0));
    assert!(editor.tries("attach", json!({})).unwrap_err().ends_with(&format!("name the process of one: {}", named.join(", "))));
    assert!(editor.tries("attach", json!({ "process": std::process::id() })).unwrap_err().contains("No process"));
    editor.ask("attach", json!({ "process": second.number() }));
    editor.event("initialized");
    editor.start();
    second.input = None;
    editor.exits(7);
    second.ends(&place, 7);

    // One that was killed has left its socket. Who looks at the directory removes it.
    let socket = place.sockets().join(format!("{}.sock", first.number()));
    first.child.kill().unwrap();
    first.child.wait().unwrap();
    assert!(socket.exists());
    assert_eq!(place.debug(&["--list"], ""), (String::new(), 0));
    assert!(!socket.exists());
}

#[test]
fn a_program_waits_for_its_debugger() {
    let place = Place::new("wait");
    let file = place.file("echo.ok", ECHO);
    let mut program = place.listens(&["--wait", "echo.ok"]);
    program.write("early");
    // Who only looks does not start it.
    assert_eq!(place.debug(&["--list"], "").0, format!("{} {}\n", program.number(), file.display()));
    assert!(program.output.recv_timeout(Duration::from_millis(200)).is_err());
    let mut editor = place.attached(json!({ "stopOnAttach": true }));
    editor.breakpoints(&file, &[7]);
    editor.start();
    editor.stop("entry");
    assert_eq!(editor.stack(), ["main echo.ok:5:5"]);
    editor.go("continue");
    editor.stop("breakpoint");
    editor.leaves();
    program.says("early 5");
    program.input = None;
    program.ends(&place, 7);
}

const LOOP: &str = "module main;
main() is int {
    let numbers = [1..=10000];
    for numbers -> n {
        for numbers -> m {
            for numbers -> k {
                let all = n + m + k;
            }
        }
    }
    0;
}
";

#[test]
fn a_program_that_runs_is_stopped_and_ended() {
    for way in ["terminate", "disconnect"] {
        let place = Place::new(&way[..3]);
        place.file("loop.ok", LOOP);
        let mut program = place.listens(&["loop.ok"]);
        let mut editor = place.attached(json!({ "stopOnAttach": true }));
        editor.start();
        editor.stop("pause");
        editor.go("next");
        editor.stop("step");
        editor.go("continue");
        editor.ask(way, json!({ "terminateDebuggee": true }));
        if way == "terminate" {
            editor.event("exited");
            editor.event("terminated");
            editor.leaves();
        } else {
            assert!(editor.ended().success());
        }
        program.ends(&place, 130);
    }
}

#[test]
fn a_step_that_was_not_finished_is_forgotten() {
    let place = Place::new("step");
    let file = place.file("echo.ok", ECHO);
    let mut program = place.listens(&["--wait", "echo.ok"]);
    let mut editor = place.attached(json!({}));
    editor.breakpoints(&file, &[7]);
    editor.start();
    program.write("a");
    editor.stop("breakpoint");
    // The step waits for the next line, and that comes when there is no debugger.
    editor.go("next");
    program.says("a 1");
    editor.leaves();
    program.echoes("b");

    // Nor is it the next debugger's.
    let mut editor = place.attached(json!({}));
    editor.breakpoints(&file, &[7]);
    editor.start();
    program.write("c");
    editor.stop("breakpoint");
    editor.go("next");
    program.says("c 1");
    editor.leaves();
    let mut editor = place.attached(json!({}));
    editor.start();
    program.echoes("d");
    // Nor a pause that the program has not heard.
    editor.ask("pause", json!({ "threadId": 1 }));
    editor.leaves();
    let mut editor = place.attached(json!({}));
    editor.start();
    program.echoes("e");
    assert_eq!(editor.threads().len(), 1);
    assert!(editor.events.is_empty(), "{:?}", editor.events);
    drop(editor);
    program.input = None;
    program.ends(&place, 7);
}

const FAILS: &str = "module main;
import \"io/stdin\" take Stdin;
enum Bad is Error = (empty);
main() is int {
    let line = Stdin().line();
    throw Bad.empty;
}
";

#[test]
fn an_error_stops_it_when_there_is_a_debugger() {
    let place = Place::new("err");
    place.file("fails.ok", FAILS);
    let plain = place.okkama().args(["run", "fails.ok"]).stdin(Stdio::null()).output().unwrap();
    let report = String::from_utf8(plain.stderr).unwrap();
    let ends = |mut program: Program| {
        program.ends(&place, plain.status.code().unwrap());
        assert_eq!(program.errors.iter().map(|line| line + "\n").collect::<String>(), report);
    };
    let mut alone = place.listens(&["fails.ok"]);
    alone.write("");
    ends(alone);
    let mut program = place.listens(&["fails.ok"]);
    let mut editor = place.attached(json!({}));
    editor.start();
    program.write("");
    assert_eq!(editor.event("stopped")["reason"], "exception");
    editor.leaves();
    ends(program);
}

/// An interrupt is the program's, with a debugger and without.
#[test]
fn an_interrupt_ends_it() {
    let place = Place::new("int");
    place.file("loop.ok", LOOP);
    for stopped in [false, true] {
        let mut program = place.listens(&["--wait", "loop.ok"]);
        let mut editor = place.attached(json!({ "stopOnAttach": stopped }));
        editor.start();
        if stopped {
            editor.stop("entry");
        }
        kill(Pid::from_raw(program.number() as i32), Signal::SIGINT).unwrap();
        let begun = Instant::now();
        while program.child.try_wait().unwrap().is_none() {
            assert!(begun.elapsed() < LIMIT, "the program does not end");
            std::thread::sleep(Duration::from_millis(5));
        }
        editor.event("terminated");
        editor.leaves();
        assert_eq!(place.debug(&["--list"], ""), (String::new(), 0));
    }
}

/// Whatever comes to the socket, the program goes on, and a debugger can attach.
#[test]
fn what_is_no_debugger_changes_nothing() {
    let place = Place::new("bad");
    let file = place.file("echo.ok", ECHO);
    let mut program = place.listens(&["echo.ok"]);
    let (silent, said) = place.connected(&program);
    assert_eq!(said["process"], program.number());
    assert_eq!(said["program"], file.to_str().unwrap());
    for bytes in [&b"GET / HTTP/1.1\r\n\r\n"[..], b"Content-Length: 99999999999\r\n\r\n", b"Content-Length: 3\r\n\r\n{]}", b"\xff\xfe\0\0", b""] {
        let (mut stream, _) = place.connected(&program);
        stream.write_all(bytes).unwrap();
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        let mut rest = Vec::new();
        // It may be cut while bytes that nobody read are in it.
        let _ = stream.read_to_end(&mut rest);
        assert_eq!(rest, b"", "{bytes:?}");
    }
    // What only looks like a socket of a program is no socket, and stays.
    let other = place.sockets().join("1.sock");
    std::fs::write(&other, "").unwrap();
    assert_eq!(place.debug(&["--list"], "").0, format!("{} {}\n", program.number(), file.display()));
    assert!(other.exists());
    // A client that says nonsense later has left.
    let (mut stream, _) = place.connected(&program);
    let first = json!({ "seq": 1, "type": "request", "command": "attach", "arguments": {} }).to_string();
    stream.write_all(format!("Content-Length: {}\r\n\r\n{first}nonsense\r\n\r\n", first.len()).as_bytes()).unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    assert!(answer.contains("initialized"), "{answer}");
    program.echoes("on");
    let mut editor = place.attached(json!({}));
    editor.start();
    program.input = None;
    editor.exits(7);
    program.ends(&place, 7);
    drop(silent);
}

const MANY: &str = "module main;
main() is int {
    for [1..=10000] -> n {
        let twice = n * 2;
    }
    0;
}
";

/// A client that does not read is let go: the program does not wait for it for ever.
#[test]
fn a_debugger_that_does_not_read_is_left() {
    let place = Place::new("slow");
    let file = place.file("many.ok", MANY);
    let mut program = place.listens(&["--wait", "many.ok"]);
    let (mut stream, _) = place.connected(&program);
    let asked = [
        ("attach", json!({})),
        ("setBreakpoints", json!({ "source": { "path": file }, "breakpoints": [{ "line": 4, "logMessage": "n is {n}" }] })),
        ("configurationDone", json!({})),
    ];
    for (number, (command, arguments)) in asked.into_iter().enumerate() {
        let body = json!({ "seq": number + 1, "type": "request", "command": command, "arguments": arguments }).to_string();
        stream.write_all(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
    }
    program.ends(&place, 0);
    drop(stream);
}

#[test]
fn only_a_directory_of_its_own_is_used() {
    let place = Place::new("own");
    place.file("echo.ok", ECHO);
    std::fs::create_dir(place.sockets()).unwrap();
    std::fs::set_permissions(place.sockets(), Permissions::from_mode(0o755)).unwrap();
    // The other place is taken.
    let program = place.listens(&["echo.ok"]);
    let other = std::fs::read_dir(&place.0).unwrap().map(|entry| entry.unwrap().path()).find(|path| {
        path.file_name().unwrap().to_str().unwrap().starts_with("okkama-debug-")
    }).unwrap();
    assert_eq!(std::fs::metadata(&other).unwrap().permissions().mode() & 0o777, 0o700);
    assert!(place.debug(&["--list"], "").0.starts_with(&program.number().to_string()));
    drop(program);
    std::fs::set_permissions(&other, Permissions::from_mode(0o770)).unwrap();
    let (said, code) = place.debug(&["--listen", "echo.ok"], "");
    assert!(said.starts_with("okkama debug: no debugger could attach: ") && said.ends_with("its mode must be 700\n"), "{said}");
    assert_ne!(code, 0);
}

/// The lines of a program are those it was built from, and who looks at a newer file is told so.
#[test]
fn a_file_that_has_changed_is_named() {
    let place = Place::new("new");
    let file = place.file("echo.ok", ECHO);
    let mut program = place.listens(&["echo.ok"]);
    let mut editor = place.attached(json!({}));
    editor.breakpoints(&file, &[7]);
    assert_eq!(editor.output("console"), "");
    place.file("echo.ok", &ECHO.replace("main() is", "\n\nmain() is"));
    editor.breakpoints(&file, &[7]);
    editor.breakpoints(&file, &[6, 7]);
    let told = "echo.ok has changed since the program was built: the program stops by the lines it had.\n";
    assert_eq!(editor.output("console"), told);
    editor.leaves();
    let editor = place.attached(json!({}));
    assert_eq!(editor.output("console"), told);
    drop(editor);
    program.input = None;
    program.ends(&place, 7);
}

#[test]
fn a_terminal_attaches() {
    let place = Place::new("term");
    place.file("echo.ok", ECHO);
    let mut program = place.listens(&["--wait", "echo.ok"]);
    program.write("word");
    let number = program.number().to_string();
    let (said, code) = place.debug(&["--attach", &number], "b 7\nrun\nc\np line\nq\n");
    assert_eq!((said.as_str(), code), ("\
main, echo.ok:5
    5 >     for Stdin() -> line {
Breakpoint 1 echo.ok:7
Only a program that the debugger has started can be started again.
Breakpoint 1
main, echo.ok:7
    7 >         Stdout().writeln(`{line} {length}`);
\"word\"
The program goes on without the debugger.
", 0));
    program.says("word 4");
    program.echoes("on");
    program.input = None;
    program.ends(&place, 7);

    let mut program = place.listens(&["--wait", "echo.ok"]);
    program.input = None;
    let (said, code) = place.debug(&["--attach"], "c\n");
    assert!(said.ends_with("The program has ended with 7.\n"), "{said}");
    assert_eq!(code, 7);
    program.ends(&place, 7);

    for (args, why) in [
        (&["--attach"][..], "No program of yours"),
        (&["--attach", "1"], "No process 1"),
        (&["--attach", "x"], "--attach takes the number"),
        (&["--list", "x"], "--list takes nothing"),
        (&["--wait", "echo.ok"], "--wait goes with --listen"),
        (&["--listen"], ""),
    ] {
        let (said, code) = place.debug(args, "");
        assert!(said.contains(why) && code != 0, "{args:?}: {said}");
    }
}

#[test]
fn what_does_not_compile_does_not_listen() {
    let place = Place::new("no");
    place.file("wrong.ok", "module wrong;\nmain() is int { nothing; }\n");
    let (said, code) = place.debug(&["--listen", "wrong.ok"], "");
    assert!(said.contains("wrong.ok:2"), "{said}");
    assert_ne!(code, 0);
    assert!(!Path::new(&place.sockets()).exists());
}
