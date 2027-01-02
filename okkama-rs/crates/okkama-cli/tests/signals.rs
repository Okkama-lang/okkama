//! A web application stops on SIGTERM or SIGINT (#80): it stops accepting,
//! lets the request in flight finish, and `listen()` returns, so the program
//! goes on and ends with code 0; a second signal during the drain ends the
//! process at once; an HTTPS application stops the same way, also while TLS
//! handshakes are still in flight (#1000, #1021), and drains its request in
//! flight (#1226). A request still in flight when the drain's ten seconds run
//! out is cut off, and `listen()` still returns: nothing fails, then or after
//! `main` returns, with or without a request logger (#1509). It goes on when a
//! client resets its connection (#1940) or no file is free for one (#1941). Runs
//! `tests/signals/serve.ok` with `okkama run`, `tests/signals/fetch.ok` as its
//! HTTPS client, and `tests/signals/drain.ok` from source and from bytecode, on
//! the JIT and on the interpreter.
#![cfg(unix)]
mod tree;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread::{JoinHandle, sleep, spawn};
use std::time::{Duration, Instant};

/// Held while `free_port`'s listener is open and while a child is spawned (#1226). A child forked by another test
/// while that listener is open holds a copy of it until it execs, so the port goes on listening after `free_port`
/// closed it: a test's readiness check then connected there before its own program listened, and its SIGTERM found
/// the program still compiling, without handlers, and killed it. `spawn` returns once the child has exec'd.
static SPAWNING: Mutex<()> = Mutex::new(());

/// Spawn `command` alone (see [`SPAWNING`]).
fn spawned(command: &mut Command) -> std::io::Result<Child> {
    let _alone = SPAWNING.lock().unwrap_or_else(PoisonError::into_inner);
    command.spawn()
}

/// A port nobody listens on, never one this test binary handed out before: its tests run in parallel, and two of
/// them on one port would each reach the other's program (#1217).
fn free_port() -> u16 {
    static GIVEN: Mutex<Option<HashSet<u16>>> = Mutex::new(None);
    let mut given = GIVEN.lock().expect("ports");
    let given = given.get_or_insert_with(HashSet::new);
    loop {
        let port = {
            let _alone = SPAWNING.lock().unwrap_or_else(PoisonError::into_inner);
            TcpListener::bind("127.0.0.1:0").and_then(|listener| listener.local_addr())
        };
        let port = port.expect("a free port").port();
        if given.insert(port) {
            return port;
        }
    }
}

/// A running `serve.ok`; dropped while running, it is killed.
struct App {
    child: Child,
    port: u16,
    /// The program's stderr as it comes, read by `errors` (#556).
    stderr: Arc<Mutex<String>>,
    errors: Option<JoinHandle<()>>,
}

/// How the program ended; `status` displays the signal that killed it, if one did (#1217).
struct Ended {
    status: ExitStatus,
    stdout: String,
    stderr: String,
}

impl App {
    /// Start the program and wait until it accepts connections; `/slow`
    /// answers after `delay` seconds, and `tls` serves HTTPS.
    fn start(delay: u64, tls: bool) -> App {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let port = free_port();
        let mut command = tree::okkama();
        command
            .args(["run"])
            .arg(here.join("tests/signals/serve.ok"))
            .arg(port.to_string())
            .arg(delay.to_string());
        if tls {
            command.arg("tls");
        }
        App::launch(command, port)
    }

    /// Start `drain.ok` as `way` runs it, with a request logger when `logged`, and wait until it accepts
    /// connections (#1509).
    fn drain(way: Way, logged: bool) -> App {
        let port = free_port();
        let mut command = tree::okkama();
        match way.form {
            Form::Source => command.arg("run").arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/signals/drain.ok")),
            Form::Bytecode => command.arg("exec").arg(drain_bytecode()),
        };
        command.arg(port.to_string()).arg(if logged { "logged" } else { "plain" });
        command.env("SPARROW_CORE_INTERPRET", if way.interpreted { "1" } else { "" });
        App::launch(command, port)
    }

    /// Spawn `command`, which serves on `port`, and wait until it accepts connections.
    fn launch(mut command: Command, port: u16) -> App {
        let mut child = spawned(command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))
            .expect("start okkama");
        let stderr = Arc::new(Mutex::new(String::new()));
        let errors = child.stderr.take().map(|mut err| {
            let stderr = Arc::clone(&stderr);
            spawn(move || {
                let mut chunk = [0u8; 4096];
                while let Ok(read) = err.read(&mut chunk) {
                    if read == 0 {
                        break;
                    }
                    stderr.lock().expect("stderr").push_str(&String::from_utf8_lossy(&chunk[..read]));
                }
            })
        });
        let mut app = App { child, port, stderr, errors };
        let deadline = Instant::now() + Duration::from_secs(180);
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            if let Some(status) = app.child.try_wait().expect("poll the program") {
                let ended = app.outputs(status);
                panic!("the program ended before listening ({status}):\n{}{}", ended.stdout, ended.stderr);
            }
            assert!(Instant::now() < deadline, "the program never listened");
            sleep(Duration::from_millis(100));
        }
        app
    }

    /// Whether the program still runs, and what it wrote on stderr so far: a failed request says it (#1217).
    fn state(&mut self) -> String {
        let status = match self.child.try_wait() {
            Ok(None) => "running".to_string(),
            Ok(Some(status)) => format!("ended ({status})"),
            Err(error) => format!("unknown ({error})"),
        };
        format!("the program: {status}; stderr so far:\n{}", self.stderr.lock().expect("stderr"))
    }

    fn signal(&self, name: &str) {
        let status = spawned(Command::new("sh").arg("-c").arg(format!("kill -{name} {}", self.child.id())))
            .and_then(|mut kill| kill.wait())
            .expect("run kill");
        assert!(status.success(), "kill -{name} failed");
    }

    /// GET `path` in a thread: the whole answer, or the error that cut it.
    fn get(&self, path: &'static str) -> JoinHandle<Result<String, String>> {
        let port = self.port;
        spawn(move || {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|error| error.to_string())?;
            stream.set_read_timeout(Some(Duration::from_secs(60))).map_err(|error| error.to_string())?;
            write!(stream, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
                .map_err(|error| error.to_string())?;
            let mut answer = String::new();
            stream.read_to_string(&mut answer).map_err(|error| error.to_string())?;
            Ok(answer)
        })
    }

    /// GET `path` over HTTPS in a thread, with `tests/signals/fetch.ok`: its status code and body, or how it failed.
    fn fetch(&self, path: &'static str) -> JoinHandle<Result<String, String>> {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut command = tree::okkama();
        command
            .args(["run"])
            .arg(here.join("tests/signals/fetch.ok"))
            .arg(self.port.to_string())
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        spawn(move || {
            let output = spawned(&mut command)
                .and_then(|child| child.wait_with_output())
                .map_err(|error| error.to_string())?;
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            if output.status.success() {
                Ok(stdout)
            } else {
                Err(format!("{}; stdout: {stdout}; stderr: {}", output.status, String::from_utf8_lossy(&output.stderr)))
            }
        })
    }

    /// Wait until the slow request is being handled, not just connected (#556):
    /// a fixed sleep let the signal win the race on a loaded machine.
    fn slow_started(&self, limit: Duration) {
        self.said("slow started", limit);
    }

    /// Wait until the program has said `text` on stderr.
    fn said(&self, text: &str, limit: Duration) {
        let deadline = Instant::now() + limit;
        while !self.stderr.lock().expect("stderr").contains(text) {
            if Instant::now() >= deadline {
                // Whether the request hangs in this program or went to another one on the same port (#1938).
                let runs = Command::new("sh").arg("-c").arg(format!("kill -0 {}", self.child.id())).stderr(Stdio::null()).status();
                let listens = TcpStream::connect(("127.0.0.1", self.port)).map(|_| ());
                let said = self.stderr.lock().expect("stderr").clone();
                panic!("the program never said {text:?}; it runs: {runs:?}; its port answers: {listens:?}; stderr so far:\n{said}");
            }
            sleep(Duration::from_millis(50));
        }
    }

    /// POST to /notes the head and the first part of a JSON body, `{"name":`, as the program reads it; the
    /// connection waits for the rest (#1509).
    fn partial_note(&self) -> TcpStream {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("connect");
        stream.set_read_timeout(Some(Duration::from_secs(60))).expect("read timeout");
        stream
            .write_all(b"POST /notes HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: 13\r\nConnection: close\r\n\r\n{\"name\":")
            .expect("send the head and part of the body");
        stream
    }

    /// Whether the program stops accepting connections within `limit`. A
    /// debug build compiles the drain on first use, so the limit is generous;
    /// a passing run returns as soon as a connection is refused.
    fn refusing(&self, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        loop {
            if TcpStream::connect(("127.0.0.1", self.port)).is_err() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            sleep(Duration::from_millis(50));
        }
    }

    fn outputs(&mut self, status: ExitStatus) -> Ended {
        let mut stdout = String::new();
        let mut stderr = String::new();
        if let Some(mut out) = self.child.stdout.take() {
            let _ = out.read_to_string(&mut stdout);
        }
        if let Some(errors) = self.errors.take() {
            let _ = errors.join();
        }
        stderr.push_str(&self.stderr.lock().expect("stderr"));
        Ended { status, stdout, stderr }
    }

    /// Wait for the program to end within `limit`.
    fn ended(mut self, limit: Duration) -> Ended {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(status) = self.child.try_wait().expect("poll the program") {
                return self.outputs(status);
            }
            assert!(Instant::now() < deadline, "the program did not end within {limit:?}");
            sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[test]
fn sigterm_drains_the_request_in_flight_and_listen_returns() {
    let mut app = App::start(3, false);
    let hello = app.get("/").join().expect("hello thread");
    let hello = hello.unwrap_or_else(|error| panic!("hello answer: {error}; {}", app.state()));
    assert!(hello.starts_with("HTTP/1.1 200") && hello.ends_with("hello"), "{hello}");
    let slow = app.get("/slow");
    app.slow_started(Duration::from_secs(60));
    app.signal("TERM");
    assert!(app.refusing(Duration::from_secs(30)), "still accepting after SIGTERM");
    let answer = slow.join().expect("slow thread");
    let answer = answer.unwrap_or_else(|error| panic!("slow answer: {error}; {}", app.state()));
    assert!(answer.starts_with("HTTP/1.1 200") && answer.ends_with("slow and done"), "{answer}");
    let ended = app.ended(Duration::from_secs(60));
    assert_eq!(ended.status.code(), Some(0), "{}; stdout: {}; stderr: {}", ended.status, ended.stdout, ended.stderr);
    assert_eq!(ended.stdout, "stopped\n", "{}", ended.stderr);
}

#[test]
fn a_second_signal_during_the_drain_ends_the_process_at_once() {
    let app = App::start(60, false);
    let slow = app.get("/slow");
    app.slow_started(Duration::from_secs(60));
    app.signal("INT");
    assert!(app.refusing(Duration::from_secs(30)), "still accepting after SIGINT");
    app.signal("INT");
    let ended = app.ended(Duration::from_secs(10));
    assert_ne!(ended.status.code(), Some(0), "{}; stdout: {}; stderr: {}", ended.status, ended.stdout, ended.stderr);
    assert!(!ended.stdout.contains("stopped"), "{}", ended.stdout);
    let _ = slow.join();
}

#[test]
fn an_https_application_stops_on_sigterm() {
    let app = App::start(3, true);
    app.signal("TERM");
    let ended = app.ended(Duration::from_secs(60));
    assert_eq!(ended.status.code(), Some(0), "{}; stdout: {}; stderr: {}", ended.status, ended.stdout, ended.stderr);
    assert_eq!(ended.stdout, "stopped\n", "{}", ended.stderr);
}

/// An HTTPS application drains as a plain one does (#1226): an answer over TLS
/// shows the program itself listening, so its signals are taken; on SIGTERM it
/// stops accepting, the request in flight still gets its whole answer, and the
/// program ends with 0.
#[test]
fn an_https_application_drains_the_request_in_flight_on_sigterm() {
    let mut app = App::start(3, true);
    let hello = app.fetch("/").join().expect("hello thread");
    let hello = hello.unwrap_or_else(|error| panic!("hello answer: {error}; {}", app.state()));
    assert_eq!(hello, "200 hello\n");
    let slow = app.fetch("/slow");
    app.slow_started(Duration::from_secs(60));
    app.signal("TERM");
    assert!(app.refusing(Duration::from_secs(30)), "still accepting after SIGTERM");
    let answer = slow.join().expect("slow thread");
    let answer = answer.unwrap_or_else(|error| panic!("slow answer: {error}; {}", app.state()));
    assert_eq!(answer, "200 slow and done\n");
    let ended = app.ended(Duration::from_secs(60));
    assert_eq!(ended.status.code(), Some(0), "{}; stdout: {}; stderr: {}", ended.status, ended.stdout, ended.stderr);
    assert_eq!(ended.stdout, "stopped\n", "{}", ended.stderr);
}

/// A client that resets its connection at once ends nothing but that connection (#1940): the server answers the next
/// one. Half of them have sent a request, and over TLS that is no handshake.
#[test]
fn a_connection_reset_at_once_does_not_stop_the_server() {
    for tls in [false, true] {
        let mut app = App::start(0, tls);
        for round in 0..400 {
            // The queue of the port may be full for a moment: the system refuses or ends the connection then.
            let deadline = Instant::now() + Duration::from_secs(60);
            let mut peer = loop {
                if let Ok(peer) = TcpStream::connect(("127.0.0.1", app.port))
                    && socket2::SockRef::from(&peer).set_linger(Some(Duration::ZERO)).is_ok()
                {
                    break peer;
                }
                assert!(Instant::now() < deadline, "tls {tls}, round {round}: {}", app.state());
                sleep(Duration::from_millis(5));
            };
            if round % 2 == 1 {
                let _ = peer.write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
            }
        }
        // As above: the queue may still be full for the first attempts.
        let deadline = Instant::now() + Duration::from_secs(60);
        let answer = loop {
            match if tls { app.fetch("/") } else { app.get("/") }.join().expect("hello thread") {
                Ok(answer) => break answer,
                Err(error) => assert!(Instant::now() < deadline, "tls {tls}: {error}; {}", app.state()),
            }
            sleep(Duration::from_millis(50));
        };
        assert!(answer.trim_end().ends_with("hello"), "{answer}");
        app.signal("TERM");
        let ended = app.ended(Duration::from_secs(60));
        assert_eq!(ended.status.code(), Some(0), "{}; stderr: {}", ended.status, ended.stderr);
    }
}

/// A server with no file left for the next connection waits for one (#1941): it keeps the connections it has, and when
/// some of them have gone it answers again.
#[test]
fn a_server_out_of_files_goes_on_when_one_is_free() {
    let port = free_port();
    let mut command = Command::new("sh");
    command.args(["-c", "ulimit -n 64 && exec \"$0\" run \"$1\" \"$2\" 0", tree::OKKAMA])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/signals/serve.ok"))
        .arg(port.to_string())
        .env("OKKAMA_STDLIB_DIR", tree::std_dir());
    let mut app = App::launch(command, port);
    // Each connection asks and stays open; the first one that gets no answer is the one there is no file for.
    let mut held: Vec<TcpStream> = Vec::new();
    loop {
        assert!(held.len() < 64, "never out of files; {}", app.state());
        let mut peer = TcpStream::connect(("127.0.0.1", port)).unwrap_or_else(|error| panic!("{error}; {}", app.state()));
        peer.set_read_timeout(Some(Duration::from_secs(if held.is_empty() { 60 } else { 2 }))).expect("read timeout");
        let _ = peer.write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        let answered = peer.read(&mut [0; 4096]).is_ok_and(|size| size > 0);
        held.push(peer);
        if !answered {
            break;
        }
    }
    assert!(app.state().contains("running"), "{}", app.state());
    drop(held);
    let answer = app.get("/").join().expect("hello thread");
    let answer = answer.unwrap_or_else(|error| panic!("{error}; {}", app.state()));
    assert!(answer.ends_with("hello"), "{answer}");
    app.signal("TERM");
    let ended = app.ended(Duration::from_secs(60));
    assert_eq!(ended.status.code(), Some(0), "{}; stderr: {}", ended.status, ended.stderr);
}

/// A process begins with few files, and the server allows itself more as far as the system lets it (#1942): a hundred connections
/// at once under a soft limit of 64.
#[test]
fn a_server_allows_itself_more_files_than_it_began_with() {
    let port = free_port();
    let mut command = Command::new("sh");
    command.args(["-c", "ulimit -Sn 64 && exec \"$0\" run \"$1\" \"$2\" 0", tree::OKKAMA])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/signals/serve.ok"))
        .arg(port.to_string())
        .env("OKKAMA_STDLIB_DIR", tree::std_dir());
    let mut app = App::launch(command, port);
    let mut held: Vec<TcpStream> = Vec::new();
    while held.len() < 100 {
        let mut peer = TcpStream::connect(("127.0.0.1", port)).unwrap_or_else(|error| panic!("{error}; {}", app.state()));
        peer.set_read_timeout(Some(Duration::from_secs(60))).expect("read timeout");
        peer.write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").expect("send a request");
        let size = peer.read(&mut [0; 4096]).unwrap_or_else(|error| panic!("{}: {error}; {}", held.len(), app.state()));
        assert!(size > 0, "connection {} was closed; {}", held.len(), app.state());
        held.push(peer);
    }
    drop(held);
    app.signal("TERM");
    let ended = app.ended(Duration::from_secs(60));
    assert_eq!(ended.status.code(), Some(0), "{}; stderr: {}", ended.status, ended.stderr);
}

/// SIGTERM while TLS handshakes are in flight (#1000, #1021): one client sends
/// nothing, one the start of a ClientHello, and one hangs up in the middle of
/// one as the signal comes. The drain cancels those handshakes, which is not a
/// failure: `listen()` returns and the program ends with 0.
#[test]
fn an_https_application_stops_on_sigterm_during_tls_handshakes() {
    // A TLS 1.2 record header announcing a 512-byte ClientHello, then its
    // first bytes: the server waits for the rest.
    const PARTIAL: [u8; 9] = [0x16, 0x03, 0x01, 0x02, 0x00, 0x01, 0x00, 0x01, 0xfc];
    let app = App::start(3, true);
    let connect = || TcpStream::connect(("127.0.0.1", app.port)).expect("connect");
    let silent = connect();
    let mut partial = connect();
    partial.write_all(&PARTIAL).expect("send a partial ClientHello");
    let mut hanging_up = connect();
    hanging_up.write_all(&PARTIAL).expect("send a partial ClientHello");
    // The server accepts connections in order: once it has refused this
    // one's handshake, it has accepted the three before it, which are
    // still handshaking. Plain HTTP is no TLS record header, so the
    // refusal comes at once (#1024); before, "GET /" read as the header
    // of a record of 8239 bytes and waited out the 30-second headers
    // timeout, when the three handshakes had timed out too.
    let mut refused = connect();
    refused.set_read_timeout(Some(Duration::from_secs(60))).expect("read timeout");
    let started = Instant::now();
    refused.write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").expect("send plain HTTP");
    let mut alert = Vec::new();
    let _ = refused.read_to_end(&mut alert);
    assert!(started.elapsed() < Duration::from_secs(10), "the refusal took {:?}", started.elapsed());
    // A peer that has already closed its side makes macOS answer ENOTCONN.
    let _ = hanging_up.shutdown(std::net::Shutdown::Both);
    app.signal("TERM");
    let ended = app.ended(Duration::from_secs(60));
    assert_eq!(ended.status.code(), Some(0), "{}; stdout: {}; stderr: {}", ended.status, ended.stdout, ended.stderr);
    assert_eq!(ended.stdout, "stopped\n", "{}", ended.stderr);
    drop((silent, partial, hanging_up, refused));
}

/// How a drain test runs `drain.ok` (#1509): from source or from bytecode, on the JIT or on the interpreter.
#[derive(Clone, Copy, Debug)]
struct Way {
    form: Form,
    interpreted: bool,
}

#[derive(Clone, Copy, Debug)]
enum Form {
    Source,
    Bytecode,
}

/// Every way, each with and without the request logger.
const WAYS: [Way; 4] = [
    Way { form: Form::Source, interpreted: false },
    Way { form: Form::Source, interpreted: true },
    Way { form: Form::Bytecode, interpreted: false },
    Way { form: Form::Bytecode, interpreted: true },
];

/// `drain.ok` built once into bytecode, for every test that execs it.
fn drain_bytecode() -> &'static Path {
    static BUILT: OnceLock<std::path::PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let path = std::env::temp_dir().join(format!("okkama-signals-drain-{}.spb", std::process::id()));
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/signals/drain.ok");
        // Through `spawned` as every other child: this one starts while other ways look for their ports, and before
        // its exec it held one of them open, so a way was "connected" before its program ran (#1938).
        let mut command = tree::okkama();
        command.arg("build").arg(&source).arg("-o").arg(&path);
        let output = spawned(command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))
            .and_then(Child::wait_with_output)
            .expect("okkama build");
        assert!(output.status.success(), "build drain.ok: {}", String::from_utf8_lossy(&output.stderr));
        path
    })
}

/// Run `case` for every way, with and without the logger, at once: the cut-off case waits out the drain's ten
/// seconds, and so does each of them in parallel instead of in turn.
fn every_way(case: fn(Way, bool)) {
    let runs: Vec<_> = WAYS
        .iter()
        .flat_map(|&way| [false, true].map(|logged| (way, logged)))
        .map(|(way, logged)| (way, logged, spawn(move || case(way, logged))))
        .collect();
    let failed: Vec<String> = runs
        .into_iter()
        .filter_map(|(way, logged, run)| run.join().err().map(|_| format!("{way:?}, logged: {logged}")))
        .collect();
    assert!(failed.is_empty(), "failed: {failed:?}");
}

/// `listen()` returned and the program ended with 0, having said nothing of a timeout or a cancellation (#1509):
/// the runtime reports none, and the log does not name one as the cause of a request the server cut off (#1533).
fn stopped_cleanly(ended: &Ended, way: Way, logged: bool) {
    let context = format!("{way:?}, logged: {logged}: {}; stdout: {}; stderr: {}", ended.status, ended.stdout, ended.stderr);
    assert_eq!(ended.status.code(), Some(0), "{context}");
    assert_eq!(ended.stdout, "stopped\n", "{context}");
    assert!(!ended.stderr.contains("TimedOut"), "{context}");
    assert!(!ended.stderr.to_lowercase().contains("cancelled"), "{context}");
}

/// The log lines about `POST /notes`.
fn note_lines(ended: &Ended) -> Vec<&str> {
    ended.stderr.lines().filter(|line| line.contains("POST /notes")).collect()
}

/// No request in flight: SIGTERM ends serving at once and the program ends with 0.
#[test]
fn sigterm_with_nothing_in_flight_ends_listen() {
    every_way(|way, logged| {
        let app = App::drain(way, logged);
        app.signal("TERM");
        let ended = app.ended(Duration::from_secs(60));
        stopped_cleanly(&ended, way, logged);
    });
}

/// A request whose body is still coming when SIGTERM arrives finishes during the drain: it gets its whole answer,
/// and the program ends with 0.
#[test]
fn a_request_that_finishes_during_the_drain_is_answered() {
    every_way(|way, logged| {
        let mut app = App::drain(way, logged);
        let mut note = app.partial_note();
        app.said("notes started", Duration::from_secs(60));
        app.signal("TERM");
        assert!(app.refusing(Duration::from_secs(30)), "still accepting after SIGTERM; {}", app.state());
        note.write_all(b"\"ab\"}").expect("send the rest of the body");
        let mut answer = String::new();
        note.read_to_string(&mut answer).unwrap_or_else(|error| panic!("the answer: {error}; {}", app.state()));
        assert!(answer.starts_with("HTTP/1.1 200") && answer.ends_with("{\"name\":\"ab\"}"), "{answer}");
        let ended = app.ended(Duration::from_secs(60));
        stopped_cleanly(&ended, way, logged);
    });
}

/// A request still in flight when the drain's ten seconds run out is cut off: running out is how the drain ends,
/// not a failure, so `listen()` returns, and nothing fails after `main` returns, with the logger too (#1509).
#[test]
fn a_request_cut_off_at_the_drain_deadline_lets_listen_return() {
    every_way(|way, logged| {
        let app = App::drain(way, logged);
        let note = app.partial_note();
        app.said("notes started", Duration::from_secs(60));
        let signalled = Instant::now();
        app.signal("TERM");
        let ended = app.ended(Duration::from_secs(60));
        assert!(signalled.elapsed() >= Duration::from_secs(9), "the drain ended early: {:?}", signalled.elapsed());
        stopped_cleanly(&ended, way, logged);
        // The server says itself that it cut the request off, and that is no failure of the handler (#1533).
        let lines = note_lines(&ended);
        if logged {
            assert!(lines.len() == 1 && lines[0].to_lowercase().contains("info") && lines[0].contains("shutdown"), "{way:?}: {}", ended.stderr);
        } else {
            assert!(lines.is_empty(), "{way:?}: {}", ended.stderr);
        }
        drop(note);
    });
}

/// A handler that fails by itself during the drain is answered with 500 and logged at error with its cause, as at
/// any other time: only the server's own cut is `shutdown` (#1533).
#[test]
fn a_request_that_fails_during_the_drain_is_logged_with_its_cause() {
    every_way(|way, logged| {
        let mut app = App::drain(way, logged);
        let mut note = app.partial_note();
        app.said("notes started", Duration::from_secs(60));
        app.signal("TERM");
        assert!(app.refusing(Duration::from_secs(30)), "still accepting after SIGTERM; {}", app.state());
        note.write_all(b"\"no\"}").expect("send the rest of the body");
        let mut answer = String::new();
        note.read_to_string(&mut answer).unwrap_or_else(|error| panic!("the answer: {error}; {}", app.state()));
        assert!(answer.starts_with("HTTP/1.1 500"), "{answer}");
        let ended = app.ended(Duration::from_secs(60));
        stopped_cleanly(&ended, way, logged);
        if logged {
            let lines = note_lines(&ended);
            assert!(lines.len() == 1 && lines[0].to_lowercase().contains("error") && lines[0].contains(" 500 "), "{way:?}: {}", ended.stderr);
            assert!(ended.stderr.contains("unwanted") && !ended.stderr.contains("shutdown"), "{way:?}: {}", ended.stderr);
        }
    });
}
