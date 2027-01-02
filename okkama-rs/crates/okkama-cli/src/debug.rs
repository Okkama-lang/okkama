//! `okkama debug --dap` (#1870): a debug adapter, the program an editor starts to debug another. It speaks the Debug Adapter
//! Protocol on standard input and output and runs the program in this process.
//!
//! One thread answers the client. Everything it waits for comes through one queue, [`Event`]: requests, what the program
//! writes, its stops and its end. So what a program has written before it stops reaches the client before the stop does.

mod breakpoints;
mod endpoint;
mod launch;
mod streams;
pub mod terminal;
mod terms;
mod values;
mod wire;

use breakpoints::{Asked, Breakpoint, Filters, Said, Types, Wants, Watch};
use crate::{EXIT_DIAGNOSTICS, EXIT_IO, EXIT_TEST_RUN, Outcome, core_described, with_trace};
use endpoint::{Endpoint, Found};
use launch::{Built, Launch, Run};
use okkama_compiler::commands::debugger::{self, At, Debugged, Nowhere};
use okkama_compiler::ir::Module;
use okkama_runtime_core::stdout::{self, Buffered};
use serde_json::{Value, json};
use sparrow_core::debug::{Back, Hold, Reason, Session, Stop, Task, Way, session};
use sparrow_core::{Error, Uncaught, test_report::TestReport};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};
use streams::Streams;
use values::Values;
use wire::{Client, Request};

pub const HELP: &str = "okkama debug — the debugger, in a terminal and for editors

USAGE:
    okkama debug [OPTIONS] FILE [FILE.ok...] [ARGS...]
    okkama debug --project DIR [OPTIONS] [ARGS...]
    okkama debug --listen [--wait] [OPTIONS] FILE [ARGS...]
    okkama debug --attach [PROCESS] | --list
    okkama debug --dap

OPTIONS:
    -t, --tests     Debug the tests of the file, not its main
    --filter TEXT   With -t: only the tests with TEXT in their names
    --input FILE    What the program reads from standard input; else nothing
    --cwd DIR       The program's directory
    --app NAME      With --project: which app, when it has several
    --history N     How many of the last statements `back` can look at: 10000; 0 none
    --listen        Run the program here, and let debuggers come and go
    --wait          With --listen: it starts when the first debugger has come
    --attach [N]    Debug the program of process N, or the only one that listens
    --list          Show the programs that listen: process and file

The program stops before its first statement and waits for commands:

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

Looking back undoes nothing: it shows the stack and the variables as they were.
Steps and continue go forward again to where the program stands, and on.

What the program writes is printed between them. Commands can also come from a
pipe. The debugger ends with the program's exit status.

A program started with --listen runs with its own input and output, and can be
debugged from another terminal or an editor, by one debugger at a time.
--attach stops it, and `quit` leaves it: its breakpoints are gone and it goes
on. Only its own user on the same machine can attach, through a socket in
$XDG_RUNTIME_DIR/okkama-debug or the temporary directory. No other program can
be attached to: `okkama run` is not prepared for a debugger.

With --dap it speaks the Debug Adapter Protocol on standard input and output: an editor
starts it, launches one program in it, sets breakpoints, steps, and shows the
stack and the variables. The program's own code runs on the interpreter
without optimizations: its loops and calls are 20 to 190 times slower than in
`okkama run`. Most of std is compiled as there, but not while errors stop the
program where they arise. What it prints comes to the editor as output.

LAUNCH ARGUMENTS (one of `program` and `project` is required):
    program       The file to run, or a list: the files of one module
    project       The directory of a Blade project: its generated modules,
                  packages and native libraries are made ready. Without
                  `program`, or with its entry as one, its args and env hold
    app           Which app of the project, when it has several
    args          The program's arguments, a list
    cwd           Its directory; the project's when there is one
    env           Variables to add to its environment; null removes one
    input         A file to read standard input from; empty without it
    tests         true: run the tests of `program`, not its main
    filter        With `tests`: only those whose names contain one of these
    stopOnEntry   true: stop before the first statement
    history       How many of the last statements are kept to step back to:
                  10000 without it. 0 for none makes short loops twice as fast
    noDebug       true: run as `okkama run` does, without stops

ATTACH ARGUMENTS:
    process       The process of a program started with --listen; without it
                  the only one there is
    stopOnAttach  true: stop it when the client is configured
A client that disconnects leaves the program running, with terminateDebuggee
it ends it.

A breakpoint on a line where no statement begins moves to the next one below
it in the same block. A breakpoint may have a condition (`n > 3`), a hit count
(`5`, `>= 5`, `% 5` for each fifth time) or a message (`n is {n}`), which is
written without a stop, and it may be on an action by the name the stack gives
it: main, Order.total, Order.new. Conditions, messages, watches and the
console know names, constants, fields, items, literals, operators, size(),
length() and number conversions. They run nothing of the program.

The debugger shows std in the stack and steps over it.
An error that nothing catches stops the program once more when it has ended:
the stack shows the way the error took, without variables. The editor's filter
Every Error stops where an error arises, with the variables, also when it is
caught later. The condition of a filter is the types it is for: `Missing,
NativeFailure`, or `!Missing` for all others.

Each task is a thread, with the actions that wait for each other as its
stack. All of them stop together. A step stays in its task, and past the end
of the task it goes on where the task is awaited.

A pause also stops a program that waits for a timer, a socket or an answer.
Inside a native call the program stops when the call returns. Actions that run in another process are not debugged, and a debugged server cannot
start worker processes (`Prefork`): it serves from one.
";

/// The filters of errors: where one arises, and the end of the program with one.
const RAISED: &str = "raised";
const UNCAUGHT: &str = "uncaught";
/// What the condition of a filter is.
const TYPES: &str = "The types of errors to stop at: Missing, NativeFailure. All others: !Missing";
const OVER: &str = "The program has ended, so its variables are gone. The stack is the way the error took.";
const BEFORE: &str = "Step Back shows what there was before it.";

/// How many statements a program remembers when nobody says.
pub const REMEMBERED: usize = 10_000;
const FORGETS: &str = "The program was started to remember nothing (`history`: 0).";
const PAST: &str = "Looking back";
const EARLIEST: &str = "Looking back: nothing before this is remembered";

const GONE: &str = "The program has gone.";
const PLAIN: &str = "The program runs without a debugger.";
const STD: &str = "The debugger does not stop in std.";
/// What the breakpoints on actions are kept under. No file has this name.
const ACTIONS: &str = "";

/// How long a program may take to end when it is told to. One inside a native call may not hear it.
const PATIENCE: Duration = Duration::from_secs(1);
/// What a run that was told to end ends with.
const INTERRUPTED: u8 = 130;
/// How much may wait for the client before who sends it waits too.
const QUEUE: usize = 64;

pub fn run() -> ExitCode {
    let (events, inbox) = sync_channel(QUEUE);
    let taken = streams::take(&events).and_then(|(requests, answers, streams)| {
        let events = events.clone();
        std::thread::Builder::new().name("okkama-requests".into()).spawn(move || {
            let mut input = BufReader::new(requests);
            loop {
                let (event, last) = match wire::read(&mut input) {
                    Ok(Some(message)) => match Request::of(message) {
                        Some(request) => (Event::Request(request), false),
                        None => continue,
                    },
                    Ok(None) => (Event::Closed(None), true),
                    Err(error) => (Event::Closed(Some(error)), true),
                };
                if events.send(event).is_err() || last {
                    return;
                }
            }
        })?;
        Ok((Client::new(answers), streams))
    });
    let (client, streams) = match taken {
        Ok(taken) => taken,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "okkama debug: {error}");
            return ExitCode::from(EXIT_IO);
        }
    };
    // Nothing the program writes waits for a full block.
    let _ = stdout::write_through();
    let mut adapter = Adapter { client, events, inbox, early: VecDeque::new(), streams: Some(streams) };
    if let Some((request, built)) = adapter.launched() {
        let Built { module, run, paused, plain, history } = built;
        let mut running = Running::new(&mut adapter, &module, run, paused, plain, history);
        running.remember(history);
        running.serve(&request);
    }
    ExitCode::SUCCESS
}

/// `okkama debug --listen` (#1877): run the program in this terminal, and let debuggers come and go. With `waits` it starts when the first
/// has come.
fn listen(launch: Launch, waits: bool) -> ExitCode {
    let (events, inbox) = sync_channel(QUEUE);
    let fails = |code: u8, why: &str| {
        let _ = writeln!(std::io::stderr(), "{}", why.trim_end());
        ExitCode::from(code)
    };
    let program = launch.name();
    let Built { module, run, history, .. } = match launch.build() {
        Ok(built) => built,
        Err(report) => return fails(EXIT_DIAGNOSTICS, &report),
    };
    let endpoint = match Endpoint::open(&program, &events) {
        Ok(endpoint) => endpoint,
        Err(why) => return fails(EXIT_IO, &format!("okkama debug: no debugger could attach: {why}")),
    };
    // As when it is launched: a stop or a debugger's message shows nothing that is not out yet.
    let _ = stdout::write_through();
    let process = std::process::id();
    let _ = writeln!(std::io::stderr(), "okkama debug: process {process} {}: okkama debug --attach {process}", if waits { "waits for a debugger" } else { "can be debugged" });
    let mut adapter = Adapter { client: Client::nobody(), events, inbox, early: VecDeque::new(), streams: None };
    ExitCode::from(Running::new(&mut adapter, &module, run, false, false, history).listen(endpoint, waits))
}

/// What the adapter waits for.
enum Event {
    Request(Request),
    /// Another client has come, to a program that listens.
    Joined(Client),
    /// The program that this adapter is attached to says something, or has gone.
    Far(Option<Value>),
    /// No request follows; why, when the client did not just close its end.
    Closed(Option<String>),
    Output { category: &'static str, text: String },
    /// A breakpoint has something to say.
    Said(Said),
    Built(Result<Box<Built>, String>),
    /// The session has a stop.
    Stopped,
    Ended(Ended),
}

/// How a run ended.
enum Ended {
    Program(Result<Result<i64, (Error, Option<Uncaught>)>, Error>),
    Tests(Result<TestReport, Error>),
}

struct Adapter {
    client: Client,
    events: SyncSender<Event>,
    inbox: Receiver<Event>,
    /// Requests that came before the program was built.
    early: VecDeque<Request>,
    /// Those of a program that was launched. One that listens has its own.
    streams: Option<Arc<Streams>>,
}

impl Adapter {
    /// The launched program and the request to answer; `None` when the client left without one.
    fn launched(&mut self) -> Option<(Request, Built)> {
        let mut building = None;
        loop {
            match self.inbox.recv().ok()? {
                Event::Request(request) => match request.command.as_str() {
                    "initialize" if ["linesStartAt1", "columnsStartAt1"].iter().any(|counts| request.arguments[counts] == false) => {
                        self.client.refuse(&request, "okkama debug counts lines and columns from 1.");
                    }
                    "initialize" => self.client.answer(&request, json!({
                        "supportsConfigurationDoneRequest": true,
                        "supportsTerminateRequest": true,
                        "supportTerminateDebuggee": true,
                        "supportsStepBack": true,
                        "supportsExceptionInfoRequest": true,
                        "supportsConditionalBreakpoints": true,
                        "supportsHitConditionalBreakpoints": true,
                        "supportsLogPoints": true,
                        "supportsFunctionBreakpoints": true,
                        "supportsEvaluateForHovers": true,
                        "supportsExceptionFilterOptions": true,
                        "exceptionBreakpointFilters": [{
                            "filter": RAISED, "label": "Every Error", "default": false,
                            "description": "Stops where an error arises, also one that is caught later, with the variables of each action.",
                            "supportsCondition": true, "conditionDescription": TYPES,
                        }, {
                            "filter": UNCAUGHT, "label": "Uncaught Errors", "default": true,
                            "description": "Stops when the program or a test ends with an error. It is over then: the stack is there, and no variables. Step Back shows what there was before.",
                            "supportsCondition": true, "conditionDescription": TYPES,
                        }],
                    })),
                    "disconnect" => {
                        self.client.answer(&request, json!({}));
                        return None;
                    }
                    _ if building.is_some() => self.early.push_back(request),
                    "launch" => match Launch::read(&request.arguments) {
                        Ok(launch) => {
                            let events = self.events.clone();
                            // Its output comes here meanwhile.
                            std::thread::spawn(move || {
                                let _ = events.send(Event::Built(launch.build().map(Box::new)));
                            });
                            building = Some(request);
                        }
                        Err(why) => self.client.refuse(&request, &format!("launch: {why}")),
                    },
                    "attach" => match process(&request.arguments).and_then(endpoint::find) {
                        Ok(found) => {
                            self.relay(&request, found);
                            return None;
                        }
                        Err(why) => self.client.refuse(&request, &why),
                    },
                    _ => self.client.refuse(&request, "No program has been launched."),
                },
                Event::Output { category, text } => self.output(category, &text),
                Event::Built(Ok(built)) => return building.map(|request| (request, *built)),
                Event::Built(Err(report)) => {
                    self.output("stderr", &format!("{}\n", report.trim_end()));
                    if let Some(request) = building.take() {
                        self.client.refuse(&request, report.lines().next().unwrap_or("The program cannot be built."));
                    }
                }
                Event::Closed(why) => {
                    self.complain(why);
                    return None;
                }
                Event::Said(_) | Event::Stopped | Event::Ended(_) | Event::Joined(_) | Event::Far(_) => {}
            }
        }
    }

    /// Pass on what the client and the program it is attached to say to each other, until one of them goes.
    fn relay(&mut self, attach: &Request, Found { stream: mut far, .. }: Found) {
        let Ok(mut program) = far.get_ref().try_clone() else { return self.client.refuse(attach, GONE) };
        let events = self.events.clone();
        std::thread::spawn(move || {
            while let Ok(Some(message)) = wire::read(&mut far) {
                if events.send(Event::Far(Some(message))).is_err() {
                    return;
                }
            }
            let _ = events.send(Event::Far(None));
        });
        // What is not taken is answered by the end of the connection.
        let tell = |program: &mut UnixStream, request: &Request| drop(program.write_all(&wire::framed(&request.message())));
        tell(&mut program, attach);
        let (mut asked, mut gone, mut over) = (vec![attach.message()], false, false);
        while let Ok(event) = self.inbox.recv() {
            match event {
                Event::Request(request) if gone => {
                    if request.command == "disconnect" {
                        return self.client.answer(&request, json!({}));
                    }
                    self.client.refuse(&request, GONE);
                }
                Event::Request(request) => {
                    asked.push(request.message());
                    tell(&mut program, &request);
                }
                Event::Far(Some(message)) => {
                    asked.retain(|request| message["type"] != "response" || request["seq"] != message["request_seq"]);
                    over |= message["event"] == "terminated";
                    let left = message["type"] == "response" && message["command"] == "disconnect";
                    self.client.send(message);
                    if left {
                        return;
                    }
                }
                Event::Far(None) => {
                    gone = true;
                    for request in std::mem::take(&mut asked).into_iter().filter_map(Request::of) {
                        if request.command == "disconnect" {
                            return self.client.answer(&request, json!({}));
                        }
                        self.client.refuse(&request, GONE);
                    }
                    if !std::mem::replace(&mut over, true) {
                        self.client.event("terminated", json!({}));
                    }
                }
                Event::Output { category, text } => self.output(category, &text),
                Event::Closed(_) => return,
                _ => {}
            }
        }
    }

    fn output(&mut self, category: &str, text: &str) {
        if self.streams.is_none() && category == "stderr" {
            let _ = std::io::stderr().write_all(text.as_bytes());
        }
        self.client.event("output", json!({ "category": category, "output": text }));
    }

    fn say(&mut self, said: &Said) {
        let mut body = json!({ "category": "console", "output": said.text });
        if let Some((path, line)) = &said.source {
            body["source"] = json!({ "name": file_name(path), "path": path });
            body["line"] = (*line).into();
        }
        self.client.event("output", body);
    }

    fn complain(&mut self, why: Option<String>) {
        if let Some(why) = why {
            self.output("important", &format!("okkama debug: {why}\n"));
        }
    }

    /// The next event, or `None` at `deadline`.
    fn next(&mut self, deadline: Option<Instant>) -> Option<Event> {
        if let Some(request) = self.early.pop_front() {
            return Some(Event::Request(request));
        }
        let Some(deadline) = deadline else { return self.inbox.recv().ok() };
        // Also when there is always another.
        if Instant::now() >= deadline {
            return None;
        }
        self.inbox.recv_timeout(deadline.saturating_duration_since(Instant::now())).ok()
    }
}

/// The source files of a program, as it names them and as the client does.
struct Files {
    names: HashMap<PathBuf, String>,
    /// The path a client gave for a file: another path of the same file is another file to it.
    paths: HashMap<String, String>,
    /// Those a debugger stops in: all but the files of std, and of std the one that was launched.
    shown: HashSet<String>,
    /// Those the client has been told have changed.
    changed: HashSet<String>,
}

impl Files {
    fn new(module: &Module) -> Self {
        let real = |name: &str| std::fs::canonicalize(name).unwrap_or_else(|_| name.into());
        let stdlib = std::fs::canonicalize(crate::stdlib_dir()).ok();
        let (mut names, mut shown) = (HashMap::new(), HashSet::new());
        for (index, source) in module.debug.sources.iter().enumerate() {
            let Some(source) = source else { continue };
            let path = real(source.name());
            if index >= module.debug.first_root || !stdlib.as_ref().is_some_and(|stdlib| path.starts_with(stdlib)) {
                shown.insert(source.name().to_string());
            }
            names.insert(path, source.name().to_string());
        }
        Self { names, paths: HashMap::new(), shown, changed: HashSet::new() }
    }

    /// The program's name for the file a client calls `path`.
    fn name(&self, path: &str) -> Option<&String> {
        self.names.get(&std::fs::canonicalize(path).ok()?)
    }

    fn path(&self, name: &str) -> String {
        let own = || std::path::absolute(name).map_or_else(|_| name.to_string(), |path| path.to_string_lossy().into_owned());
        self.paths.get(name).cloned().unwrap_or_else(own)
    }
}

/// A launched program.
struct Running<'a> {
    adapter: &'a mut Adapter,
    module: &'a Module,
    debugged: Debugged<'a>,
    files: Files,
    /// `None`: it runs without a debugger.
    session: Option<Session>,
    /// Until the client has configured it.
    waiting: Option<(Run, Option<Hold>)>,
    /// Of each file, and those on actions under no name.
    breakpoints: HashMap<String, Vec<Arc<Breakpoint>>>,
    /// How many breakpoints there have been.
    numbered: u64,
    watch: Arc<Watch>,
    /// Where it stands now.
    stop: Option<Stop>,
    /// All tasks there, once the client has asked about them, and as it knows them.
    tasks: Option<Vec<Task>>,
    threads: Vec<Value>,
    values: Values,
    /// The first stop is the one a launch with `stopOnEntry` asked for.
    entry: bool,
    interrupt: Option<Arc<AtomicBool>>,
    /// It has been told to end.
    ending: bool,
    over: bool,
    /// The client leaves: with the request to answer, if it said so.
    leaving: Option<Option<Request>>,
    deadline: Option<Instant>,
    /// Of a program that debuggers attach to.
    endpoint: Option<Endpoint>,
    /// How many statements it remembers while a debugger is there.
    history: usize,
    /// The client that attaches wants it to stop.
    halts: bool,
    /// What the program has ended with.
    code: u8,
}

type Answer = Result<Value, String>;

impl<'a> Running<'a> {
    fn new(adapter: &'a mut Adapter, module: &'a Module, run: Run, paused: bool, plain: bool, history: usize) -> Self {
        let files = Files::new(module);
        let debugged = Debugged::new(module, |source| files.shown.contains(source.name()));
        let watch = Arc::new(Watch::default());
        let (session, hold) = if plain { (None, None) } else {
            let (session, hold) = session(debugged.stops(), paused);
            let (events, streams) = (adapter.events.clone(), adapter.streams.clone());
            let hold = hold.on_stop(move || {
                let _ = stdout::flush_with_logs();
                streams.as_ref().inspect(|streams| streams.drain(false));
                let _ = events.send(Event::Stopped);
            });
            let (looked, events, streams) = (watch.clone(), adapter.events.clone(), adapter.streams.clone());
            let hold = hold.on_breakpoint(move |stopped| looked.stops(stopped, |said| {
                // After what the program has written before it.
                let _ = stdout::flush_with_logs();
                streams.as_ref().inspect(|streams| streams.drain(false));
                let _ = events.send(Event::Said(said));
            }));
            let looked = watch.clone();
            let hold = hold.on_error(move |error, reason| looked.heeds(error, reason));
            // For a client that sends no filters.
            session.errors(false, true);
            (Some(session), Some(hold))
        };
        let interrupt = run.limits.interrupt.clone();
        Self {
            adapter, module, debugged, files, session, waiting: Some((run, hold)), breakpoints: HashMap::new(), numbered: 0, watch, stop: None, tasks: None, threads: Vec::new(), values: Values::default(),
            entry: paused, interrupt, ending: false, over: false, leaving: None, deadline: None,
            endpoint: None, history, halts: false, code: INTERRUPTED,
        }
    }

    fn serve(&mut self, launch: &Request) {
        self.adapter.client.answer(launch, json!({}));
        self.adapter.client.event("initialized", json!({}));
        loop {
            if self.over && let Some(request) = &self.leaving {
                if let Some(request) = request {
                    self.adapter.client.answer(request, json!({}));
                }
                return;
            }
            match self.adapter.next(self.deadline) {
                Some(Event::Request(request)) => self.request(request),
                Some(Event::Output { category, text }) => self.adapter.output(category, &text),
                Some(Event::Said(said)) => self.adapter.say(&said),
                Some(Event::Stopped) => self.stopped(),
                Some(Event::Ended(ended)) => self.ended(ended),
                Some(Event::Closed(why)) => {
                    self.adapter.complain(why);
                    self.leaving = Some(None);
                    self.end();
                }
                // It is in a native call and has not heard. The process ends with the client's next word.
                None => self.finish(None),
                Some(Event::Built(_) | Event::Joined(_) | Event::Far(_)) => {}
            }
        }
    }

    /// Run while debuggers come and go; what the program ends with.
    fn listen(mut self, endpoint: Endpoint, waits: bool) -> u8 {
        self.endpoint = Some(endpoint);
        self.errors(false);
        if !waits && let Err(why) = self.start() {
            self.adapter.output("stderr", &format!("okkama debug: {why}\n"));
            return EXIT_IO;
        }
        while !self.over {
            match self.adapter.next(self.deadline) {
                Some(Event::Joined(client)) => self.adapter.client = client,
                // Nothing that came after a client has left.
                Some(Event::Request(request)) if self.adapter.client.is_there() => self.request(request),
                Some(Event::Closed(_)) => {
                    self.part();
                    self.endpoint.as_ref().inspect(|endpoint| endpoint.free());
                }
                Some(Event::Said(said)) => self.adapter.say(&said),
                Some(Event::Stopped) => self.stopped(),
                Some(Event::Ended(ended)) => self.ended(ended),
                None => self.finish(None),
                Some(_) => {}
            }
        }
        if let Some(Some(request)) = self.leaving.take() {
            self.adapter.client.answer(&request, json!({}));
        }
        self.code
    }

    /// The client has left: the program goes on as if there had been none.
    fn part(&mut self) {
        self.adapter.client = Client::nobody();
        self.breakpoints.clear();
        self.watch();
        self.watch.filter(Filters::default());
        self.errors(false);
        self.remember(0);
        self.files.paths.clear();
        self.files.changed.clear();
        self.halts = false;
        if self.stop.is_some() {
            let _ = self.go(Way::On, &Value::Null);
        } else if let Some(session) = &self.session {
            session.forget();
        }
    }

    fn remember(&self, statements: usize) {
        self.session.as_ref().inspect(|session| session.remember(statements));
    }

    /// Which errors stop the program when no filter was sent.
    fn errors(&self, uncaught: bool) {
        self.session.as_ref().inspect(|session| session.errors(false, uncaught));
    }

    fn attached(&mut self, attach: &Request) {
        self.halts = attach.arguments["stopOnAttach"] == true;
        self.errors(true);
        self.remember(self.history);
        self.adapter.client.answer(attach, json!({}));
        for name in self.files.shown.iter().cloned().collect::<std::collections::BTreeSet<_>>() {
            self.compare(&name);
        }
        self.adapter.client.event("initialized", json!({}));
    }

    /// The client of a program that listens has said everything it wants.
    fn configured(&mut self) -> Answer {
        if self.halts && let Some(session) = &self.session {
            self.entry = self.waiting.is_some();
            session.pause();
        }
        if self.waiting.is_some() { self.start() } else { Ok(json!({})) }
    }

    fn request(&mut self, request: Request) {
        let answer = match request.command.as_str() {
            "attach" if self.endpoint.is_some() => return self.attached(&request),
            "disconnect" if self.endpoint.is_some() && request.arguments["terminateDebuggee"] != true => {
                self.adapter.client.answer(&request, json!({}));
                return self.part();
            }
            "configurationDone" if self.endpoint.is_some() => self.configured(),
            "configurationDone" => self.start(),
            "setBreakpoints" => self.set_breakpoints(&request.arguments),
            "setFunctionBreakpoints" => self.set_actions(&request.arguments),
            "setExceptionBreakpoints" => self.set_errors(&request.arguments),
            "exceptionInfo" => self.error(),
            "threads" => self.threads(),
            "stackTrace" => self.stack(&request.arguments),
            "scopes" => self.scopes(&request.arguments),
            "variables" => self.variables(&request.arguments),
            "evaluate" => self.evaluate(&request.arguments),
            "source" => self.source(&request.arguments),
            "continue" => self.go(Way::On, &request.arguments).map(|()| json!({ "allThreadsContinued": true })),
            "next" => self.go(Way::Over, &request.arguments).map(|()| json!({})),
            "stepIn" => self.go(Way::Into, &request.arguments).map(|()| json!({})),
            "stepOut" => self.go(Way::Out, &request.arguments).map(|()| json!({})),
            "stepBack" => self.back(Back::Line, &request.arguments),
            "reverseContinue" => self.back(Back::Breakpoint, &request.arguments),
            "pause" => match &self.session {
                Some(session) if !self.over => {
                    // A program that stands still has nothing to do.
                    if self.stop.is_none() {
                        session.pause();
                    }
                    Ok(json!({}))
                }
                _ => Err("There is no program to pause.".to_string()),
            },
            "terminate" => {
                self.adapter.client.answer(&request, json!({}));
                return self.end();
            }
            "disconnect" => {
                self.leaving = Some(Some(request));
                return self.end();
            }
            "launch" | "attach" => Err("One program has been launched: another needs an adapter of its own.".to_string()),
            other => Err(format!("okkama debug does not know the request {other:?}.")),
        };
        match answer {
            Ok(body) => self.adapter.client.answer(&request, body),
            Err(why) => self.adapter.client.refuse(&request, &why),
        }
    }

    /// Start the program.
    fn start(&mut self) -> Answer {
        let (run, hold) = self.waiting.take().ok_or("The program has started.")?;
        let (events, streams) = (self.adapter.events.clone(), self.adapter.streams.clone());
        let started = std::thread::Builder::new().name("okkama-debugged".into()).spawn(move || {
            let Run { bytes, arguments, workers, worker_file, limits, plan } = run;
            let ended = match (plan, hold) {
                (None, Some(hold)) => Ended::Program(sparrow_core::run_held(bytes, arguments, workers, limits, hold)),
                (None, None) => Ended::Program(sparrow_core::run_described(bytes, arguments, false, workers, limits)),
                (Some(plan), Some(hold)) => Ended::Tests(sparrow_core::run_tests_held(bytes, plan, Some(Box::new(Buffered)), workers, limits, hold)),
                (Some(plan), None) => Ended::Tests(sparrow_core::run_test_report_limited(bytes, plan, Some(Box::new(Buffered)), workers, limits)),
            };
            drop(worker_file);
            let _ = stdout::flush_with_logs();
            streams.inspect(|streams| streams.drain(true));
            let _ = events.send(Event::Ended(ended));
        });
        started.map(|_| json!({})).map_err(|error| error.to_string())
    }

    fn set_breakpoints(&mut self, arguments: &Value) -> Answer {
        let path = arguments["source"]["path"].as_str().ok_or("setBreakpoints needs the path of a source.")?;
        let name = self.files.name(path).cloned();
        if let Some(name) = &name {
            self.files.paths.insert(name.clone(), path.to_string());
            self.compare(name);
        }
        let mut before = name.as_ref().and_then(|name| self.breakpoints.remove(name)).unwrap_or_default();
        let (mut set, mut answers) = (Vec::new(), Vec::new());
        for asked in arguments["breakpoints"].as_array().into_iter().flatten() {
            let line = asked["line"].as_u64().and_then(|line| u32::try_from(line).ok()).unwrap_or(0);
            let found = match &name {
                _ if self.session.is_none() => Err(PLAIN.to_string()),
                None => Err(Nowhere::File.to_string()),
                Some(name) if !self.files.shown.contains(name) => Err(STD.to_string()),
                Some(name) => match self.debugged.breakpoint(name, line) {
                    debugger::Breakpoint::At { line, places } => Ok((line, places)),
                    debugger::Breakpoint::Nowhere(why) => Err(why.to_string()),
                },
            };
            let made = found.and_then(|(at, places)| Ok((at, self.breakpoint(&mut before, Asked::Line(line), asked, &places)?)));
            answers.push(match made {
                Ok((line, breakpoint)) => {
                    let answer = json!({ "id": breakpoint.id, "verified": true, "line": line });
                    set.push(breakpoint);
                    answer
                }
                Err(why) => json!({ "verified": false, "line": line, "message": why }),
            });
        }
        if let Some(name) = name {
            self.breakpoints.insert(name, set);
        }
        self.watch();
        Ok(json!({ "breakpoints": answers }))
    }

    /// Tell the client, once, that the file it shows is not the one the program was built from: a program that listens may be old.
    fn compare(&mut self, name: &str) {
        let built = self.module.debug.sources.iter().flatten().find(|source| source.name() == name);
        let path = self.files.names.iter().find_map(|(path, known)| (known == name).then_some(path));
        // What cannot be read is no other text.
        let differs = built.zip(path).is_some_and(|(built, path)| {
            let size = built.text().len() as u64;
            let is_file = std::fs::metadata(path).ok().filter(|found| found.is_file());
            is_file.is_some_and(|found| found.len() != size || std::fs::read(path).is_ok_and(|text| text != built.text().as_bytes()))
        });
        if differs && self.files.shown.contains(name) && self.files.changed.insert(name.to_string()) {
            self.adapter.output("console", &format!("{} has changed since the program was built: the program stops by the lines it had.\n", file_name(name)));
        }
    }

    /// The breakpoints on actions, each by the name the stack gives it.
    fn set_actions(&mut self, arguments: &Value) -> Answer {
        let mut before = self.breakpoints.remove(ACTIONS).unwrap_or_default();
        let (mut set, mut answers) = (Vec::new(), Vec::new());
        for asked in arguments["breakpoints"].as_array().ok_or("setFunctionBreakpoints needs breakpoints.")? {
            let name = asked["name"].as_str().unwrap_or_default().trim();
            let found = match self.debugged.action(name) {
                _ if self.session.is_none() => Err(PLAIN.to_string()),
                None => Err(format!("The program has no action `{name}`, or never calls it. An action is named as in the stack: main, Order.total, Order.new.")),
                Some(places) if places.is_empty() => Err(format!("The debugger does not stop in `{name}`: it is of std or has no statement.")),
                Some(places) => Ok(places),
            };
            answers.push(match found.and_then(|places| self.breakpoint(&mut before, Asked::Action(name.to_string()), asked, &places)) {
                Ok(breakpoint) => {
                    let mut answer = json!({ "id": breakpoint.id, "verified": true });
                    if let Some((path, line)) = breakpoint.source() {
                        answer["source"] = json!({ "name": file_name(path), "path": path });
                        answer["line"] = (*line).into();
                    }
                    set.push(breakpoint);
                    answer
                }
                Err(why) => json!({ "verified": false, "message": why }),
            });
        }
        self.breakpoints.insert(ACTIONS.to_string(), set);
        self.watch();
        Ok(json!({ "breakpoints": answers }))
    }

    /// The breakpoint a client asks for. A client sends all of a file when one changes: one it has sent before goes on counting.
    fn breakpoint(&mut self, before: &mut Vec<Arc<Breakpoint>>, asked: Asked, arguments: &Value, places: &[At]) -> Result<Arc<Breakpoint>, String> {
        let wants = Wants::read(arguments)?;
        if let Some(known) = before.iter().position(|breakpoint| breakpoint.is(&asked, &wants)) {
            return Ok(before.remove(known));
        }
        let made = Breakpoint::new(self.numbered + 1, asked, wants, places, &self.debugged, |name| self.files.path(name))?;
        self.numbered += 1;
        Ok(Arc::new(made))
    }

    /// Tell the program where its breakpoints are.
    fn watch(&self) {
        let all = || self.breakpoints.values().flatten();
        self.watch.set(all());
        if let Some(session) = &self.session {
            session.breakpoints(all().flat_map(|breakpoint| breakpoint.places()).collect());
        }
    }

    /// The filters of errors: some are only named, others have the types they are for.
    fn set_errors(&self, arguments: &Value) -> Answer {
        let named = arguments["filters"].as_array().ok_or("setExceptionBreakpoints needs filters.")?.iter().map(|filter| (filter, ""));
        let options = arguments["filterOptions"].as_array().into_iter().flatten();
        let all: Vec<_> = named.chain(options.map(|option| (&option["filterId"], option["condition"].as_str().unwrap_or_default()))).collect();
        if let Some((unknown, _)) = all.iter().find(|(filter, _)| *filter != RAISED && *filter != UNCAUGHT) {
            return Err(format!("okkama debug has no filter {unknown}."));
        }
        let known = |name: &str| ["RuntimeError", "Panic", "NativeFailure"].contains(&name) || self.debugged.has_type(name);
        let (mut filters, mut answers) = (Filters::default(), Vec::new());
        let (mut raised, mut uncaught) = (false, false);
        for (filter, types) in all {
            match Types::read(types, known) {
                Ok(types) => {
                    let (on, only) = if filter == RAISED { (&mut raised, &mut filters.raised) } else { (&mut uncaught, &mut filters.uncaught) };
                    (*on, *only) = (true, types);
                    answers.push(json!({ "verified": true }));
                }
                Err(why) => answers.push(json!({ "verified": false, "message": why })),
            }
        }
        self.watch.filter(filters);
        if let Some(session) = &self.session {
            session.errors(raised, uncaught);
        }
        Ok(json!({ "breakpoints": answers }))
    }

    /// The error the program has stopped at.
    fn error(&self) -> Answer {
        let stop = self.stop.as_ref().ok_or(values::RUNS)?;
        let error = stop.error.as_ref().ok_or("The program has not stopped at an error.")?;
        let uncaught = stop.reason == Reason::Uncaught;
        let end = match uncaught {
            true if self.history != 0 => format!("\n\n{OVER} {BEFORE}"),
            true => format!("\n\n{OVER}"),
            false => String::new(),
        };
        Ok(json!({
            "exceptionId": error.ty, "description": format!("{}{end}", error.text),
            "breakMode": if uncaught { "unhandled" } else { "always" },
            "details": { "typeName": error.ty, "message": error.text },
        }))
    }

    /// The text of a file as it was built: it may have changed since.
    fn source(&self, arguments: &Value) -> Answer {
        let name = arguments["source"]["path"].as_str().and_then(|path| self.files.name(path)).ok_or("The program does not use this file.")?;
        let source = self.module.debug.sources.iter().flatten().find(|source| source.name() == name);
        source.map(|source| json!({ "content": source.text() })).ok_or_else(|| "The program does not use this file.".to_string())
    }

    /// Look at what the program has passed: it stays where it is.
    fn back(&mut self, back: Back, arguments: &Value) -> Answer {
        if self.history == 0 {
            return Err(FORGETS.to_string());
        }
        let (Some(session), Some(stop)) = (&self.session, self.stop.take()) else { return Err(values::RUNS.to_string()) };
        self.values.forget();
        self.tasks = None;
        session.back(stop.number, arguments["threadId"].as_u64().unwrap_or(stop.task), back).map_err(|_| values::RUNS.to_string())?;
        Ok(json!({}))
    }

    /// A step is one of the task that the client names; the others go on too.
    fn go(&mut self, way: Way, arguments: &Value) -> Result<(), String> {
        let (Some(session), Some(stop)) = (&self.session, self.stop.take()) else { return Err(values::RUNS.to_string()) };
        self.values.forget();
        self.tasks = None;
        session.go_in(stop.number, arguments["threadId"].as_u64().unwrap_or(stop.task), way).map_err(|_| values::RUNS.to_string())
    }

    fn stopped(&mut self) {
        let Some(Ok(Some(stop))) = self.session.as_ref().map(|session| session.stop_within(Duration::ZERO)) else { return };
        if self.ending {
            return;
        }
        // Who asked for it has left meanwhile.
        if !self.adapter.client.is_there() {
            self.stop = Some(stop);
            return drop(self.go(Way::On, &Value::Null));
        }
        let reason = match stop.reason {
            Reason::Breakpoint => "breakpoint",
            Reason::Step => "step",
            Reason::Pause if self.entry => "entry",
            Reason::Pause => "pause",
            Reason::Raised | Reason::Uncaught => "exception",
            Reason::First => "step",
        };
        self.entry = false;
        let mut body = json!({ "reason": reason, "threadId": stop.task, "allThreadsStopped": true });
        if stop.reason == Reason::Pause && stop.running == 0 {
            body["description"] = "Every task waits".into();
        }
        if stop.reason == Reason::Breakpoint {
            let met = self.watch.met();
            if met.iter().all(|breakpoint| matches!(breakpoint.asked, Asked::Action(_))) {
                body["reason"] = "function breakpoint".into();
            }
            body["hitBreakpointIds"] = met.iter().map(|breakpoint| breakpoint.id).collect();
        }
        if stop.reason == Reason::First {
            body["description"] = EARLIEST.into();
        } else if stop.past {
            body["description"] = PAST.into();
        }
        if let Some(error) = &stop.error {
            body["description"] = if stop.reason == Reason::Uncaught { "Ended with an error" } else { "An error arose" }.into();
            body["text"] = error.ty.clone().into();
        }
        self.stop = Some(stop);
        self.adapter.client.event("stopped", body);
    }

    /// Tell the program to end.
    fn end(&mut self) {
        if self.waiting.take().is_some() {
            return self.finish(None);
        }
        self.ending = true;
        self.stop = None;
        self.values.forget();
        if let Some(interrupt) = &self.interrupt {
            interrupt.store(true, Ordering::Relaxed);
        }
        if let Some(session) = &self.session {
            session.end();
        }
        if !self.over {
            self.deadline.get_or_insert_with(|| Instant::now() + PATIENCE);
        }
    }

    fn ended(&mut self, ended: Ended) {
        let outcome = match ended {
            Ended::Program(result) => {
                let (outcome, uncaught) = core_described(result);
                with_trace(outcome, uncaught, |sites| okkama_compiler::commands::trace::render_trace(self.module, sites, crate::current_dir().as_deref()))
            }
            Ended::Tests(Ok(report)) => Outcome { stdout: String::new(), stderr: String::new(), code: u8::from(!report.passed()) },
            Ended::Tests(Err(error)) => Outcome::failure(format!("okkama: {}\n", error.0), EXIT_TEST_RUN),
        };
        self.finish(Some(outcome));
    }

    /// The program is over, or nobody waits for it any more.
    fn finish(&mut self, outcome: Option<Outcome>) {
        self.deadline = None;
        if std::mem::replace(&mut self.over, true) {
            return;
        }
        self.stop = None;
        self.values.forget();
        if let Some(outcome) = outcome {
            if !self.ending {
                self.code = outcome.code;
            }
            // That it was told to end is no news.
            if !self.ending && !outcome.stderr.is_empty() {
                self.adapter.output("stderr", &outcome.stderr);
            }
            self.adapter.client.event("exited", json!({ "exitCode": outcome.code }));
        }
        self.adapter.client.event("terminated", json!({}));
    }
}

/// The process that an `attach` names: an editor's input is a text.
fn process(arguments: &Value) -> Result<Option<u32>, String> {
    let number = match &arguments["process"] {
        Value::Null => return Ok(None),
        Value::String(text) => text.trim().parse().ok(),
        value => value.as_u64().and_then(|number| u32::try_from(number).ok()),
    };
    number.map(Some).ok_or_else(|| "attach: `process` must be the number of a process".to_string())
}

/// Where a client is shown `path`.
fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(|| path.to_string(), |name| name.to_string_lossy().into_owned())
}
