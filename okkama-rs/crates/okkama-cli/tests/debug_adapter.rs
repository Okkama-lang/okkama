//! `okkama debug --dap` (#1870) as an editor uses it: the real binary, and the protocol on its standard streams.
#![cfg(unix)]
mod tree;

use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// No step of these tests needs as long, on any machine.
const LIMIT: Duration = Duration::from_secs(60);

struct Editor {
    child: Child,
    input: Option<ChildStdin>,
    messages: Receiver<Value>,
    sent: i64,
    /// The events that came while an answer was awaited.
    events: VecDeque<Value>,
    /// What the program has written, by stream.
    output: HashMap<String, String>,
    /// The task of the last stop.
    task: Value,
}

impl Editor {
    fn new() -> Self {
        let mut child = tree::okkama().args(["debug", "--dap"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let (sender, messages) = channel();
        std::thread::spawn(move || {
            let mut header = String::new();
            while output.read_line(&mut header).unwrap() != 0 {
                let length = header.strip_prefix("Content-Length: ").unwrap_or_else(|| panic!("{header:?}")).trim().parse().unwrap();
                header.clear();
                output.read_line(&mut header).unwrap();
                assert_eq!(header, "\r\n");
                header.clear();
                let mut body = vec![0; length];
                output.read_exact(&mut body).unwrap();
                let _ = sender.send(serde_json::from_slice(&body).unwrap());
            }
        });
        let input = child.stdin.take();
        let mut editor = Self { child, input, messages, sent: 0, events: VecDeque::new(), output: HashMap::new(), task: 1.into() };
        let capabilities = editor.ask("initialize", json!({ "adapterID": "okkama", "linesStartAt1": true, "columnsStartAt1": true }));
        for able in ["supportsConfigurationDoneRequest", "supportsTerminateRequest", "supportsExceptionInfoRequest", "supportsConditionalBreakpoints", "supportsHitConditionalBreakpoints", "supportsLogPoints",
            "supportsFunctionBreakpoints", "supportsEvaluateForHovers", "supportsExceptionFilterOptions"] {
            assert_eq!(capabilities[able], true, "{able}");
        }
        let filters: Vec<_> = capabilities["exceptionBreakpointFilters"].as_array().unwrap().iter().map(|filter| {
            (filter["filter"].as_str().unwrap(), filter["default"] == true)
        }).collect();
        assert_eq!(filters, [("raised", false), ("uncaught", true)]);
        editor
    }

    /// An editor that has launched a program and may set breakpoints.
    fn launched(arguments: Value) -> Self {
        let mut editor = Self::new();
        editor.ask("launch", arguments);
        editor.event("initialized");
        editor
    }

    fn send(&mut self, command: &str, arguments: Value) -> i64 {
        self.sent += 1;
        let body = json!({ "seq": self.sent, "type": "request", "command": command, "arguments": arguments }).to_string();
        self.write(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
        self.sent
    }

    fn write(&mut self, bytes: &[u8]) {
        self.input.as_mut().unwrap().write_all(bytes).unwrap();
    }

    fn message(&mut self) -> Value {
        let message = self.messages.recv_timeout(LIMIT).unwrap_or_else(|error| panic!("no message: {error}, output {:?}", self.output));
        if message["event"] == "output" {
            let body = &message["body"];
            self.output.entry(body["category"].as_str().unwrap().to_string()).or_default().push_str(body["output"].as_str().unwrap());
        }
        message
    }

    fn answer(&mut self, request: i64) -> Result<Value, String> {
        loop {
            let message = self.message();
            if message["type"] == "response" {
                assert_eq!(message["request_seq"], request, "{message}");
                return if message["success"] == true { Ok(message["body"].clone()) } else { Err(message["message"].as_str().unwrap().to_string()) };
            }
            if message["event"] != "output" {
                self.events.push_back(message);
            }
        }
    }

    fn ask(&mut self, command: &str, arguments: Value) -> Value {
        self.tries(command, arguments).unwrap_or_else(|error| panic!("{command}: {error}"))
    }

    fn tries(&mut self, command: &str, arguments: Value) -> Result<Value, String> {
        let request = self.send(command, arguments);
        self.answer(request)
    }

    /// The next event that is not output: it must be this one.
    fn event(&mut self, name: &str) -> Value {
        let event = loop {
            let event = self.events.pop_front().unwrap_or_else(|| self.message());
            if event["event"] != "output" {
                break event;
            }
        };
        assert_eq!(event["event"], name, "{event}, output {:?}", self.output);
        if name == "stopped" {
            self.task = event["body"]["threadId"].clone();
        }
        event["body"].clone()
    }

    fn stop(&mut self, reason: &str) {
        self.stop_in(1, reason);
    }

    /// It stops in the task with this number.
    fn stop_in(&mut self, task: u64, reason: &str) {
        let mut body = self.event("stopped");
        // Only a stop at a breakpoint says which.
        let met = body.as_object_mut().unwrap().remove("hitBreakpointIds");
        assert_eq!(met.is_some_and(|met| !met.as_array().unwrap().is_empty()), reason.ends_with("breakpoint"));
        assert_eq!(body, json!({ "reason": reason, "threadId": task, "allThreadsStopped": true }));
    }

    /// It stops at an error of type `ty`.
    fn fails(&mut self, what: &str, ty: &str) {
        let body = self.event("stopped");
        assert_eq!(body, json!({ "reason": "exception", "description": what, "text": ty, "threadId": 1, "allThreadsStopped": true }));
    }

    /// Set breakpoints: for each line, the one it is on, or why it is nowhere.
    fn breakpoints(&mut self, file: &Path, lines: &[u32]) -> Vec<Result<u64, String>> {
        let lines: Vec<Value> = lines.iter().map(|line| json!({ "line": line })).collect();
        let answer = self.ask("setBreakpoints", json!({ "source": { "path": file }, "breakpoints": lines }));
        answer["breakpoints"].as_array().unwrap().iter().map(|breakpoint| match breakpoint["verified"] == true {
            true => Ok(breakpoint["line"].as_u64().unwrap()),
            false => Err(breakpoint["message"].as_str().unwrap().to_string()),
        }).collect()
    }

    /// Set breakpoints as they are, and the answer to each.
    fn set(&mut self, file: &Path, asked: Value) -> Vec<Value> {
        self.ask("setBreakpoints", json!({ "source": { "path": file }, "breakpoints": asked }))["breakpoints"].as_array().unwrap().clone()
    }

    /// What the innermost action makes of an expression: its value, or why it has none.
    fn watch(&mut self, expression: &str) -> Result<String, String> {
        let frame = self.frames()[0]["id"].clone();
        self.tries("evaluate", json!({ "expression": expression, "frameId": frame, "context": "watch" })).map(|answer| answer["result"].as_str().unwrap().to_string())
    }

    fn start(&mut self) {
        self.ask("configurationDone", json!({}));
    }

    fn go(&mut self, way: &str) {
        self.ask(way, json!({ "threadId": self.task }));
    }

    fn frames(&mut self) -> Vec<Value> {
        self.ask("stackTrace", json!({ "threadId": self.task }))["stackFrames"].as_array().unwrap().clone()
    }

    /// The tasks as `number name`.
    fn threads(&mut self) -> Vec<String> {
        let threads = self.ask("threads", json!({}))["threads"].as_array().unwrap().clone();
        threads.iter().map(|thread| format!("{} {}", thread["id"], thread["name"].as_str().unwrap())).collect()
    }

    /// The stack as `name file:line:column`, the innermost first.
    fn stack(&mut self) -> Vec<String> {
        self.frames().iter().map(|frame| {
            format!("{} {}:{}:{}", frame["name"].as_str().unwrap(), frame["source"]["name"].as_str().unwrap(), frame["line"], frame["column"])
        }).collect()
    }

    fn variables(&mut self, number: &Value) -> Vec<Value> {
        self.ask("variables", json!({ "variablesReference": number }))["variables"].as_array().unwrap().clone()
    }

    /// What frame `index` sees.
    fn seen(&mut self, index: usize) -> Vec<Value> {
        let frame = self.frames()[index]["id"].clone();
        let scopes = self.ask("scopes", json!({ "frameId": frame }));
        assert_eq!(scopes["scopes"].as_array().unwrap().len(), 1);
        self.variables(&scopes["scopes"][0]["variablesReference"])
    }

    fn output(&self, stream: &str) -> &str {
        self.output.get(stream).map_or("", String::as_str)
    }

    /// The program ends by itself with this code.
    fn exits(&mut self, code: i64) {
        assert_eq!(self.event("exited"), json!({ "exitCode": code }));
        self.event("terminated");
        self.leaves();
    }

    fn leaves(&mut self) {
        self.ask("disconnect", json!({}));
        assert!(self.ended().success());
    }

    fn ended(&mut self) -> ExitStatus {
        let begun = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(begun.elapsed() < LIMIT, "the adapter does not end");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `name = value` of each variable.
fn texts(variables: &[Value]) -> Vec<String> {
    variables.iter().map(|variable| format!("{} = {}", variable["name"].as_str().unwrap(), variable["value"].as_str().unwrap())).collect()
}

/// An empty directory of one test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("debug-adapter-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const SHOP: &str = "module main;
import \"io/stdout\" take Stdout;
import \"money\" take Price;
main() is int {
    let price = Price(cents: 250);
    Stdout().writeln(\"first\");
    /* 😀 */ let doubled = price.times(2);
    Stdout().writeln(`{doubled} ж`);
    3;
}
";

const MONEY: &str = "module money;
object Price {
    has cents is int;
    Price(:cents);
    times(count is int) is int {
        let all = cents * count;

        all;
    }
}
";

/// The whole of a session: breakpoints in two files, the stack, the variables, a step, the output and the exit code.
#[test]
fn a_program_stops_shows_and_goes_on() {
    let folder = Folder::new("shop");
    let (main, money) = (folder.file("main.ok", SHOP), folder.file("money.ok", MONEY));
    let mut editor = Editor::launched(json!({ "program": main }));
    assert_eq!(editor.breakpoints(&money, &[7, 1]), [Ok(8), Err("There is no statement here to stop at.".to_string())]);
    assert_eq!(editor.breakpoints(&main, &[7]), [Ok(7)]);
    assert_eq!(editor.breakpoints(&folder.file("other.ok", "module other;\n"), &[1]), [Err("The program does not use this file.".to_string())]);
    editor.start();
    editor.stop("breakpoint");
    assert_eq!(editor.output("stdout"), "first\n", "what was written before a stop comes before it");
    assert_eq!(editor.stack(), ["main main.ok:7:14"], "columns count UTF-16 units");
    editor.go("continue");
    editor.stop("breakpoint");
    assert_eq!(editor.stack(), ["Price.times money.ok:8:9", "main main.ok:7:28"]);
    let seen = editor.seen(0);
    assert_eq!(texts(&seen), ["self = Price { cents: 250 }", "count = 2", "all = 500"]);
    assert_eq!((&seen[0]["type"], &seen[2]["type"]), (&json!("Price"), &json!("int")));
    assert_eq!(seen[2]["variablesReference"], 0);
    assert_eq!(texts(&editor.variables(&seen[0]["variablesReference"])), ["cents = 250"]);
    assert_eq!(texts(&editor.seen(1)), ["price = Price { cents: 250 }"]);
    editor.go("stepOut");
    editor.stop("step");
    assert_eq!(editor.frames()[0]["line"], 8);
    editor.go("next");
    editor.stop("step");
    assert_eq!(editor.output("stdout"), "first\n500 ж\n");
    editor.go("continue");
    editor.exits(3);
    assert_eq!(editor.output("stderr"), "");
}

/// Numbers of one stop mean nothing at the next, and a running or ended program answers no question.
#[test]
fn a_question_is_of_its_own_stop() {
    let folder = Folder::new("stale");
    let main = folder.file("main.ok", SHOP);
    folder.file("money.ok", MONEY);
    let mut editor = Editor::launched(json!({ "program": main, "stopOnEntry": true }));
    assert!(editor.tries("stackTrace", json!({ "threadId": 1 })).is_err());
    assert!(editor.tries("next", json!({ "threadId": 1 })).is_err());
    editor.start();
    assert!(editor.tries("configurationDone", json!({})).is_err());
    editor.stop("entry");
    let first = editor.frames()[0]["id"].clone();
    editor.go("next");
    editor.stop("step");
    for command in ["scopes", "variables"] {
        for number in [first.clone(), json!(0), json!(-1), json!(1i64 << 40), json!("x"), Value::Null] {
            assert!(editor.tries(command, json!({ "frameId": number, "variablesReference": number })).is_err(), "{command} {number}");
        }
    }
    assert!(editor.tries("evaluate", json!({ "expression": "1", "frameId": first })).is_err());
    assert!(editor.tries("launchPad", json!({})).unwrap_err().contains("launchPad"));
    editor.go("continue");
    editor.event("exited");
    editor.event("terminated");
    assert!(editor.tries("pause", json!({ "threadId": 1 })).is_err());
    assert!(editor.tries("continue", json!({ "threadId": 1 })).is_err());
    editor.leaves();
}

const LIST: &str = "module main;
object Pair {
    has left is int;
    has right is string;
    Pair(left is int) {
        self.left = left;
        self.right = \"r\";
    }
}
main() is int {
    let numbers = [1..=1000];
    let pair = Pair(left: 1);
    numbers.size() - 1000;
}
";

/// A long array comes in pages, and a constructor shows what it has bound.
#[test]
fn values_come_in_pages_and_in_the_making() {
    let folder = Folder::new("pages");
    let main = folder.file("main.ok", LIST);
    let mut editor = Editor::launched(json!({ "program": main }));
    editor.breakpoints(&main, &[7]);
    editor.start();
    editor.stop("breakpoint");
    let making = editor.seen(0);
    assert_eq!(texts(&making), ["self = Pair { left: 1, right: <not bound> }", "left = 1"]);
    assert_eq!(texts(&editor.variables(&making[0]["variablesReference"])), ["left = 1", "right = <not bound>"]);
    let numbers = editor.seen(1).remove(0);
    assert_eq!(numbers["indexedVariables"], 1000);
    let all = editor.variables(&numbers["variablesReference"]);
    assert_eq!((all.len(), all[100]["value"].as_str().unwrap()), (101, "900 more"));
    let page = json!({ "variablesReference": numbers["variablesReference"], "filter": "indexed", "start": 995, "count": 100 });
    let page = editor.ask("variables", page);
    assert_eq!(texts(page["variables"].as_array().unwrap()).iter().map(|text| text.rsplit_once(' ').unwrap().1).collect::<Vec<_>>(), ["996", "997", "998", "999", "1000"]);
    editor.go("continue");
    editor.exits(0);
}

const LOOP: &str = "module main;
import \"io/stdout\" take Stdout;
main() is int {
    Stdout().writeln(\"begun\");
    loop {
        let count = 1;
        let more = count + 1;
        last if more < count;
    }
    0;
}
";

impl Editor {
    /// One whose program has begun and goes on.
    fn running(program: &Path, mark: &str) -> Self {
        let mut editor = Self::launched(json!({ "program": program }));
        editor.start();
        while !editor.output("stdout").contains(mark) {
            editor.message();
        }
        editor
    }
}

#[test]
fn a_running_program_pauses_takes_breakpoints_and_ends() {
    let folder = Folder::new("loop");
    let main = folder.file("main.ok", LOOP);
    let mut editor = Editor::running(&main, "begun");
    editor.go("pause");
    editor.stop("pause");
    editor.go("pause");
    editor.go("continue");
    assert_eq!(editor.breakpoints(&main, &[8]), [Ok(8)]);
    editor.stop("breakpoint");
    assert_eq!(editor.breakpoints(&main, &[]), []);
    editor.go("continue");
    editor.ask("terminate", json!({}));
    editor.event("exited");
    editor.event("terminated");
    assert_eq!(editor.output("stderr"), "", "that it ended is no failure");
    editor.leaves();
}

const WAIT: &str = "module main;
import \"io/stdout\" take Stdout;
import \"time\" take Duration, Hour, SystemClock;
async main() is int {
    Stdout().writeln(\"begun\"); let before = 1;
    await SystemClock().wait(Duration(Hour));
    0;
}
";

impl Editor {
    /// Pause the program until it only waits: after its last output it may still be on its way there.
    fn waits(&mut self) {
        loop {
            self.go("pause");
            let body = self.event("stopped");
            assert_eq!(body["reason"], "pause");
            if body["description"] == "Every task waits" {
                return;
            }
            assert!(body["description"].is_null());
            self.ask("continue", json!({ "threadId": body["threadId"] }));
        }
    }
}

/// A program whose tasks all wait stops too, in the actions that wait.
#[test]
fn a_waiting_program_pauses() {
    let folder = Folder::new("waiting");
    let main = folder.file("main.ok", WAIT);
    let mut editor = Editor::running(&main, "begun");
    for _ in 0..2 {
        editor.waits();
        let frames = editor.frames();
        // Std's action is there too, as one that is not the program's.
        assert_eq!((&frames[0]["name"], &frames[0]["presentationHint"]), (&json!("SystemClock.wait"), &json!("subtle")));
        assert_eq!(editor.stack()[1..], ["main main.ok:6:5"]);
        assert_eq!(texts(&editor.seen(1)), ["before = 1"]);
        let id = frames[1]["id"].clone();
        editor.go("continue");
        assert!(editor.tries("scopes", json!({ "frameId": id })).is_err(), "it goes on");
    }
    editor.leaves();
}

const SERVER: &str = "module main;
import \"web/app\" take Prefork, WebApplication;
import \"web\" take Get, TextReply, WebRequest, WebRoutes;
import \"http\" take Responding;
object Greeter {
    Greeter();

    async hello(request is WebRequest) is Responding {
        let name = request.query().maybe(\"name\").text() else \"nobody\";
        TextReply(\"Hello, \" + name);
    }
}
async main() is int {
    let routes = WebRoutes(Get(\"/\", Greeter().hello));
    await WebApplication(routes: routes, prefork: Prefork(processes: PROCESSES)).listen(PORT);
    0;
}
";

/// A server stands still between requests, and a breakpoint stops one.
#[test]
fn a_server_stops_between_requests_and_in_one() {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let folder = Folder::new("server");
    let main = folder.file("main.ok", &SERVER.replace("PROCESSES", "1").replace("PORT", &port.to_string()));
    let mut editor = Editor::launched(json!({ "program": main }));
    editor.start();
    let ask = |name: &str| {
        let begun = Instant::now();
        let mut socket = loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(socket) => break socket,
                Err(error) => assert!(begun.elapsed() < LIMIT, "{error}"),
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        write!(socket, "GET /?name={name} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
        socket.set_read_timeout(Some(LIMIT)).unwrap();
        std::thread::spawn(move || {
            let mut answer = String::new();
            socket.read_to_string(&mut answer).unwrap();
            answer.rsplit("\r\n").next().unwrap().to_string()
        })
    };
    assert_eq!(ask("Ann").join().unwrap(), "Hello, Ann");
    editor.waits();
    assert_eq!(editor.breakpoints(&main, &[10]), [Ok(10)]);
    let waiting = ask("Bob");
    editor.go("continue");
    let task = editor.event("stopped")["threadId"].clone();
    let threads = editor.threads();
    assert_eq!(threads[0], "1 main");
    assert!(threads.contains(&format!("{task} task {task}: Greeter.hello")), "{threads:?}");
    assert!(texts(&editor.seen(0)).contains(&"name = \"Bob\"".to_string()));
    assert!(!waiting.is_finished(), "the answer comes after the stop");
    editor.go("continue");
    assert_eq!(waiting.join().unwrap(), "Hello, Bob");
    editor.leaves();
}

#[test]
fn a_debugged_server_starts_no_processes() {
    let folder = Folder::new("prefork");
    let main = folder.file("main.ok", &SERVER.replace("PROCESSES", "2").replace("PORT", "0"));
    let mut editor = Editor::launched(json!({ "program": main }));
    editor.start();
    editor.fails("Ended with an error", "WebError");
    editor.go("continue");
    editor.event("exited");
    editor.event("terminated");
    assert!(editor.output("stderr").contains("a debugged one runs in one process"), "{}", editor.output("stderr"));
    editor.leaves();
}

/// A native call is not cut: the pause waits for its end and nothing says that the program has stopped before.
#[test]
fn a_pause_in_a_native_call_comes_after_it() {
    let folder = Folder::new("native");
    let (main, pipe) = folder.blocking();
    let (mut editor, mut writer) = Editor::blocked(&main, &pipe);
    editor.go("pause");
    assert!(editor.messages.recv_timeout(Duration::from_millis(200)).is_err(), "it is not stopped");
    assert!(editor.tries("stackTrace", json!({ "threadId": 1 })).is_err());
    writer.write_all(b"told").unwrap();
    drop(writer);
    editor.stop("pause");
    assert_eq!(editor.frames()[0]["line"], 7);
    assert!(texts(&editor.seen(0)).contains(&"text = \"told\"".to_string()));
    editor.go("continue");
    editor.exits(0);
    assert_eq!(editor.output("stdout"), "begun\ntold\n");
}

/// A client leaves in every state of the program, by a request or without a word, and nothing stays behind.
#[test]
fn a_client_may_leave_at_any_time() {
    let folder = Folder::new("leave");
    let (looping, waiting) = (folder.file("loop.ok", LOOP), folder.file("wait.ok", WAIT));
    let states: [&dyn Fn() -> Editor; 5] = [
        &Editor::new,
        &|| Editor::launched(json!({ "program": looping })),
        &|| {
            let mut editor = Editor::launched(json!({ "program": looping, "stopOnEntry": true }));
            editor.start();
            editor.stop("entry");
            editor
        },
        &|| Editor::running(&looping, "begun"),
        &|| Editor::running(&waiting, "begun"),
    ];
    for state in states {
        state().leaves();
        let mut silent = state();
        drop(silent.input.take());
        assert!(silent.ended().success());
    }
    let mut editor = Editor::running(&waiting, "begun");
    editor.ask("terminate", json!({}));
    editor.event("exited");
    editor.event("terminated");
    editor.leaves();
}

const BLOCKED: &str = "module main;
import \"io/stdout\" take Stdout;
import \"fs\" take File;
main() is int {
    Stdout().writeln(\"begun\");
    let text = File(\"PIPE\").text();
    Stdout().writeln(text);
    0;
}
";

impl Folder {
    /// A program that reads a pipe in one native call, which ends when whoever writes into it is done.
    fn blocking(&self) -> (PathBuf, PathBuf) {
        let pipe = self.0.join("pipe");
        nix::unistd::mkfifo(&pipe, nix::sys::stat::Mode::S_IRWXU).unwrap();
        (self.file("main.ok", &BLOCKED.replace("PIPE", pipe.to_str().unwrap())), pipe)
    }
}

impl Editor {
    /// One whose program is inside that call, and the other end of the pipe: it opens when the program reads.
    fn blocked(program: &Path, pipe: &Path) -> (Self, File) {
        let editor = Self::running(program, "begun");
        (editor, File::options().write(true).open(pipe).unwrap())
    }
}

/// Nothing interrupts a native call: the client does not wait for it.
#[test]
fn a_program_that_hears_nothing_is_left() {
    let folder = Folder::new("blocked");
    let (main, pipe) = folder.blocking();
    for request in ["terminate", "disconnect"] {
        let (mut editor, _writer) = Editor::blocked(&main, &pipe);
        let asked = Instant::now();
        editor.ask(request, json!({}));
        editor.event("terminated");
        assert!(asked.elapsed() > Duration::from_millis(900), "it was given no time to end");
        if request == "terminate" {
            editor.ask("disconnect", json!({}));
        }
        assert!(editor.ended().success());
    }
}

#[test]
fn what_is_no_message_ends_the_adapter() {
    let mut editor = Editor::new();
    editor.write(b"GET / HTTP/1.1\r\n\r\n");
    assert!(editor.ended().success());
    while let Ok(message) = editor.messages.recv_timeout(LIMIT) {
        editor.output.insert("said".to_string(), message.to_string());
    }
    assert!(editor.output("said").contains("is not a header"), "{:?}", editor.output);
}

/// A program that cannot start is refused with the report of `okkama run`, and the next launch may be right.
#[test]
fn a_launch_that_fails_says_why() {
    let folder = Folder::new("fails");
    let wrong = folder.file("wrong.ok", "module wrong;\nmain() is int { nothing; }\n");
    let module = folder.file("module.ok", "module lib;\nobject A { A(); }\n");
    let right = folder.file("right.ok", "module right;\nmain() is int { 0; }\n");
    let mut editor = Editor::new();
    assert!(editor.tries("launch", json!({ "program": wrong })).unwrap_err().contains("nothing"));
    assert!(editor.output("stderr").contains("wrong.ok:2"), "{:?}", editor.output);
    assert!(editor.tries("launch", json!({ "program": module })).unwrap_err().contains("main"));
    assert!(editor.tries("launch", json!({ "program": folder.0.join("absent.ok") })).unwrap_err().contains("absent.ok"));
    assert!(editor.tries("launch", json!({ "program": right, "input": "/absent" })).unwrap_err().contains("/absent"));
    assert!(editor.tries("launch", json!({})).unwrap_err().contains("program"));
    assert!(editor.tries("attach", json!({})).unwrap_err().contains("attach"));
    assert!(editor.tries("threads", json!({})).is_err());
    editor.ask("launch", json!({ "program": right }));
    editor.event("initialized");
    editor.start();
    editor.exits(0);
}

const SURROUNDED: &str = "module main;
import \"cli/arguments\" take ProcessArguments;
import \"io/stdin\" take Stdin;
import \"io/stdout\" take Stdout;
import \"os/command\" take Command;
import \"os/environment\" take Environment;
async main() is int {
    let environment = Environment();
    Stdout().writeln(ProcessArguments().strings().join(\",\"));
    Stdout().writeln(environment.text(\"GIVEN\") + (\"HOME\" in environment).string());
    Stdout().writeln(Stdin().text());
    let exit = await Command(\"sh\", \"-c\", \"echo Content-Length: 3; echo $GIVEN $PWD >&2\").exit();
    0;
}
";

/// The program has the arguments, the directory, the variables and the input of its launch. What a process it starts writes is
/// output too, and no message.
#[test]
fn a_launch_gives_the_program_its_surroundings() {
    let folder = Folder::new("surroundings");
    folder.file("here/main.ok", SURROUNDED);
    folder.file("here/input.txt", "typed");
    let here = std::fs::canonicalize(folder.0.join("here")).unwrap();
    for plain in [false, true] {
        let mut editor = Editor::launched(json!({
            "program": "main.ok", "cwd": here, "args": ["a", "b c"], "env": { "GIVEN": "g", "HOME": null }, "input": "input.txt", "noDebug": plain,
        }));
        editor.start();
        editor.exits(0);
        assert_eq!(editor.output("stdout"), "a,b c\ngfalse\ntyped\nContent-Length: 3\n");
        assert_eq!(editor.output("stderr"), format!("g {}\n", here.display()));
    }
}

/// However much a program writes, all of it comes, and before the stop after it.
#[test]
fn a_stop_waits_for_the_output() {
    let folder = Folder::new("flood");
    let main = folder.file("main.ok", "module main;
import \"io/stdout\" take Stdout;
main() is int {
    let sum = (1..=20000).reduce(0) -> sum, number {
        Stdout().writeln(`line {number} жжжжжжжжжжжжжжжжжжжжжжжжжжжжжж`);
        sum + 1;
    };
    sum - 20000;
}
");
    let mut editor = Editor::launched(json!({ "program": main }));
    editor.breakpoints(&main, &[8]);
    editor.start();
    editor.stop("breakpoint");
    let expected: String = (1..=20000).map(|number| format!("line {number} {}\n", "ж".repeat(30))).collect();
    assert!(editor.output("stdout") == expected, "{} of {} bytes", editor.output("stdout").len(), expected.len());
    editor.go("continue");
    editor.exits(0);
}

const FAILS: &str = "module main;
enum Bad is Error = (low(by is int));
object Work {
    Work();
    go(by is int) is int {
        throw Bad.low(by) if by > 2;
        by;
    }
}
main() is int {
    Work().go(3);
}
";

#[test]
fn a_failure_is_reported_as_run_reports_it() {
    let folder = Folder::new("failure");
    let main = folder.file("main.ok", FAILS);
    let run = tree::okkama().arg("run").arg(&main).output().unwrap();
    for filters in [Some(json!([])), Some(json!(["raised"])), Some(json!(["raised", "uncaught"])), None] {
        let mut editor = Editor::launched(json!({ "program": main }));
        let at = |name: &str| filters.as_ref().map_or(name == "uncaught", |filters| filters.as_array().unwrap().contains(&json!(name)));
        if let Some(filters) = &filters {
            editor.ask("setExceptionBreakpoints", json!({ "filters": filters }));
        }
        editor.start();
        if at("raised") {
            editor.fails("An error arose", "Bad");
            assert_eq!(editor.stack(), ["Work.go main.ok:6:9", "main main.ok:11:5"]);
            assert!(texts(&editor.seen(0)).contains(&"by = 3".to_string()));
            assert_eq!(editor.ask("exceptionInfo", json!({ "threadId": 1 })), json!({
                "exceptionId": "Bad", "description": "Bad.low(3)", "breakMode": "always", "details": { "typeName": "Bad", "message": "Bad.low(3)" },
            }));
            editor.go("continue");
        }
        if at("uncaught") {
            editor.fails("Ended with an error", "Bad");
            assert_eq!(editor.stack(), ["Work.go main.ok:6:9", "main main.ok:11:5"]);
            let id = editor.frames()[0]["id"].clone();
            assert_eq!(editor.ask("scopes", json!({ "frameId": id })), json!({ "scopes": [] }));
            let error = editor.ask("exceptionInfo", json!({ "threadId": 1 }));
            assert_eq!(error["breakMode"], "unhandled");
            assert!(error["description"].as_str().unwrap().ends_with("its variables are gone. The stack is the way the error took."), "{error}");
            assert_eq!(editor.output("stderr"), "", "the report comes with the exit");
            editor.go("continue");
        }
        editor.exits(1);
        assert_eq!(editor.output("stderr"), String::from_utf8(run.stderr.clone()).unwrap());
        assert!(editor.output("stderr").contains("main.ok:6"), "{}", editor.output("stderr"));
    }
    let mut editor = Editor::launched(json!({ "program": main, "stopOnEntry": true }));
    assert!(editor.tries("setExceptionBreakpoints", json!({ "filters": ["other"] })).unwrap_err().contains("other"));
    editor.start();
    editor.stop("entry");
    assert!(editor.tries("exceptionInfo", json!({ "threadId": 1 })).is_err(), "it is no error");
    editor.leaves();
}

const FAILING_TESTS: &str = "module main;
import \"strings\" take Number, StringsError;
main() is int { 0; }
test \"skipped\" { test.skip(\"later\"); }
test \"wrong\" { test.is(1, 2); }
test \"throws\" { test.throws(StringsError) { Number(\"x\").int(); }; }
test \"fails\" {
    let text = \"y\";
    Number(text).int();
}
";

/// A test that ends with an error stops, and the tests after it run; a skipped one and a wrong one do not.
#[test]
fn a_test_that_fails_stops() {
    let folder = Folder::new("failing");
    let main = folder.file("main.ok", FAILING_TESTS);
    let mut editor = Editor::launched(json!({ "program": main, "tests": true }));
    editor.start();
    editor.fails("Ended with an error", "StringsError");
    assert!(editor.stack().last().unwrap().starts_with("test \"fails\" main.ok:9:"), "{:?}", editor.stack());
    editor.go("continue");
    editor.exits(1);
    let mut editor = Editor::launched(json!({ "program": main, "tests": true }));
    editor.ask("setExceptionBreakpoints", json!({ "filters": ["raised"] }));
    editor.start();
    for line in [6, 9] {
        editor.fails("An error arose", "StringsError");
        let own = editor.frames().into_iter().find(|frame| frame["source"]["name"] == "main.ok").unwrap();
        assert_eq!(own["line"], line);
        editor.go("continue");
    }
    editor.exits(1);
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
fn the_tests_of_a_file_run_and_stop() {
    let folder = Folder::new("tests");
    let main = folder.file("main.ok", TESTS);
    let mut editor = Editor::launched(json!({ "program": main, "tests": true, "filter": ["sec"] }));
    assert_eq!(editor.breakpoints(&main, &[5, 9]), [Ok(5), Ok(9)]);
    editor.start();
    editor.stop("breakpoint");
    assert_eq!(editor.stack(), ["test \"second\" main.ok:9:5"]);
    assert_eq!(texts(&editor.seen(0)), ["two = 2"]);
    editor.go("continue");
    editor.exits(1);
    assert!(editor.output("stdout").contains("second") && !editor.output("stdout").contains("first"), "{:?}", editor.output);
    let mut editor = Editor::new();
    assert!(editor.tries("launch", json!({ "program": main, "tests": true, "filter": ["third"] })).unwrap_err().contains("third"));
}

const BLADE: &str = "[module]
name = \"shop\"

[apps.web]
args = [\"one\"]
env = { GIVEN = \"g\", OTHER = \"o\" }

[apps.cli]
";

/// A Blade project: its app with the arguments and the variables it sets, and a file of it with its tests.
#[test]
fn a_project_is_launched_by_its_manifest() {
    let folder = Folder::new("project");
    folder.file("blade.toml", BLADE);
    let money = folder.file("src/shop/money.ok", &format!("{}test \"price\" {{\n    test.is(Price(cents: 2).times(2), 4);\n}}\n", MONEY.replace("module money", "module shop/money")));
    folder.file("src/cli.ok", "module cli;\nmain() is int { 0; }\n");
    folder.file("src/web.ok", "module web;
import \"src/shop/money\" take Price;
import \"cli/arguments\" take ProcessArguments;
import \"io/stdout\" take Stdout;
import \"os/environment\" take Environment;
main() is int {
    let environment = Environment();
    Stdout().writeln(ProcessArguments().strings().join(\",\") + environment.text(\"GIVEN\") + environment.text(\"OTHER\"));
    Price(cents: 7).times(1);
}
");
    let mut editor = Editor::new();
    let error = editor.tries("launch", json!({ "project": folder.0 })).unwrap_err();
    assert!(error.contains("2 apps"), "{error}");
    editor.ask("launch", json!({ "project": folder.0, "app": "web", "env": { "OTHER": "x" } }));
    editor.event("initialized");
    assert_eq!(editor.breakpoints(&money, &[6]), [Ok(6)]);
    editor.start();
    editor.stop("breakpoint");
    assert_eq!(editor.stack(), ["Price.times money.ok:6:9", "main web.ok:9:5"]);
    assert_eq!(editor.output("stdout"), "onegx\n");
    editor.go("continue");
    editor.exits(7);

    // A file that an app begins with is the app.
    let mut editor = Editor::launched(json!({ "project": folder.0, "program": "src/web.ok" }));
    editor.start();
    editor.exits(7);
    assert_eq!(editor.output("stdout"), "onego\n");

    let mut editor = Editor::launched(json!({ "project": folder.0, "program": money, "tests": true }));
    assert_eq!(editor.breakpoints(&money, &[6]), [Ok(6)]);
    editor.start();
    editor.stop("breakpoint");
    assert_eq!(editor.stack()[1], "test \"price\" money.ok:12:13");
    editor.go("continue");
    editor.exits(0);
}

const CLOCK: &str = "module main;
import \"time\" take Duration, Instant, MonotonicInstant, Now, Second, SystemClock, Timing;
object Stopped does Timing {
    Stopped();
    instant() is Instant {
        Instant(Duration(3 * Second));
    }
    monotonic_instant() is MonotonicInstant { SystemClock().monotonic_instant(); }
    async wait(duration is Duration) is void { await SystemClock().wait(duration); }
}
main() is int {
    let now = Now(clock: Stopped()).instant();
    3;
}
";

/// A file has the path its editor gave it, and std is shown in the stack but never stopped in.
#[test]
fn files_keep_the_names_of_the_editor() {
    let folder = Folder::new("names");
    let main = folder.file("real/main.ok", CLOCK);
    std::os::unix::fs::symlink(folder.0.join("real"), folder.0.join("link")).unwrap();
    let link = folder.0.join("link/main.ok");
    let mut editor = Editor::launched(json!({ "program": main }));
    assert_eq!(editor.breakpoints(&link, &[6]), [Ok(6)]);
    let time = tree::std_dir().join("time.ok");
    assert_eq!(editor.breakpoints(&time, &[1]), [Err("The debugger does not stop in std.".to_string())]);
    editor.start();
    editor.stop("breakpoint");
    let frames = editor.frames();
    let names: Vec<_> = frames.iter().map(|frame| (frame["name"].as_str().unwrap(), frame["presentationHint"].as_str())).collect();
    assert_eq!(names, [("Stopped.instant", None), ("Now.instant", Some("subtle")), ("main", None)]);
    assert_eq!((&frames[0]["source"]["path"], &frames[1]["source"]["path"]), (&json!(link), &json!(time)));
    editor.go("stepOut");
    editor.stop("step");
    assert_eq!(editor.stack(), ["main main.ok:13:5"]);
    std::fs::write(&main, "changed").unwrap();
    let source = editor.ask("source", json!({ "source": { "path": link }, "sourceReference": 0 }));
    assert!(source["content"].as_str().unwrap().starts_with("module main;"));
    editor.go("continue");
    editor.exits(3);
}

#[test]
fn an_editor_starts_it_without_arguments() {
    for arguments in [&["debug"][..], &["debug", "--dap", "main.ok"]] {
        let run = tree::okkama().args(arguments).stdin(Stdio::null()).output().unwrap();
        assert_eq!(run.status.code(), Some(2), "{arguments:?}");
        assert!(String::from_utf8_lossy(&run.stderr).contains("okkama help debug"), "{arguments:?}");
    }
    let help = tree::okkama().args(["help", "debug"]).output().unwrap();
    assert!(help.status.success() && String::from_utf8_lossy(&help.stdout).contains("stopOnEntry"));
}

const COUNTS: &str = "module main;
import \"io/stdout\" take Stdout;
object Counter {
    has count is int;
    Counter(:count);
    up(by is int) is Counter {
        Counter(count: self.count + by);
    }
}
object Same<T> {
    has value is T;
    Same(:value);
    get() is T {
        self.value;
    }
}
main() is int {
    for [1..=6] -> n {
        let more = Counter(count: n).up(n);
        Stdout().writeln(`n {n}`);
    }
    Same(value: 1).get() + Same(value: \"ab\").get().length() - 3;
}
";

/// A breakpoint with a condition, a count or a message: where it stops, and what it writes, in the order of the output.
#[test]
fn a_breakpoint_waits_for_what_it_is_told() {
    let folder = Folder::new("conditions");
    let main = folder.file("main.ok", COUNTS);
    let launched = || Editor::launched(json!({ "program": main }));
    let n = |editor: &mut Editor| editor.watch("n").unwrap();

    for (asked, stops) in [
        (json!({ "condition": "n % 2 == 0" }), &["2", "4", "6"][..]),
        (json!({ "hitCondition": "3" }), &["3"]),
        (json!({ "hitCondition": ">= 5" }), &["5", "6"]),
        (json!({ "hitCondition": "% 2", "condition": "n > 1" }), &["3", "5"]),
        (json!({ "condition": " ", "hitCondition": "", "logMessage": "" }), &["1", "2", "3", "4", "5", "6"]),
        (json!({ "condition": "n > 6" }), &[]),
    ] {
        let mut editor = launched();
        let mut asked = asked;
        asked["line"] = 20.into();
        assert_eq!(editor.set(&main, json!([asked]))[0]["verified"], true);
        editor.start();
        for stop in stops {
            editor.stop("breakpoint");
            assert_eq!(n(&mut editor), *stop, "{asked}");
            editor.go("continue");
        }
        editor.exits(0);
    }

    // A message stops nothing and stands where it was written; the count is of its own breakpoint.
    let mut editor = launched();
    let set = editor.set(&main, json!([
        { "line": 20, "logMessage": "{{at}} {more.count} {more.count + 0.5} {\"}\"}", "hitCondition": "< 3" }, { "line": 20, "condition": "n == 2" },
    ]));
    editor.start();
    editor.stop("breakpoint");
    assert_eq!(editor.output("console"), "{at} 2 <`+` does not take int and float.> }\n{at} 4 <`+` does not take int and float.> }\n");
    assert_eq!(editor.output("stdout"), "n 1\n");
    // The same one again goes on counting; another begins.
    let again = editor.set(&main, json!([{ "line": 20, "logMessage": "{n}", "hitCondition": "2" }, { "line": 20, "condition": "n == 2" }]));
    assert_eq!(again[1]["id"], set[1]["id"]);
    assert!(![&set[0]["id"], &set[1]["id"]].contains(&&again[0]["id"]));
    editor.go("continue");
    editor.exits(0);
    assert!(editor.output("console").ends_with("}\n4\n"), "{}", editor.output("console"));
}

/// What a breakpoint cannot do is said when it is set, and a condition without an answer stops and says why.
#[test]
fn a_breakpoint_says_what_is_wrong() {
    let folder = Folder::new("wrong");
    let main = folder.file("main.ok", COUNTS);
    let mut editor = Editor::launched(json!({ "program": main }));
    for (asked, why) in [
        (json!({ "condition": "n +" }), "`n +` is no expression"),
        (json!({ "condition": "m == 1" }), "There is no `m` here."),
        (json!({ "condition": "more.up(1).count == 1" }), "runs nothing of the program"),
        (json!({ "hitCondition": "often" }), "`often` is no hit count"),
        (json!({ "logMessage": "{n" }), "is not closed"),
        (json!({ "logMessage": "{m}" }), "There is no `m` here."),
    ] {
        let mut asked = asked;
        asked["line"] = 20.into();
        let answer = editor.set(&main, json!([asked])).remove(0);
        assert_eq!((&answer["verified"], &answer["line"]), (&json!(false), &json!(20)));
        assert!(answer["message"].as_str().unwrap().contains(why), "{answer}");
    }
    editor.set(&main, json!([{ "line": 20, "condition": "n" }]));
    editor.start();
    editor.stop("breakpoint");
    assert_eq!(editor.output("console"), "The condition `n` has no answer: This must be a bool, and it is int.\n");
    editor.set(&main, json!([]));
    editor.go("continue");
    editor.exits(0);
}

/// An action by its name, in all the types of a generic object.
#[test]
fn a_breakpoint_is_on_an_action() {
    let folder = Folder::new("actions");
    let main = folder.file("main.ok", COUNTS);
    let mut editor = Editor::launched(json!({ "program": main }));
    let names = json!([
        { "name": "Counter.up", "condition": "by == 2" }, { "name": "Same.get" }, { "name": "Counter.new", "hitCondition": "1" },
        { "name": "Counter.down" }, { "name": "Stdout.writeln" }, { "name": "Counter.up", "condition": "n == 2" }, {},
    ]);
    let answers = editor.ask("setFunctionBreakpoints", json!({ "breakpoints": names }))["breakpoints"].as_array().unwrap().clone();
    assert_eq!(answers.iter().map(|answer| answer["verified"] == true).collect::<Vec<_>>(), [true, true, true, false, false, false, false]);
    assert_eq!((&answers[0]["line"], &answers[0]["source"]["name"], &answers[2]["line"]), (&json!(7), &json!("main.ok"), &json!(5)));
    for (answer, why) in [(3, "has no action `Counter.down`"), (4, "is of std"), (5, "There is no `n` here.")] {
        assert!(answers[answer]["message"].as_str().unwrap().contains(why), "{}", answers[answer]);
    }
    editor.start();
    for line in ["Counter.new main.ok:5:5", "Counter.up main.ok:7:9", "Same<int>.get main.ok:14:9", "Same<string>.get main.ok:14:9"] {
        editor.stop("function breakpoint");
        assert_eq!(editor.stack()[0], line);
        editor.go("continue");
    }
    editor.exits(0);
}

const SEES: &str = "module main;
import \"time\" take Millisecond;
const Limit = 2 * Half;
const Half = 5;
const Names = [\"a\", \"b\"];
enum Status = (open, paid);
enum Sent = (no, yes(by is int));
role Named { name() is string; }
object Line {
    has price is rat;
    has tags is %string:int;
    Line(:price, :tags);
}
object Order does Named {
    has lines is @Line;
    has status is Status;
    has sent is Sent;
    has after is Maybe<int>;
    Order(:lines, :status, :sent, :after);
    name() is string { panic \"it ran\"; }
    size() is int { panic \"it ran\"; }
    shows Brief { title is int { lines.size(); } }
}
main() is int {
    let order = Order(lines: [Line(price: 1 / 2, tags: [\"a\": 1, \"b c\": 2])], status: Status.paid, sent: Sent.yes(4), after: Maybe<int>.some(3));
    let named is Named = order;
    let n = 7;
    let big = 9223372036854775807 * 4;
    let x = 1.5;
    let bytes = @byte(1, 255);
    let text = \"жa\";
    let c = 'c';
    let squares = [1: 1, 2: 4];
    let more = [Status.open, Status.paid];
    let times = 1..4;
    let n2 = n;
    0;
}
";

/// What can be worked out at a stop, with the rules of the language; the actions of the program never run.
#[test]
fn a_watched_expression_is_worked_out() {
    let folder = Folder::new("watch");
    let main = folder.file("main.ok", SEES);
    let mut editor = Editor::launched(json!({ "program": main }));
    let last = SEES.lines().position(|line| line == "    0;").unwrap() as u32 + 1;
    assert_eq!(editor.breakpoints(&main, &[last]), [Ok(u64::from(last))]);
    editor.start();
    editor.stop("breakpoint");
    let mut wrong = Vec::new();
    for (expression, value) in [
        ("n", "7"), ("-n + 2 * 3", "-1"), ("(n - 1) % 4", "2"), ("n / 2", "7/2"), ("n / 2 + rat(1, 2)", "4"), ("x * 2.0", "3.0"), ("n.float() + x", "8.5"),
        ("big", "36893488147419103228"), ("big + 1", "36893488147419103229"), ("n & 3 | 8", "11"), ("1 << n", "128"), ("~n", "-8"), ("bytes[1] >> 4", "15"), ("bytes[0] + bytes[1]", "256"),
        ("n == 7 && !(x > 2.0)", "true"), ("n > 7 || x < 2.0", "true"), ("n == 7 || nothing.at.all == 1", ""), ("0 < n <= 7", "true"), ("0 < n < 7 < 1 / 0", "false"), ("false && 1 / 0 == 1 / 1", "false"),
        ("order.status", "Status.paid"), ("order.status == Status.paid", "true"), ("order.status != Status.open", "true"), ("Status.open", "Status.open"), ("order.status in more", "true"),
        ("order.sent.by", "4"), ("order.sent == Sent.no", "false"), ("order.sent", "Sent.yes(4)"), ("order.sent == order.sent", "true"),
        ("order.lines[0].price", "1/2"), ("order.lines[0].price == 1 / 2", "true"), ("order.lines[0].tags[\"b c\"]", "2"), ("order.lines[0] == order.lines[0]", "true"), ("order.lines.size()", "1"),
        ("named.status == order.status", "true"), ("text.length()", "2"), ("text + \"!\"", "\"жa!\""), ("text < \"я\"", "true"), ("c == 'c'", "true"), ("c in ['a', 'b']", "false"),
        ("squares[2]", "4"), ("2 in squares", "true"), ("3 in squares", "false"), ("3 in times", "true"), ("4 in times", "false"), ("n in 1..=7", "true"), ("text in qw/a жa/", "true"),
        ("Limit", "10"), ("n < Limit", "true"), ("text in Names", "false"), ("Millisecond", "1000000"), ("x.int()", "1"), ("byte(3) == bytes[0]", "false"), ("bytes[1].int()", "255"), ("more.size()", "2"),
    ] {
        let found = editor.watch(expression);
        if found.as_deref().unwrap_or("") != value {
            wrong.push(format!("{expression}: {found:?}"));
        }
    }
    const RUNS: &str = "The debugger runs nothing of the program";
    for (expression, why) in [
        ("m", "There is no `m` here."), ("order.size()", "Only an array and a map have a size() here, and this is Order."), ("order.name()", RUNS), ("order::Brief.title", RUNS), ("order.total", "Order has no field `total`."),
        ("Line(price: 1 / 2, tags: [:])", RUNS), ("panic \"no\"", RUNS), ("await n", RUNS), ("n = 1", "is no expression"), ("n; n", "is no expression"), ("", "is no expression"), ("n +", "is no expression"),
        ("n + x", "`+` does not take int and float."), ("n == x", "`==` takes two values of one type, and these are int and float."), ("n && true", "This must be a bool, and it is int."),
        ("n / 0", "ivision by zero"), ("n % 0", "Modulo by zero"), ("order.lines[1]", "The index 1 is out of the bounds of an array of 1."), ("order.lines[-1]", "out of the bounds"), ("squares[3]", "The map has no such key."),
        ("squares[\"a\"]", "`==` takes two values of one type"), ("order.sent == Sent.yes", "Sent.yes carries data: compare its fields."), ("order.status == Sent.no", "`==` takes two values"), ("Status.lost", "There is no `Status` here."),
        ("[1, 2]", "A list can only stand after `in`."), ("n.sign", "int has no field `sign`."), ("1 << 70", ""), ("n in order", "`in` does not look into Order here."),
    ] {
        let found = editor.watch(expression);
        if !found.as_ref().is_err_and(|said| said.contains(why)) {
            wrong.push(format!("{expression}: {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(editor.watch(&format!("1{}", " + 1".repeat(5000))).unwrap_err().contains("too deep"));

    // The parts of a result open as those of a variable, and each part has an expression that gives it again.
    let frame = editor.frames()[0]["id"].clone();
    let lines = editor.ask("evaluate", json!({ "expression": "order.lines", "frameId": frame, "context": "repl" }));
    assert_eq!(lines["type"], "@Line");
    let mut open = editor.seen(0);
    let mut given = 0;
    while let Some(variable) = open.pop() {
        if variable["variablesReference"] != 0 {
            open.extend(editor.variables(&variable["variablesReference"]));
        }
        if let Some(name) = variable["evaluateName"].as_str() {
            assert_eq!(editor.watch(name).as_deref(), Ok(variable["value"].as_str().unwrap()), "{name}");
            given += 1;
        }
    }
    assert!(given > 30, "{given}");
    let line = editor.variables(&lines["variablesReference"]).remove(0);
    assert_eq!(line["evaluateName"], "order.lines[0]");
    editor.go("continue");
    editor.exits(0);
}

const MAKES: &str = "module main;
object Box {
    has size is int;
    has name is string;
    Box(size is int) {
        self.size = size * 2;
        self.name = \"b\";
    }
    grown(by is int) is ^Box {
        ^size = self.size + by;
    }
    total() is int { self.size; }
}
main() is int {
    let grown = Box(size: 2).grown(3);
    grown.total() - 7;
}
";

/// The object a constructor makes is read by its fields, and by no name once it has none.
#[test]
fn an_object_in_the_making_is_watched() {
    let folder = Folder::new("making");
    let main = folder.file("main.ok", MAKES);
    let mut editor = Editor::launched(json!({ "program": main }));
    editor.set(&main, json!([{ "line": 7, "condition": "self.size == 4 && size == 2" }]));
    editor.start();
    editor.stop("breakpoint");
    assert_eq!(editor.watch("self.size + 1").as_deref(), Ok("5"));
    for name in ["self.name", "name"] {
        assert_eq!(editor.watch(name).unwrap_err(), "`name` is not bound yet.");
    }
    assert_eq!(editor.watch("self").as_deref(), Ok("Box { size: 4, name: <not bound> }"));
    assert!(editor.watch("self == self").is_err());

    // An action may call a field by its name alone, and so may an expression in it; `main` has none.
    editor.set(&main, json!([{ "line": 10, "condition": "size == 4 && by + size == 7" }, { "line": 16 }]));
    editor.go("continue");
    editor.stop("breakpoint");
    assert_eq!(editor.watch("size * by").as_deref(), Ok("12"));
    assert_eq!(editor.watch("name + name").as_deref(), Ok("\"bb\""));
    editor.go("continue");
    editor.stop("breakpoint");
    assert_eq!(editor.watch("size").unwrap_err(), "There is no `size` here.");
    editor.go("continue");
    editor.exits(0);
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

/// A filter may be for some types of errors, or for all but some.
#[test]
fn a_filter_has_types() {
    let folder = Folder::new("types");
    let main = folder.file("main.ok", CATCHES);
    for (raised, uncaught, stops) in [
        ("Large", "", &["Large", "Small"][..]), ("!Small", "Large", &["Large"]), ("Small, Large", "!Small", &["Small", "Large", "Small"]), ("RuntimeError", "Small", &["Small"]),
    ] {
        let mut editor = Editor::launched(json!({ "program": main }));
        let answer = editor.ask("setExceptionBreakpoints", json!({
            "filters": [], "filterOptions": [{ "filterId": "raised", "condition": raised }, { "filterId": "uncaught", "condition": uncaught }],
        }));
        assert_eq!(answer, json!({ "breakpoints": [{ "verified": true }, { "verified": true }] }));
        editor.start();
        for ty in stops {
            assert_eq!(editor.event("stopped")["text"], *ty, "{raised} / {uncaught}");
            editor.go("continue");
        }
        editor.exits(1);
    }
    let mut editor = Editor::launched(json!({ "program": main }));
    let answer = editor.ask("setExceptionBreakpoints", json!({ "filters": ["uncaught"], "filterOptions": [{ "filterId": "raised", "condition": "Smal" }] }));
    assert_eq!(answer["breakpoints"][1], json!({ "verified": false, "message": "The program has no error type `Smal`." }));
    editor.start();
    assert_eq!(editor.event("stopped")["text"], "Small");
    assert_eq!(editor.tries("evaluate", json!({ "expression": "1" })).unwrap_err(), "No action is in progress here, so nothing has a value.");
    editor.go("continue");
    editor.exits(1);
}

const TASKS: &str = "module main;
import \"time\" take Duration, Hour, Millisecond, SystemClock;
object Shop {
    Shop();
    async price(id is int) is int {
        let base = id * 10;
        await self.pause(id);
        base + 1;
    }
    async total(count is int) is int {
        let first = await self.price(count);
        first + await self.price(count + 1);
    }
    async pause(id is int) is void {
        await SystemClock().wait(Duration(20 * Millisecond)) if id == 2;
        await SystemClock().wait(Duration(Hour)) if id == 9;
    }
}
async main() is int {
    let two = spawn Shop().total(1);
    let three = spawn Shop().total(9);
    let first = await two;
    three.cancel();
    first;
}
";

/// Each task is a thread with the actions that wait for each other, and each can be looked at and stepped in.
#[test]
fn a_task_is_a_thread() {
    let folder = Folder::new("tasks");
    let main = folder.file("main.ok", TASKS);
    let mut editor = Editor::launched(json!({ "program": main }));
    assert_eq!(editor.threads(), ["1 main"]);
    editor.set(&main, json!([{ "line": 6, "condition": "id == 9" }, { "line": 8, "condition": "id == 1" }]));
    editor.start();

    // Who spawned a task runs its beginning; it is not in the stack of the task.
    editor.stop_in(2, "breakpoint");
    assert_eq!(editor.threads(), ["1 main", "2 task 2: Shop.total"]);
    editor.go("continue");
    editor.stop_in(3, "breakpoint");
    assert_eq!(editor.threads(), ["1 main", "2 task 2: Shop.total", "3 task 3: Shop.total"]);
    assert_eq!(editor.stack(), ["Shop.price main.ok:6:9", "Shop.total main.ok:11:21"]);
    editor.task = 1.into();
    assert_eq!(editor.stack(), ["main main.ok:21:17"]);
    assert_eq!(texts(&editor.seen(0)), ["two = <future>"]);

    // One that waits has its variables too, each action its own. An expression is one of the action it is asked in.
    editor.task = 2.into();
    assert_eq!(editor.stack()[1..], ["Shop.pause main.ok:15:9", "Shop.price main.ok:7:9", "Shop.total main.ok:12:17"]);
    assert_eq!(texts(&editor.seen(2)), ["self = Shop {}", "id = 2", "base = 20"]);
    assert_eq!(texts(&editor.seen(3)), ["self = Shop {}", "count = 1", "first = 11"]);
    let frame = editor.frames()[2]["id"].clone();
    assert_eq!(editor.ask("evaluate", json!({ "expression": "base + id", "frameId": frame, "context": "watch" }))["result"], "22");
    editor.task = 9.into();
    assert_eq!(editor.tries("stackTrace", json!({ "threadId": 9 })).unwrap_err(), "The program has no such task.");

    // A step stays in the task it is asked for, while the others go on.
    editor.task = 2.into();
    editor.go("next");
    editor.stop_in(2, "step");
    assert_eq!(editor.stack()[0], "Shop.pause main.ok:16:9");
    editor.go("next");
    editor.stop_in(2, "step");
    assert_eq!(editor.stack()[0], "Shop.price main.ok:8:9");
    editor.go("stepOut");
    editor.stop_in(2, "step");
    assert_eq!(editor.stack()[0], "Shop.total main.ok:12:9");
    assert_eq!(editor.threads()[0], "1 main, waits for task 2");

    // Past the end of a task it goes on where the task is waited for.
    editor.go("next");
    editor.stop_in(1, "step");
    assert_eq!(editor.stack(), ["main main.ok:23:5"]);
    assert_eq!(editor.threads(), ["1 main", "3 task 3: Shop.total"]);
    editor.go("next");
    editor.stop_in(1, "step");
    assert_eq!(editor.threads(), ["1 main", "3 task 3: Shop.total, cancelled"]);
}
