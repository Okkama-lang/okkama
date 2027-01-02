//! `okkama debug FILE` (#1875): the debugger in a terminal. It is a client of `okkama debug --dap`, which it starts as another process,
//! so it can do what an editor can and there is one debugger to keep right.
//!
//! The terminal belongs to this process: the program has a file or nothing for its input, and its output is printed here. An
//! interrupt is for the debugger too. The adapter is in a process group of its own and does not hear it; here every thread blocks the
//! signal and one waits for it.

use super::{RAISED, UNCAUGHT, endpoint, launch::Launch, wire};
use crate::repl::Input;
use nix::sys::signal::{SigSet, Signal};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::io::{BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitCode, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

const COMMANDS: &str = "\
  break PLACE [if EXPR] [hits COUNT] [log TEXT]
                      stop at a line (12, shop.ok:12) or an action (Order.total)
  break               list the breakpoints          delete N   remove one
  continue            run on                        next       to the next line
  step                into the action it calls      out        out of the action
  back                look at the line before       rewind     at the breakpoint before
  where               the stack                     frame N    look at action N
  vars                the variables of the action   list [N]   the source
  print EXPR          a value                       parts EXPR what it holds
  tasks               all tasks                     task N     look at task N
  errors all|uncaught|none [TYPES]                  which errors stop it
  run                 start again                   quit       leave
One letter is enough: b d c n s o u z w f v l p x t e r q, with u for back and z for
rewind. An empty line repeats next, step and back, which stay in the task you look at. Ctrl-C stops a program that runs; a second one ends it.
";

/// The lines around the one a stopped program is at.
const AROUND: usize = 5;
const INTERRUPTED: u8 = 130;
/// How long a program may take to stop before the user is told why.
const PATIENCE: Duration = Duration::from_secs(1);

/// What this process waits for.
enum Heard {
    /// From the adapter of this number: each start has another.
    Message(u64, Value),
    Gone(u64),
    Interrupt,
}

/// `okkama debug ARGS`; the error is about the arguments.
pub fn run(args: &[String]) -> Result<ExitCode, String> {
    let (launch, attached) = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--list"] => {
            let lines: Vec<String> = endpoint::all().iter().map(|found| format!("{} {}\n", found.process, found.program)).collect();
            let _ = std::io::stdout().write_all(lines.concat().as_bytes());
            return Ok(ExitCode::SUCCESS);
        }
        ["--attach"] => (json!({ "stopOnAttach": true }), true),
        ["--attach", process] if process.parse::<u32>().is_ok() => (json!({ "stopOnAttach": true, "process": process }), true),
        ["--attach", ..] => return Err("--attach takes the number of one process: `okkama debug --list` shows those that can be debugged".to_string()),
        ["--list", ..] => return Err("--list takes nothing".to_string()),
        _ => (launch(args)?, false),
    };
    if !attached {
        let read = Launch::read(&launch).map_err(|why| why.replace('`', ""))?;
        if launch["listen"] == true {
            return Ok(super::listen(read, launch["wait"] == true));
        }
        if launch["wait"] == true {
            return Err("--wait goes with --listen".to_string());
        }
    }
    let (sender, heard) = channel();
    let busy = Arc::new(AtomicBool::new(true));
    let input = Input::new(".okkama_debug_history");
    listen(sender.clone(), busy.clone(), input.is_terminal()).map_err(|error| format!("cannot wait for an interrupt: {error}"))?;
    let mut terminal = Terminal {
        launch, attached, sender, heard, busy, adapter: None, started: 0, late: VecDeque::new(), stop: None, breakpoints: Vec::new(), numbered: 0,
        filters: json!({ "filters": [UNCAUGHT] }), sources: HashMap::new(), open: false, told: false, code: 0,
    };
    Ok(ExitCode::from(terminal.serve(input)))
}

/// The arguments of `launch` that the command line says.
fn launch(args: &[String]) -> Result<Value, String> {
    let mut launch = json!({ "stopOnEntry": true });
    let mut filters = Vec::new();
    let mut rest = args;
    while let Some((option, tail)) = rest.split_first() {
        let value = || tail.first().cloned().ok_or_else(|| format!("{option} needs a value"));
        match option.as_str() {
            "-t" | "--tests" => {
                launch["tests"] = true.into();
                rest = tail;
                continue;
            }
            "--listen" | "--wait" => {
                launch[&option[2..]] = true.into();
                rest = tail;
                continue;
            }
            "--filter" => filters.push(value()?),
            "--input" | "--project" | "--app" | "--cwd" => launch[&option[2..]] = value()?.into(),
            "--history" => launch["history"] = value()?.parse::<u32>().map_err(|_| "--history needs a number of statements")?.into(),
            "--" => {
                rest = tail;
                break;
            }
            other if other.starts_with('-') => return Err(format!("unknown option `{other}`: see `okkama help debug`")),
            _ => break,
        }
        rest = &tail[1..];
    }
    let files = rest.iter().enumerate().take_while(|(index, file)| *index == 0 && launch["project"].is_null() || file.ends_with(".ok") && Path::new(file).is_file()).count();
    let (files, mut rest) = rest.split_at(files);
    if rest.first().is_some_and(|first| first == "--") {
        rest = &rest[1..];
    }
    // The adapter goes to the directory of the program before it reads a file.
    let absolute = |path: &str| std::path::absolute(path).map_or_else(|_| path.to_string(), |path| path.to_string_lossy().into_owned());
    for name in ["input", "project", "cwd"] {
        if let Some(path) = launch[name].as_str().map(absolute) {
            launch[name] = path.into();
        }
    }
    let here = launch["project"].is_null() && launch["cwd"].is_null();
    if !files.is_empty() {
        launch["program"] = files.iter().map(|file| if here { file.clone() } else { absolute(file) }).collect();
    }
    if !rest.is_empty() {
        launch["args"] = rest.into();
    }
    if !filters.is_empty() {
        launch["filter"] = filters.into();
    }
    Ok(launch)
}

/// From now on an interrupt is a message, and it ends a debugger that waits for a command from a pipe.
fn listen(sender: Sender<Heard>, busy: Arc<AtomicBool>, terminal: bool) -> std::io::Result<()> {
    let mut interrupt = SigSet::empty();
    interrupt.add(Signal::SIGINT);
    // The threads that this one starts inherit it. A process that it starts does not.
    interrupt.thread_block()?;
    std::thread::Builder::new().name("okkama-interrupt".into()).spawn(move || {
        while interrupt.wait().is_ok() {
            if sender.send(Heard::Interrupt).is_err() {
                return;
            }
            // After the message: `serve` looks at them after it has said that it is not busy, so one of the two sees this.
            if !busy.load(Ordering::SeqCst) && !terminal {
                std::process::exit(INTERRUPTED.into());
            }
        }
    })?;
    Ok(())
}

/// The process that debugs the program.
struct Adapter {
    child: Child,
    input: ChildStdin,
    sent: i64,
}

impl Drop for Adapter {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Breakpoint {
    number: usize,
    place: Place,
    /// What the adapter is told besides the place.
    wants: Value,
    /// The adapter's number for it, in this run.
    id: Value,
}

#[derive(Clone, PartialEq)]
enum Place {
    Line(PathBuf, u32),
    Action(String),
}

/// Where the program stands.
struct Stopped {
    /// The task that is looked at.
    task: Value,
    frames: Vec<Value>,
    /// The action that is looked at.
    frame: usize,
}

struct Terminal {
    /// The arguments of `launch`, or of `attach`.
    launch: Value,
    /// The program is not the debugger's own: it was there before, and goes on after.
    attached: bool,
    sender: Sender<Heard>,
    heard: Receiver<Heard>,
    /// A command is being carried out.
    busy: Arc<AtomicBool>,
    adapter: Option<Adapter>,
    started: u64,
    /// The events that came while an answer was awaited.
    late: VecDeque<Value>,
    stop: Option<Stopped>,
    breakpoints: Vec<Breakpoint>,
    numbered: usize,
    filters: Value,
    /// The lines of each file as the program was built from it.
    sources: HashMap<String, Vec<String>>,
    /// The program has written a line without its end.
    open: bool,
    /// The program has written to its standard error.
    told: bool,
    code: u8,
}

type Done<T> = Result<T, String>;

const ENDED: &str = "The program does not run: `run` starts it.";
const GONE: &str = "The debugger has ended.";
const LEFT: &str = "The program goes on without the debugger.";

impl Terminal {
    fn serve(&mut self, mut input: Input) -> u8 {
        if let Err(why) = self.start() {
            self.say(&why);
            return self.code.max(1);
        }
        let mut last = String::new();
        loop {
            self.busy.store(false, Ordering::SeqCst);
            // At the prompt of a terminal an interrupt that came too late is for nothing.
            if self.interrupted() && !input.is_terminal() {
                return INTERRUPTED;
            }
            let Some(line) = input.line("(debug) ") else { break };
            self.busy.store(true, Ordering::SeqCst);
            self.interrupted();
            let line = match line.trim() {
                "" => last.clone(),
                line => {
                    input.remember(line);
                    line.to_string()
                }
            };
            let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((&line, ""));
            let rest = rest.trim();
            last = if matches!(word, "n" | "next" | "s" | "step" | "u" | "back") { line.clone() } else { String::new() };
            let done = match word {
                "" => Ok(()),
                "b" | "break" if rest.is_empty() => self.list_breakpoints(),
                "b" | "break" => self.add(rest),
                "d" | "delete" => self.delete(rest),
                "c" | "continue" => self.go("continue"),
                "n" | "next" => self.go("next"),
                "s" | "step" => self.go("stepIn"),
                "o" | "out" => self.go("stepOut"),
                "u" | "back" => self.go("stepBack"),
                "z" | "rewind" => self.go("reverseContinue"),
                "w" | "where" => self.stack(),
                "f" | "frame" => self.frame(rest),
                "v" | "vars" => self.variables(),
                "l" | "list" => self.source(rest),
                "p" | "print" => self.print(rest),
                "x" | "parts" => self.parts(rest),
                "t" | "tasks" => self.tasks(),
                "task" => self.task(rest),
                "e" | "errors" => self.errors(rest),
                "r" | "run" if self.attached => Err("Only a program that the debugger has started can be started again.".to_string()),
                "r" | "run" => self.start(),
                "h" | "help" | "?" => {
                    self.say(COMMANDS.trim_end());
                    Ok(())
                }
                "q" | "quit" => break,
                _ => Err(format!("There is no command `{word}`: `help` lists them.")),
            };
            if let Err(why) = done {
                self.say(&why);
            }
            if self.attached && self.adapter.is_none() {
                input.save();
                return self.code;
            }
        }
        input.save();
        if self.attached {
            self.say(LEFT);
        }
        self.leave();
        self.code
    }

    /// Take what has come, and whether an interrupt was in it.
    fn interrupted(&mut self) -> bool {
        let mut interrupted = false;
        while let Ok(heard) = self.heard.try_recv() {
            interrupted |= self.take(heard).1;
        }
        interrupted
    }

    /// Start the program, or start it again. It stops before its first statement.
    fn start(&mut self) -> Done<()> {
        self.leave();
        (self.started, self.code, self.told) = (self.started + 1, 0, false);
        self.sources.clear();
        let program = std::env::current_exe().map_err(|error| error.to_string())?;
        let mut child = Command::new(program).args(["debug", "--dap"]).stdin(Stdio::piped()).stdout(Stdio::piped()).process_group(0).spawn().map_err(|error| error.to_string())?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else { return Err(GONE.to_string()) };
        self.adapter = Some(Adapter { child, input, sent: 0 });
        let (sender, number) = (self.sender.clone(), self.started);
        std::thread::spawn(move || {
            let mut output = BufReader::new(output);
            while let Ok(Some(message)) = wire::read(&mut output) {
                if sender.send(Heard::Message(number, message)).is_err() {
                    return;
                }
            }
            let _ = sender.send(Heard::Gone(number));
        });
        self.ask("initialize", json!({ "adapterID": "okkama" }))?;
        if let Err(why) = self.ask(if self.attached { "attach" } else { "launch" }, self.launch.clone()) {
            self.leave();
            self.code = 1;
            // The report of what does not compile has been printed, and this is its first line.
            return Err(if self.told && !self.attached { "The program cannot be debugged.".to_string() } else { why });
        }
        let filters = self.filters.clone();
        self.ask("setExceptionBreakpoints", filters)?;
        let mut places: Vec<Place> = Vec::new();
        for breakpoint in &self.breakpoints {
            if !places.iter().any(|place| together(place, &breakpoint.place)) {
                places.push(breakpoint.place.clone());
            }
        }
        for place in places {
            for (number, why) in self.set(&place)? {
                self.say(&format!("Breakpoint {number}: {why}"));
            }
        }
        self.ask("configurationDone", json!({}))?;
        // One that runs is asked to stop.
        self.wait(self.attached.then_some(false))
    }

    fn leave(&mut self) {
        (self.adapter, self.stop) = (None, None);
        self.late.clear();
    }

    /// Print `text` on lines of its own.
    fn say(&mut self, text: &str) {
        let start = if std::mem::take(&mut self.open) { "\n" } else { "" };
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{start}{text}").and_then(|()| out.flush());
    }

    fn output(&mut self, body: &Value) {
        let text = body["output"].as_str().unwrap_or_default();
        if body["category"] == "stderr" {
            self.told = true;
            let _ = std::io::stderr().write_all(text.as_bytes());
            return;
        }
        if body["category"] != "stdout" {
            return self.say(text.trim_end_matches('\n'));
        }
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
        self.open = !text.ends_with('\n');
    }

    /// Keep an event for later, and print what the program has written; an answer, and whether this was an interrupt.
    fn take(&mut self, heard: Heard) -> (Option<Value>, bool) {
        match heard {
            Heard::Interrupt => return (None, true),
            Heard::Message(number, message) if number == self.started => {
                if message["type"] == "response" {
                    return (Some(message), false);
                }
                if message["event"] == "output" {
                    self.output(&message["body"]);
                } else {
                    self.late.push_back(message);
                }
            }
            Heard::Gone(number) if number == self.started => self.adapter = None,
            Heard::Message(..) | Heard::Gone(_) => {}
        }
        (None, false)
    }

    fn send(&mut self, command: &str, arguments: Value) -> Done<i64> {
        let adapter = self.adapter.as_mut().ok_or(ENDED)?;
        adapter.sent += 1;
        let message = json!({ "seq": adapter.sent, "type": "request", "command": command, "arguments": arguments });
        adapter.input.write_all(&wire::framed(&message)).map_err(|_| GONE)?;
        Ok(adapter.sent)
    }

    fn ask(&mut self, command: &str, arguments: Value) -> Done<Value> {
        let request = self.send(command, arguments)?;
        while self.adapter.is_some() {
            let heard = self.heard.recv().map_err(|_| GONE)?;
            let (answer, interrupted) = self.take(heard);
            if interrupted {
                // Only to build a program takes long.
                self.leave();
                self.code = INTERRUPTED;
                return Err("Interrupted.".to_string());
            }
            if let Some(mut answer) = answer.filter(|answer| answer["request_seq"] == request) {
                let why = || answer["message"].as_str().unwrap_or(GONE).to_string();
                return if answer["success"] == true { Ok(answer["body"].take()) } else { Err(why()) };
            }
        }
        Err(GONE.to_string())
    }

    fn go(&mut self, way: &str) -> Done<()> {
        let task = self.stop.as_ref().ok_or(ENDED)?.task.clone();
        self.ask(way, json!({ "threadId": task }))?;
        self.stop = None;
        self.wait(None)
    }

    /// Until the program stops or ends. `pausing`: it has been asked to stop, and whether the user has been told that it takes long.
    fn wait(&mut self, mut pausing: Option<bool>) -> Done<()> {
        loop {
            while let Some(event) = self.late.pop_front() {
                match event["event"].as_str() {
                    Some("stopped") => return self.stopped(&event["body"]),
                    Some("exited") => {
                        let code = event["body"]["exitCode"].as_u64().unwrap_or(1);
                        self.code = u8::try_from(code).unwrap_or(1);
                        self.say(&format!("The program has ended with {code}."));
                    }
                    Some("terminated") => {
                        self.leave();
                        return Ok(());
                    }
                    _ => {}
                }
            }
            if self.adapter.is_none() {
                return Err(GONE.to_string());
            }
            let heard = match pausing.filter(|told| !told) {
                None => self.heard.recv().map_err(|_| GONE)?,
                Some(_) => match self.heard.recv_timeout(PATIENCE) {
                    Ok(heard) => heard,
                    Err(_) => {
                        pausing = Some(true);
                        let then = if self.attached { "leaves" } else { "ends" };
                        self.say(&format!("The program is in a call that cannot be interrupted, and stops after it. Ctrl-C {then} the program."));
                        continue;
                    }
                },
            };
            if self.take(heard).1 {
                if pausing.is_some() {
                    self.leave();
                    self.code = INTERRUPTED;
                    self.say(if self.attached { LEFT } else { "The program was ended." });
                    return Ok(());
                }
                pausing = Some(false);
                self.send("pause", json!({ "threadId": 1 }))?;
            }
        }
    }

    fn stopped(&mut self, body: &Value) -> Done<()> {
        self.look(&body["threadId"])?;
        if body["reason"] == "exception" {
            let error = self.ask("exceptionInfo", json!({ "threadId": body["threadId"] }))?;
            let (ty, text) = (error["exceptionId"].as_str().unwrap_or_default(), error["details"]["message"].as_str().unwrap_or_default());
            let what = body["description"].as_str().unwrap_or_default();
            // The value of an error names its type.
            self.say(&if text.starts_with(ty) { format!("{what}: {text}") } else { format!("{what}: {ty}: {text}") });
        }
        if body["reason"] != "exception" && let Some(what) = body["description"].as_str() {
            self.say(&format!("{what}."));
        }
        for id in body["hitBreakpointIds"].as_array().into_iter().flatten() {
            if let Some(number) = self.breakpoints.iter().find(|breakpoint| breakpoint.id == *id).map(|breakpoint| breakpoint.number) {
                self.say(&format!("Breakpoint {number}"));
            }
        }
        self.here()
    }

    /// Look at a task: at its innermost action that is the program's own, or else at the innermost.
    fn look(&mut self, task: &Value) -> Done<()> {
        let frames = self.ask("stackTrace", json!({ "threadId": task }))?["stackFrames"].as_array().cloned().unwrap_or_default();
        let frame = frames.iter().position(|frame| frame["presentationHint"].is_null()).unwrap_or(0);
        self.stop = Some(Stopped { task: task.clone(), frames, frame });
        Ok(())
    }

    fn tasks(&mut self) -> Done<()> {
        let looked = self.stop.as_ref().ok_or(ENDED)?.task.clone();
        let threads = self.ask("threads", json!({}))?;
        let lines: Vec<String> = threads["threads"].as_array().into_iter().flatten().map(|thread| {
            format!("{} {} {}", if thread["id"] == looked { '>' } else { ' ' }, thread["id"], thread["name"].as_str().unwrap_or_default())
        }).collect();
        self.say(&lines.join("\n"));
        Ok(())
    }

    fn task(&mut self, number: &str) -> Done<()> {
        self.stop.as_ref().ok_or(ENDED)?;
        let number: u64 = number.parse().map_err(|_| "Name a task by its number: `tasks` lists them.")?;
        self.look(&number.into())?;
        self.here()
    }

    /// The action that is looked at, and its line; the task too when it is not the first.
    fn here(&mut self) -> Done<()> {
        let frame = self.current()?.clone();
        let task = self.stop.as_ref().filter(|stop| stop.task != 1).map_or_else(String::new, |stop| format!("task {}: ", stop.task));
        let (name, line) = (frame["name"].as_str().unwrap_or_default(), frame["line"].as_u64().unwrap_or(0) as usize);
        let Some(path) = frame["source"]["path"].as_str() else {
            self.say(&format!("The program {name}."));
            return Ok(());
        };
        self.say(&format!("{task}{name}, {}:{line}", short(path)));
        let text = self.lines(path)?.get(line.wrapping_sub(1)).cloned().unwrap_or_default();
        self.say(&format!("{line:>5} > {text}"));
        Ok(())
    }

    fn current(&self) -> Done<&Value> {
        let stop = self.stop.as_ref().ok_or(ENDED)?;
        stop.frames.get(stop.frame).ok_or_else(|| "The task has no action in progress.".to_string())
    }

    fn lines(&mut self, path: &str) -> Done<Vec<String>> {
        if !self.sources.contains_key(path) {
            let source = self.ask("source", json!({ "source": { "path": path }, "sourceReference": 0 }))?;
            let lines = source["content"].as_str().unwrap_or_default().lines().map(str::to_string).collect();
            self.sources.insert(path.to_string(), lines);
        }
        Ok(self.sources[path].clone())
    }

    fn stack(&mut self) -> Done<()> {
        let stop = self.stop.as_ref().ok_or(ENDED)?;
        let lines: Vec<String> = stop.frames.iter().enumerate().map(|(index, frame)| {
            let at = frame["source"]["path"].as_str().map_or_else(String::new, |path| format!("  {}:{}", short(path), frame["line"]));
            format!("{} {index} {}{at}", if index == stop.frame { '>' } else { ' ' }, frame["name"].as_str().unwrap_or_default())
        }).collect();
        self.say(&lines.join("\n"));
        Ok(())
    }

    fn frame(&mut self, number: &str) -> Done<()> {
        let stop = self.stop.as_mut().ok_or(ENDED)?;
        if !number.is_empty() {
            let last = stop.frames.len() - 1;
            stop.frame = number.parse().ok().filter(|&number| number <= last).ok_or_else(|| format!("The stack has the actions 0 to {last}."))?;
        }
        self.here()
    }

    fn variables(&mut self) -> Done<()> {
        let id = self.current()?["id"].clone();
        let scopes = self.ask("scopes", json!({ "frameId": id }))?;
        let number = scopes["scopes"][0]["variablesReference"].clone();
        if number.is_null() {
            return Err(super::values::NOBODY.to_string());
        }
        self.holds(&number, "No variable has a value here.")
    }

    /// Print what the adapter has under `number`.
    fn holds(&mut self, number: &Value, none: &str) -> Done<()> {
        let all = self.ask("variables", json!({ "variablesReference": number }))?;
        let lines: Vec<String> = all["variables"].as_array().into_iter().flatten().map(|variable| {
            let text = |name: &str| variable[name].as_str().unwrap_or_default();
            let ty = if text("type").is_empty() { String::new() } else { format!(" is {}", text("type")) };
            format!("{}{ty} = {}", text("name"), text("value"))
        }).collect();
        self.say(&if lines.is_empty() { none.to_string() } else { lines.join("\n") });
        Ok(())
    }

    fn work_out(&mut self, expression: &str) -> Done<Value> {
        if expression.is_empty() {
            return Err("Write what to show after it: `print order.total`.".to_string());
        }
        let id = self.current()?["id"].clone();
        self.ask("evaluate", json!({ "expression": expression, "frameId": id, "context": "repl" }))
    }

    fn print(&mut self, expression: &str) -> Done<()> {
        let value = self.work_out(expression)?;
        self.say(value["result"].as_str().unwrap_or_default());
        Ok(())
    }

    fn parts(&mut self, expression: &str) -> Done<()> {
        let value = self.work_out(expression)?;
        match &value["variablesReference"] {
            number if *number == 0 => Err(format!("{} has no parts.", value["result"].as_str().unwrap_or_default())),
            number => self.holds(number, ""),
        }
    }

    fn source(&mut self, line: &str) -> Done<()> {
        let frame = self.current()?.clone();
        let (path, at) = (frame["source"]["path"].as_str().ok_or("There is no line here.")?, frame["line"].as_u64().unwrap_or(0) as usize);
        let middle = if line.is_empty() { at } else { line.parse().map_err(|_| format!("`{line}` is no line."))? };
        let lines = self.lines(path)?;
        let real = std::fs::canonicalize(path).unwrap_or_default();
        let marked = |line: usize| self.breakpoints.iter().any(|breakpoint| matches!(&breakpoint.place, Place::Line(file, at) if *at as usize == line && *file == real));
        let first = middle.saturating_sub(AROUND).max(1);
        let shown: Vec<String> = lines.iter().enumerate().skip(first - 1).take(middle + AROUND + 1 - first.min(middle + AROUND)).map(|(index, text)| {
            let line = index + 1;
            format!("{line:>5} {}{} {text}", if marked(line) { '*' } else { ' ' }, if line == at { '>' } else { ' ' })
        }).collect();
        if shown.is_empty() {
            return Err(format!("{} has {} lines.", short(path), lines.len()));
        }
        self.say(&shown.join("\n"));
        Ok(())
    }

    fn errors(&mut self, asked: &str) -> Done<()> {
        let (which, types) = asked.split_once(char::is_whitespace).unwrap_or((asked, ""));
        let filters = match which {
            "all" => json!({ "filters": [UNCAUGHT], "filterOptions": [{ "filterId": RAISED, "condition": types }] }),
            "uncaught" => json!({ "filters": [], "filterOptions": [{ "filterId": UNCAUGHT, "condition": types }] }),
            "none" if types.is_empty() => json!({ "filters": [] }),
            _ => return Err("Write `errors all`, `errors uncaught` or `errors none`, and after the first two the types they are for: `errors all Missing, NativeFailure`, or `!Missing` for all others.".to_string()),
        };
        if self.adapter.is_some() {
            let answer = self.ask("setExceptionBreakpoints", filters.clone())?;
            let wrong = answer["breakpoints"].as_array().into_iter().flatten().find_map(|one| one["message"].as_str());
            if let Some(why) = wrong.map(str::to_string) {
                let before = self.filters.clone();
                self.ask("setExceptionBreakpoints", before)?;
                return Err(why);
            }
        }
        self.filters = filters;
        Ok(())
    }

    fn add(&mut self, asked: &str) -> Done<()> {
        let split = |text: &str, word: &str| match text.split_once(word) {
            Some((text, rest)) => (text.to_string(), Value::from(rest.trim())),
            None => (text.to_string(), Value::Null),
        };
        // A message may hold anything, so it is last and is looked for first.
        let (asked, message) = split(asked, " log ");
        let (asked, hits) = split(&asked, " hits ");
        let (place, condition) = split(&asked, " if ");
        let place = self.place(place.trim())?;
        self.numbered += 1;
        let number = self.numbered;
        self.breakpoints.push(Breakpoint { number, place: place.clone(), wants: json!({ "condition": condition, "hitCondition": hits, "logMessage": message }), id: Value::Null });
        if self.adapter.is_none() {
            return self.list_breakpoints();
        }
        if let Some((_, why)) = self.set(&place)?.into_iter().find(|(wrong, _)| *wrong == number) {
            self.breakpoints.retain(|breakpoint| breakpoint.number != number);
            self.numbered -= 1;
            return Err(why);
        }
        if let Some(breakpoint) = self.breakpoints.last() {
            let line = format!("Breakpoint {}", describe(breakpoint));
            self.say(&line);
        }
        Ok(())
    }

    /// `12`, `shop.ok:12` or the name of an action.
    fn place(&self, text: &str) -> Done<Place> {
        let (file, line) = match text.rsplit_once(':') {
            Some((file, line)) if line.parse::<u32>().is_ok() => (Some(file), line),
            _ => (None, text),
        };
        let Ok(line) = line.parse() else { return Ok(Place::Action(text.to_string())) };
        let path = match file {
            // That of the action that is looked at; before a start, the program's.
            None => {
                let looked = self.current().ok().and_then(|frame| frame["source"]["path"].as_str());
                let path = looked.or_else(|| self.launch["program"][0].as_str()).ok_or("Name the file too: `break shop.ok:12`.")?;
                std::fs::canonicalize(path)
            }
            Some(file) => std::fs::canonicalize(file).or_else(|error| match self.launch["project"].as_str() {
                Some(project) => std::fs::canonicalize(Path::new(project).join(file)),
                None => Err(error),
            }),
        };
        path.map(|path| Place::Line(path, line)).map_err(|error| format!("{}: {error}", file.unwrap_or("the program")))
    }

    /// Tell the adapter all breakpoints that go with `place`, those of its file or those on actions; the numbers of those it refuses.
    fn set(&mut self, place: &Place) -> Done<Vec<(usize, String)>> {
        let mut asked = Vec::new();
        for breakpoint in self.breakpoints.iter().filter(|breakpoint| together(&breakpoint.place, place)) {
            let mut wants = breakpoint.wants.clone();
            match &breakpoint.place {
                Place::Line(_, line) => wants["line"] = (*line).into(),
                Place::Action(name) => wants["name"] = name.as_str().into(),
            }
            asked.push(wants);
        }
        let answer = match place {
            Place::Line(file, _) => self.ask("setBreakpoints", json!({ "source": { "path": file }, "breakpoints": asked }))?,
            Place::Action(_) => self.ask("setFunctionBreakpoints", json!({ "breakpoints": asked }))?,
        };
        let mut wrong = Vec::new();
        let set = self.breakpoints.iter_mut().filter(|breakpoint| together(&breakpoint.place, place));
        for (breakpoint, answer) in set.zip(answer["breakpoints"].as_array().into_iter().flatten()) {
            breakpoint.id = answer["id"].clone();
            match (&mut breakpoint.place, answer["line"].as_u64()) {
                _ if answer["verified"] != true => wrong.push((breakpoint.number, answer["message"].as_str().unwrap_or_default().to_string())),
                // Where nothing begins on a line it is on the one below.
                (Place::Line(_, line), Some(at)) => *line = at as u32,
                _ => {}
            }
        }
        Ok(wrong)
    }

    fn delete(&mut self, number: &str) -> Done<()> {
        let found = number.parse().ok().and_then(|number: usize| self.breakpoints.iter().position(|breakpoint| breakpoint.number == number));
        let breakpoint = self.breakpoints.remove(found.ok_or("Name a breakpoint by its number: `break` lists them.")?);
        if self.adapter.is_some() {
            self.set(&breakpoint.place)?;
        }
        Ok(())
    }

    fn list_breakpoints(&mut self) -> Done<()> {
        let lines: Vec<String> = self.breakpoints.iter().map(describe).collect();
        self.say(&if lines.is_empty() { "There are no breakpoints.".to_string() } else { lines.join("\n") });
        Ok(())
    }
}

/// A client tells all breakpoints of a file at once, and all on actions.
fn together(a: &Place, b: &Place) -> bool {
    match (a, b) {
        (Place::Line(a, _), Place::Line(b, _)) => a == b,
        (Place::Action(_), Place::Action(_)) => true,
        _ => false,
    }
}

/// `2 shop.ok:12 if n > 3`, as `break` takes it.
fn describe(breakpoint: &Breakpoint) -> String {
    let place = match &breakpoint.place {
        Place::Line(file, line) => format!("{}:{line}", short(&file.to_string_lossy())),
        Place::Action(name) => name.clone(),
    };
    let wants = [("if", "condition"), ("hits", "hitCondition"), ("log", "logMessage")];
    let wants = wants.iter().filter_map(|(word, name)| breakpoint.wants[name].as_str().map(|text| format!(" {word} {text}")));
    format!("{} {place}{}", breakpoint.number, wants.collect::<String>())
}

/// `path` from the current directory when it is in it.
fn short(path: &str) -> String {
    let directory = std::env::current_dir().and_then(std::fs::canonicalize).unwrap_or_default();
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.into());
    real.strip_prefix(&directory).map_or_else(|_| path.to_string(), |path| path.to_string_lossy().into_owned())
}
