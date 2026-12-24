//! One server in several processes (#1670): `okkama exec --processes N` starts N workers that share the port, keeps
//! their number, lets them finish on SIGTERM, and leaves none behind, whatever ends it. Runs `tests/prefork/serve.ok`.
#![cfg(unix)]
mod tree;

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);

/// Held while `free_port`'s listener is open and while a child is spawned, as in `signals.rs` (#1226).
static SPAWNING: Mutex<()> = Mutex::new(());

fn spawned(command: &mut Command) -> Child {
    let _alone = SPAWNING.lock().unwrap_or_else(PoisonError::into_inner);
    command.spawn().expect("start a process")
}

fn free_port() -> u16 {
    static GIVEN: Mutex<Option<HashSet<u16>>> = Mutex::new(None);
    let mut given = GIVEN.lock().unwrap_or_else(PoisonError::into_inner);
    let given = given.get_or_insert_with(HashSet::new);
    loop {
        let _alone = SPAWNING.lock().unwrap_or_else(PoisonError::into_inner);
        let port = TcpListener::bind("127.0.0.1:0").and_then(|listener| listener.local_addr()).expect("a port").port();
        if given.insert(port) {
            return port;
        }
    }
}

/// `serve.ok`, built once.
fn bytecode() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let path = std::env::temp_dir().join(format!("okkama-1670-{}.spb", std::process::id()));
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/prefork/serve.ok");
        let built = spawned(tree::okkama().arg("build").arg(source).arg("-o").arg(&path)).wait().unwrap();
        assert!(built.success());
        path
    })
}

fn wait_for<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + LIMIT;
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < deadline, "never: {what}");
        sleep(Duration::from_millis(20));
    }
}

fn signal(name: &str, targets: &[u32]) {
    let targets: Vec<_> = targets.iter().map(u32::to_string).collect();
    assert!(spawned(Command::new("kill").arg(format!("-{name}")).args(targets)).wait().unwrap().success());
}

fn alive(process: u32) -> bool {
    spawned(Command::new("kill").arg("-0").arg(process.to_string()).stderr(Stdio::null())).wait().unwrap().success()
}

/// The children of `parent`: its workers.
fn children(parent: u32) -> Vec<u32> {
    let child = spawned(Command::new("ps").args(["-A", "-o", "pid=,ppid="]).stdout(Stdio::piped()));
    let listing = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    listing.lines().filter_map(|line| {
        let mut numbers = line.split_whitespace().map(|number| number.parse::<u32>().unwrap());
        let process = numbers.next()?;
        (numbers.next()? == parent).then_some(process)
    }).collect()
}

/// A supervisor with its workers; dropped while running, it is killed, and its workers end by themselves.
struct Server {
    child: Option<Child>,
    port: u16,
}

impl Server {
    /// `processes` workers, each of which has answered.
    fn start(processes: usize) -> Self {
        let port = free_port();
        let child = spawned(tree::okkama().args(["exec", "--processes", &processes.to_string()]).arg(bytecode())
            .arg(port.to_string()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()));
        let server = Self { child: Some(child), port };
        server.wait_for_workers(&(1..=processes).map(|number| number.to_string()).collect());
        server
    }

    /// Until every one of `numbers` has answered, and nobody else.
    fn wait_for_workers(&self, numbers: &HashSet<String>) {
        let mut seen = HashSet::new();
        wait_for("an answer of every worker", || {
            // At the same time, so that no worker is free to take them all.
            let answers: Vec<_> = (0..8).map(|_| {
                let port = self.port;
                spawn(move || get(port, "/"))
            }).collect();
            for answer in answers {
                if let Some((_, number)) = answer.join().unwrap().as_deref().and_then(|text| text.rsplit_once("worker ")) {
                    seen.insert(number.to_owned());
                }
            }
            (seen == *numbers).then_some(())
        });
    }

    fn id(&self) -> u32 {
        self.child.as_ref().unwrap().id()
    }

    fn ended(mut self) -> Output {
        let mut child = self.child.take().unwrap();
        let deadline = Instant::now() + LIMIT;
        while child.try_wait().unwrap().is_none() {
            if Instant::now() > deadline {
                let _ = child.kill();
                panic!("the supervisor did not end: {:?}", child.wait_with_output());
            }
            sleep(Duration::from_millis(20));
        }
        child.wait_with_output().unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// The whole answer to `GET path`; none when there is none.
fn get(port: u16, path: &str) -> Option<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(LIMIT)).ok()?;
    write!(stream, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).ok()?;
    Some(answer)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn workers_share_the_port_and_stop_together() {
    let server = Server::start(3);
    let workers = children(server.id());
    assert_eq!(workers.len(), 3);
    signal("TERM", &[server.id()]);
    let output = server.ended();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let mut said: Vec<_> = text(&output.stdout).lines().map(str::to_owned).collect();
    said.sort();
    assert_eq!(said, ["stopped 1", "stopped 2", "stopped 3"]);
    assert!(text(&output.stderr).starts_with("main 1\n"), "{output:?}");
    assert!(!workers.into_iter().any(alive));
}

/// A proxy opens a few connections and keeps them: each worker gets its share of them.
#[test]
fn kept_connections_are_spread_over_the_workers() {
    let server = Server::start(4);
    let streams: Vec<_> = (0..8).map(|_| TcpStream::connect(("127.0.0.1", server.port)).unwrap()).collect();
    let mut counts = std::collections::BTreeMap::new();
    for mut stream in streams {
        stream.set_read_timeout(Some(LIMIT)).unwrap();
        stream.write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let (mut answer, mut chunk) = (String::new(), [0; 1024]);
        while !answer.contains("worker ") || answer.ends_with("worker ") {
            let read = stream.read(&mut chunk).unwrap();
            assert_ne!(read, 0, "{answer}");
            answer.push_str(&text(&chunk[..read]));
        }
        *counts.entry(answer.rsplit_once("worker ").unwrap().1.to_owned()).or_insert(0) += 1;
    }
    assert_eq!(counts.len(), 4, "{counts:?}");
    assert!(counts.values().all(|&count| count <= 3), "{counts:?}");
}

#[test]
fn a_dead_worker_is_replaced_by_one() {
    let server = Server::start(2);
    let before = children(server.id());
    signal("KILL", &before[..1]);
    let after = wait_for("a new worker", || {
        let now = children(server.id());
        assert!(now.len() <= 2, "{now:?}");
        (now.len() == 2 && !now.contains(&before[0])).then_some(now)
    });
    assert!(after.contains(&before[1]), "the other one lives on");
    server.wait_for_workers(&["1".to_owned(), "2".to_owned()].into());
    signal("TERM", &[server.id()]);
    let output = server.ended();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(text(&output.stderr).contains("; starting another in 1 s\n"), "{output:?}");
}

/// systemd signals every process of a service: a worker gets two, and still finishes its request.
#[test]
fn a_signal_to_every_process_lets_requests_finish() {
    let server = Server::start(2);
    let port = server.port;
    let slow = spawn(move || get(port, "/slow"));
    sleep(Duration::from_millis(700));
    let mut everyone = children(server.id());
    everyone.push(server.id());
    signal("TERM", &everyone);
    let output = server.ended();
    assert!(slow.join().unwrap().is_some_and(|answer| answer.ends_with("slow and done")), "{output:?}");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

#[test]
fn a_second_signal_ends_everything_at_once() {
    let server = Server::start(2);
    let (port, workers) = (server.port, children(server.id()));
    let slow = spawn(move || get(port, "/slow"));
    sleep(Duration::from_millis(700));
    signal("TERM", &[server.id()]);
    sleep(Duration::from_millis(200));
    signal("TERM", &[server.id()]);
    let output = server.ended();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(!slow.join().unwrap().is_some_and(|answer| answer.ends_with("slow and done")));
    assert!(!workers.into_iter().any(alive));
}

#[test]
fn workers_do_not_outlive_a_killed_supervisor() {
    let server = Server::start(3);
    let workers = children(server.id());
    assert_eq!(workers.len(), 3);
    signal("KILL", &[server.id()]);
    wait_for("the end of every worker", || (!workers.iter().any(|&worker| alive(worker))).then_some(()));
}

#[test]
fn a_program_that_ends_before_it_listens_runs_once() {
    let output = tree::okkama().args(["exec", "--processes", "3"]).arg(bytecode()).args(["0", "broken"]).output().unwrap();
    assert_eq!((output.status.code(), text(&output.stderr).as_str()), (Some(7), "main 1\n"));
}

#[test]
fn the_number_of_processes_is_bounded() {
    for (arguments, message) in [
        (&["exec", "--processes", "0", "x.spb"][..], "--processes needs `auto` or a number from 1 to"),
        (&["exec", "--processes", "100000", "x.spb"], "--processes needs `auto` or a number from 1 to"),
        (&["exec", "--processes"], "--processes needs a number or `auto`"),
        (&["exec", "--processes", "1", "--processes", "1", "x.spb"], "--processes is given twice"),
        (&["exec", "--prefork-worker", "x.spb"], "not a worker process"),
    ] {
        let output = tree::okkama().args(arguments).stdin(Stdio::null()).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(text(&output.stderr).contains(message), "{output:?}");
    }
    let nested = tree::okkama().args(["exec", "--processes", "1", "x.spb"]).env("OKKAMA_WORKER", "1").output().unwrap();
    assert_eq!(nested.status.code(), Some(2));
    assert!(text(&nested.stderr).contains("--processes is refused in a worker process"), "{nested:?}");
}
