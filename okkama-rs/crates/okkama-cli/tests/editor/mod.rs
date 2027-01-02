//! An editor at the other end of `okkama debug --dap`: it speaks the Debug Adapter Protocol with the real binary.
#![allow(dead_code)]

use crate::tree;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// No step of these tests needs as long, on any machine.
pub const LIMIT: Duration = Duration::from_secs(60);

pub struct Editor {
    pub child: Child,
    pub input: Option<ChildStdin>,
    pub messages: Receiver<Value>,
    pub sent: i64,
    /// The events that came while an answer was awaited.
    pub events: VecDeque<Value>,
    /// What the program has written, by stream.
    pub output: HashMap<String, String>,
    /// The task of the last stop.
    pub task: Value,
}

impl Editor {
    pub fn new() -> Self {
        Self::of(tree::okkama())
    }

    /// The editor of `okkama`.
    pub fn of(mut okkama: Command) -> Self {
        let mut child = okkama.args(["debug", "--dap"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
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
    pub fn launched(arguments: Value) -> Self {
        let mut editor = Self::new();
        editor.ask("launch", arguments);
        editor.event("initialized");
        editor
    }

    pub fn send(&mut self, command: &str, arguments: Value) -> i64 {
        self.sent += 1;
        let body = json!({ "seq": self.sent, "type": "request", "command": command, "arguments": arguments }).to_string();
        self.write(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
        self.sent
    }

    pub fn write(&mut self, bytes: &[u8]) {
        self.input.as_mut().unwrap().write_all(bytes).unwrap();
    }

    pub fn message(&mut self) -> Value {
        let message = self.messages.recv_timeout(LIMIT).unwrap_or_else(|error| panic!("no message: {error}, output {:?}", self.output));
        self.keep_output(&message);
        message
    }

    /// Takes what has come already, without waiting.
    pub fn heard(&mut self) {
        while let Ok(message) = self.messages.try_recv() {
            self.keep_output(&message);
            if message["event"] != "output" {
                self.events.push_back(message);
            }
        }
    }

    fn keep_output(&mut self, message: &Value) {
        if message["event"] == "output" {
            let body = &message["body"];
            self.output.entry(body["category"].as_str().unwrap().to_string()).or_default().push_str(body["output"].as_str().unwrap());
        }
    }

    pub fn answer(&mut self, request: i64) -> Result<Value, String> {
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

    pub fn ask(&mut self, command: &str, arguments: Value) -> Value {
        self.tries(command, arguments).unwrap_or_else(|error| panic!("{command}: {error}"))
    }

    pub fn tries(&mut self, command: &str, arguments: Value) -> Result<Value, String> {
        let request = self.send(command, arguments);
        self.answer(request)
    }

    /// The next event that is not output: it must be this one.
    pub fn event(&mut self, name: &str) -> Value {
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

    pub fn stop(&mut self, reason: &str) {
        self.stop_in(1, reason);
    }

    /// It stops in the task with this number.
    pub fn stop_in(&mut self, task: u64, reason: &str) {
        let mut body = self.event("stopped");
        // Only a stop at a breakpoint says which.
        let met = body.as_object_mut().unwrap().remove("hitBreakpointIds");
        assert_eq!(met.is_some_and(|met| !met.as_array().unwrap().is_empty()), reason.ends_with("breakpoint"));
        assert_eq!(body, json!({ "reason": reason, "threadId": task, "allThreadsStopped": true }));
    }

    /// It stops at an error of type `ty`.
    pub fn fails(&mut self, what: &str, ty: &str) {
        let body = self.event("stopped");
        assert_eq!(body, json!({ "reason": "exception", "description": what, "text": ty, "threadId": 1, "allThreadsStopped": true }));
    }

    /// Set breakpoints: for each line, the one it is on, or why it is nowhere.
    pub fn breakpoints(&mut self, file: &Path, lines: &[u32]) -> Vec<Result<u64, String>> {
        let lines: Vec<Value> = lines.iter().map(|line| json!({ "line": line })).collect();
        let answer = self.ask("setBreakpoints", json!({ "source": { "path": file }, "breakpoints": lines }));
        answer["breakpoints"].as_array().unwrap().iter().map(|breakpoint| match breakpoint["verified"] == true {
            true => Ok(breakpoint["line"].as_u64().unwrap()),
            false => Err(breakpoint["message"].as_str().unwrap().to_string()),
        }).collect()
    }

    /// Set breakpoints as they are, and the answer to each.
    pub fn set(&mut self, file: &Path, asked: Value) -> Vec<Value> {
        self.ask("setBreakpoints", json!({ "source": { "path": file }, "breakpoints": asked }))["breakpoints"].as_array().unwrap().clone()
    }

    /// What the innermost action makes of an expression: its value, or why it has none.
    pub fn watch(&mut self, expression: &str) -> Result<String, String> {
        let frame = self.frames()[0]["id"].clone();
        self.tries("evaluate", json!({ "expression": expression, "frameId": frame, "context": "watch" })).map(|answer| answer["result"].as_str().unwrap().to_string())
    }

    pub fn start(&mut self) {
        self.ask("configurationDone", json!({}));
    }

    pub fn go(&mut self, way: &str) {
        self.ask(way, json!({ "threadId": self.task }));
    }

    pub fn frames(&mut self) -> Vec<Value> {
        self.ask("stackTrace", json!({ "threadId": self.task }))["stackFrames"].as_array().unwrap().clone()
    }

    /// The tasks as `number name`.
    pub fn threads(&mut self) -> Vec<String> {
        let threads = self.ask("threads", json!({}))["threads"].as_array().unwrap().clone();
        threads.iter().map(|thread| format!("{} {}", thread["id"], thread["name"].as_str().unwrap())).collect()
    }

    /// The stack as `name file:line:column`, the innermost first.
    pub fn stack(&mut self) -> Vec<String> {
        self.frames().iter().map(|frame| {
            format!("{} {}:{}:{}", frame["name"].as_str().unwrap(), frame["source"]["name"].as_str().unwrap(), frame["line"], frame["column"])
        }).collect()
    }

    pub fn variables(&mut self, number: &Value) -> Vec<Value> {
        self.ask("variables", json!({ "variablesReference": number }))["variables"].as_array().unwrap().clone()
    }

    /// What frame `index` sees.
    pub fn seen(&mut self, index: usize) -> Vec<Value> {
        let frame = self.frames()[index]["id"].clone();
        let scopes = self.ask("scopes", json!({ "frameId": frame }));
        assert_eq!(scopes["scopes"].as_array().unwrap().len(), 1);
        self.variables(&scopes["scopes"][0]["variablesReference"])
    }

    pub fn output(&self, stream: &str) -> &str {
        self.output.get(stream).map_or("", String::as_str)
    }

    /// The program ends by itself with this code.
    pub fn exits(&mut self, code: i64) {
        assert_eq!(self.event("exited"), json!({ "exitCode": code }));
        self.event("terminated");
        self.leaves();
    }

    pub fn leaves(&mut self) {
        self.ask("disconnect", json!({}));
        assert!(self.ended().success());
    }

    pub fn ended(&mut self) -> ExitStatus {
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
