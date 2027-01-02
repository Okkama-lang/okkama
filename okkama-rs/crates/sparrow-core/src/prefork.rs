//! One server in several processes (#1670), for `Prefork` of `std/web/app`.
//!
//! A program that asks for N processes (`supervise`) keeps running and becomes their supervisor: a thread of its own
//! starts N more runs of the same command and keeps their number. A worker's standard input is a socket to the
//! supervisor (`enter`); over it the worker asks for the listener of an address (`listener`), which the supervisor binds
//! once. The supervisor accepts the connections and passes each to the worker that has the fewest open. Workers that
//! accepted from the listener themselves did not share: whichever woke first took every connection of a burst, and a
//! proxy keeps the few it opens. The socket's end tells a worker that the supervisor is gone.
//!
//! The bounds that keep a machine alive: a place starts its next process only after the last one was reaped, a worker
//! and what it starts cannot start workers, a place whose processes keep dying young stops everything, and a worker
//! without a supervisor ends within `GRACE`.
use crate::Error;
use crate::host::BIND_STAGES;
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer, SendAncillaryMessage, SendFlags};
use rustix::process::{Pid, Signal};
use socket2::Socket;
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::ffi::OsString;
use std::io::{IoSlice, IoSliceMut, Write};
use std::mem::MaybeUninit;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::process::ExitStatus;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak, mpsc};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, watch};

/// The number of a worker, 1 to N, in its environment. What a worker starts inherits it, and cannot start workers.
const WORKER: &str = "OKKAMA_WORKER";
/// The process id of a worker's supervisor, in its environment: only that one's own child is the worker.
const SUPERVISOR: &str = "OKKAMA_SUPERVISOR";
/// How many workers its supervisor runs, in a worker's environment.
const TOGETHER: &str = "OKKAMA_WORKERS";
/// More processes than this for each CPU only take memory from one another.
const PER_CPU: usize = 4;
/// How long a worker may take to stop: `WebApplication.listen` gives its requests 10 seconds and its logger 2.
const GRACE: Duration = Duration::from_secs(30);
/// A worker that lived this long did not fail to start.
const STEADY: Duration = Duration::from_secs(10);
/// How many workers of one place may die younger than `STEADY` in a row.
const YOUNG_DEATHS: u32 = 10;
/// How many connections may wait in a worker until its program takes them: enough to give a worker its share of a
/// burst at once, too few for a busy one to collect them.
const AHEAD: usize = 2;

/// What a supervisor starts: this process's executable and arguments. Unset where no workers can be started.
static COMMAND: OnceLock<Vec<OsString>> = OnceLock::new();
/// The workers of this process while it is a supervisor.
static GROUP: Mutex<Weak<Group>> = Mutex::new(Weak::new());

/// The processes one or more calls of `supervise` wait for. They stop when nobody waits any more.
struct Group {
    processes: usize,
    stop: watch::Sender<bool>,
    ended: watch::Receiver<Option<Result<(), String>>>,
}
impl Drop for Group {
    fn drop(&mut self) {
        self.stop.send_replace(true);
    }
}

/// Before a process runs the program its command line names: become a worker if a supervisor started this process as
/// one, or else let the program start workers, which run the same command line.
pub fn enter() -> Result<(), Error> {
    let variable = |name| std::env::var(name).ok().and_then(|text| text.parse::<i32>().ok());
    if let Some(number) = variable(WORKER) {
        let parent = rustix::process::getppid().map(Pid::as_raw_pid);
        return if variable(SUPERVISOR).is_some_and(|id| Some(id) == parent) { become_worker(number) } else { Ok(()) };
    }
    if let Ok(executable) = std::env::current_exe() {
        COMMAND.get_or_init(|| std::iter::once(executable.into_os_string()).chain(std::env::args_os().skip(1)).collect());
    }
    Ok(())
}

/// How many processes serve together with this one, itself included: they share the machine, or its quota (#1672).
pub(crate) fn together() -> usize {
    if worker() == 0 {
        return 1;
    }
    std::env::var(TOGETHER).ok().and_then(|text| text.parse().ok()).unwrap_or(1).max(1)
}

/// The number of this worker, from 1; 0 in any other process.
pub(crate) fn worker() -> i32 {
    CONTROL.get().map_or(0, |control| control.number)
}

fn checked(processes: i64, cpus: usize) -> Result<usize, String> {
    let most = cpus * PER_CPU;
    usize::try_from(processes).ok().filter(|count| (1..=most).contains(count)).ok_or_else(|| {
        format!("{processes} processes: this machine takes 1 to {most}, {PER_CPU} for each CPU")
    })
}

/// Run this program in `processes` more processes until `stop`; the reason if they ended otherwise. Two servers of one
/// program share them: its workers run both.
pub(crate) fn supervise(processes: i64) -> Result<impl Future<Output = Result<(), String>> + 'static, String> {
    let processes = checked(processes, std::thread::available_parallelism().map_or(1, std::num::NonZero::get))?;
    let Some(command) = COMMAND.get() else {
        return Err(if std::env::var_os(WORKER).is_some() {
            "a process that a worker started cannot start workers".into()
        } else {
            "only a program that `okkama run` or `okkama exec` runs can start workers; a debugged one runs in one process".into()
        });
    };
    let mut current = held(&GROUP);
    let running = current.upgrade().filter(|group| group.ended.borrow().is_none());
    let group = match running {
        Some(group) if group.processes == processes => group,
        Some(group) => return Err(format!("the program already runs in {} processes, not {processes}", group.processes)),
        None => {
            let (stop, (end, ended)) = (watch::channel(false).0, watch::channel(None));
            let stopping = stop.clone();
            std::thread::Builder::new().name("okkama-prefork".into()).spawn(move || {
                end.send_replace(Some(supervised(command, processes, stopping)));
            }).map_err(|error| format!("cannot start worker processes: {error}"))?;
            Arc::new(Group { processes, stop, ended })
        }
    };
    *current = Arc::downgrade(&group);
    Ok(async move {
        let mut ended = group.ended.clone();
        let result = ended.wait_for(Option::is_some).await.ok().and_then(|ended| ended.clone());
        result.unwrap_or_else(|| Err("the supervisor failed".into()))
    })
}

/// Let the workers of this process finish.
pub(crate) fn stop() {
    if let Some(group) = held(&GROUP).upgrade() {
        group.stop.send_replace(true);
    }
}

fn supervised(command: &'static [OsString], processes: usize, stop: watch::Sender<bool>) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()
        .map_err(|error| format!("cannot start worker processes: {error}"))?;
    okkama_runtime_core::log::share_destination();
    let supervisor = Rc::new(Supervisor { command, processes, shared: RefCell::default(), listening: watch::channel(false).0, stop });
    runtime.block_on(tokio::task::LocalSet::new().run_until(supervisor.run()))
}

/// How a place ended.
enum End {
    /// It was told to stop, and why it did not do so cleanly.
    Stopped(Result<(), String>),
    /// Its program ended by itself before any listened, or its processes kept dying.
    Failed(String),
}

struct Supervisor {
    command: &'static [OsString],
    processes: usize,
    /// Bound for the workers, by what they asked for; the place in it is the number they know it by. A closed one
    /// leaves its place empty, so that a number never means another listener.
    shared: RefCell<Vec<Option<Rc<Shared>>>>,
    /// Some worker has asked for a connection.
    listening: watch::Sender<bool>,
    /// The workers are to finish.
    stop: watch::Sender<bool>,
}

impl Supervisor {
    async fn run(self: Rc<Self>) -> Result<(), String> {
        let processes = self.processes;
        let (mut listening, mut stop) = (self.listening.subscribe(), self.stop.subscribe());
        let mut places = tokio::task::JoinSet::new();
        places.spawn_local(self.clone().place(1));
        let (mut started, mut closed, mut result) = (1, false, Ok(()));
        loop {
            tokio::select! {
                // Nothing connects any more once the workers have closed theirs.
                Ok(_) = stop.wait_for(|&stop| stop), if !closed => {
                    closed = true;
                    for place in self.shared.borrow_mut().iter_mut() {
                        if let Some(shared) = place.take() {
                            shared.stop();
                        }
                    }
                }
                // The others start once the first one serves: an error of the program is reported once, and what its
                // main prepares is there.
                Ok(_) = listening.wait_for(|&listening| listening), if started < processes => {
                    started = processes;
                    for number in 2..=processes {
                        places.spawn_local(self.clone().place(number));
                    }
                }
                ended = places.join_next() => {
                    let failed = match ended {
                        None => return result,
                        Some(Ok(End::Stopped(ended))) => ended,
                        Some(Ok(End::Failed(why))) => Err(why),
                        Some(Err(error)) => Err(format!("the supervisor failed: {error}")),
                    };
                    if failed.is_err() {
                        result = result.and(failed);
                        self.stop.send_replace(true);
                    }
                }
            }
        }
    }

    fn stopping(&self) -> bool {
        *self.stop.borrow()
    }

    /// One of the N places: a worker, and after its death the next one.
    async fn place(self: Rc<Self>, number: usize) -> End {
        let mut stop = self.stop.subscribe();
        let mut young = 0;
        loop {
            if self.stopping() {
                return End::Stopped(Ok(()));
            }
            let started = Instant::now();
            let ended = self.worker(number).await;
            if self.stopping() {
                return End::Stopped(match ended {
                    Ok(status) if stopped_cleanly(status) => Ok(()),
                    Ok(status) => Err(format!("worker {number} did not stop cleanly ({status})")),
                    Err(error) => Err(format!("worker {number} did not start ({error})")),
                });
            }
            if let Ok(status) = &ended && !*self.listening.borrow() {
                return End::Failed(format!("worker {number} ended before it listened ({status})"));
            }
            young = if started.elapsed() >= STEADY { 0 } else { young + 1 };
            let what = match ended {
                Ok(status) => format!("worker {number} ended ({status})"),
                Err(error) => format!("worker {number} did not start ({error})"),
            };
            if young == YOUNG_DEATHS {
                return End::Failed(format!("{what}, {young} times in a row"));
            }
            let pause = Duration::from_secs(young.into());
            say(&format!("{what}; starting another{}", if young == 0 { String::new() } else { format!(" in {young} s") }));
            tokio::select! {
                () = tokio::time::sleep(pause) => {}
                _ = stop.wait_for(|&stop| stop) => {}
            }
        }
    }

    /// One process, from its start until it is reaped.
    async fn worker(&self, number: usize) -> std::io::Result<ExitStatus> {
        let (control, theirs) = UnixStream::pair()?;
        control.set_nonblocking(true)?;
        let link = Rc::new(tokio::net::UnixStream::from_std(control)?);
        let _forget = Forget { supervisor: self, link: &link };
        let mut stop = self.stop.subscribe();
        let (executable, arguments) = self.command.split_first().ok_or(std::io::ErrorKind::InvalidInput)?;
        let mut child = tokio::process::Command::new(executable)
            .args(arguments)
            .env(WORKER, number.to_string())
            .env(TOGETHER, self.processes.to_string())
            .env(SUPERVISOR, std::process::id().to_string())
            .stdin(OwnedFd::from(theirs))
            // Ctrl-C goes to the supervisor's program alone, and what a worker started can be killed with it.
            .process_group(0)
            .spawn()?;
        let pid = child.id().and_then(|id| Pid::from_raw(id.cast_signed())).ok_or(std::io::ErrorKind::NotFound)?;
        let mut messages = Some(Messages::default());
        let mut told = false;
        let mut deadline = None;
        loop {
            tokio::select! {
                status = child.wait() => {
                    // What it said last: a connection it took must not go to another worker too (`Forget`).
                    if messages.is_some() {
                        let _ = tokio::time::timeout(Duration::from_secs(1), async {
                            while let Some(message) = next_message(&link, &mut messages).await {
                                self.answer(&link, message).await;
                            }
                        }).await;
                    }
                    return status;
                }
                message = next_message(&link, &mut messages) => match message {
                    Some(message) => self.answer(&link, message).await,
                    None => messages = None,
                },
                Ok(_) = stop.wait_for(|&stop| stop), if !told => {
                    told = true;
                    // From now on it does not outlive the supervisor (`orphaned`).
                    let _ = send(&link, Reply::Stop, None);
                    // The child is not reaped yet, so the number is still its own.
                    let _ = rustix::process::kill_process(pid, Signal::TERM);
                    deadline = Some(tokio::time::Instant::now() + GRACE);
                }
                () = async { tokio::time::sleep_until(deadline.expect("a deadline")).await }, if deadline.is_some() => {
                    say(&format!("worker {number} did not stop in {} s; killing it", GRACE.as_secs()));
                    let _ = rustix::process::kill_process_group(pid, Signal::KILL);
                    deadline = None;
                }
            }
        }
    }

    async fn answer(&self, link: &Link, message: Message) {
        if let Some(accepting) = self.act(link, message) {
            // It holds the socket until it is gone, and the next message may bind the address again.
            accepting.abort();
            let _ = accepting.await;
        }
    }

    /// The `hand_out` of a listener that no worker has open any more, if `message` closed one.
    fn act(&self, link: &Link, message: Message) -> Option<tokio::task::JoinHandle<()>> {
        let number = match message {
            Message::Bind(address) => {
                let sent = match self.bound(link, address) {
                    Ok((number, socket)) => send(link, Reply::Bound { number }, Some(socket.as_fd())),
                    Err((stage, error)) => {
                        let stage = BIND_STAGES.iter().position(|&name| name == stage).unwrap_or(0) as i32;
                        send(link, Reply::Refused { stage, errno: error.raw_os_error().unwrap_or(libc::EIO) }, None)
                    }
                };
                if let Err(error) = sent {
                    say(&format!("cannot answer a worker: {error}"));
                }
                return None;
            }
            Message::Accept(number) | Message::Taken(number) | Message::Gone(number) | Message::Close(number) => number as usize,
        };
        // None once everything stops.
        let shared = self.shared.borrow().get(number).cloned().flatten()?;
        let mut owners = shared.owners.borrow_mut();
        let at = owners.iter().position(|owner| Rc::ptr_eq(&owner.link, link))?;
        match message {
            Message::Bind(_) => {}
            Message::Accept(_) => {
                owners[at].accepts = true;
                let mut accepting = shared.accepting.borrow_mut();
                if accepting.is_none() {
                    *accepting = Some(tokio::task::spawn_local(hand_out(shared.clone(), number as i32)));
                }
                self.listening.send_if_modified(|listening| !std::mem::replace(listening, true));
            }
            // Its descriptor is closed here too, or the client would not see the worker close it.
            Message::Taken(_) => { owners[at].waiting.pop_front(); }
            // One of a listener closed and opened again since may come late.
            Message::Gone(_) => owners[at].open = owners[at].open.saturating_sub(1),
            Message::Close(_) => {
                let owner = owners.swap_remove(at);
                // The program closed it: a client is refused, as with one process. A worker that died does not
                // count, since the next one opens it again.
                if owners.is_empty() {
                    self.shared.borrow_mut()[number] = None;
                    return shared.accepting.borrow_mut().take();
                }
                shared.returned.borrow_mut().extend(owner.waiting);
            }
        }
        shared.changed.notify_one();
        None
    }

    /// The number and the socket of the listener on `address`, made when no worker has it open.
    fn bound(&self, link: &Link, address: Address) -> Result<(i32, Socket), Refused> {
        let mut all = self.shared.borrow_mut();
        let number = match all.iter().position(|place| place.as_ref().is_some_and(|shared| shared.address == address)) {
            Some(number) => number,
            None => {
                let socket = crate::host::bound_listener(address.endpoint, address.reuse, address.dual)?;
                all.push(Some(Rc::new(Shared {
                    address, socket, owners: RefCell::default(), returned: RefCell::default(), changed: Notify::new(),
                    accepting: RefCell::default(),
                })));
                all.len() - 1
            }
        };
        let shared = all[number].as_ref().expect("a listener in its place");
        let socket = shared.socket.try_clone().map_err(|error| (BIND_STAGES[0], error))?;
        let mut owners = shared.owners.borrow_mut();
        if !owners.iter().any(|owner| Rc::ptr_eq(&owner.link, link)) {
            owners.push(Owner { link: link.clone(), accepts: false, waiting: VecDeque::new(), open: 0, last: 0 });
        }
        Ok((number as i32, socket))
    }
}

/// The supervisor's side of the socket to one worker.
type Link = Rc<tokio::net::UnixStream>;

/// What a worker that ended had not taken yet goes to the others.
struct Forget<'a> {
    supervisor: &'a Supervisor,
    link: &'a Link,
}
impl Drop for Forget<'_> {
    fn drop(&mut self) {
        for shared in self.supervisor.shared.borrow().iter().flatten() {
            let mut owners = shared.owners.borrow_mut();
            if let Some(at) = owners.iter().position(|owner| Rc::ptr_eq(&owner.link, self.link)) {
                shared.returned.borrow_mut().extend(owners.swap_remove(at).waiting);
                shared.changed.notify_one();
            }
        }
    }
}

/// A listener of all workers.
struct Shared {
    address: Address,
    socket: Socket,
    /// The workers that have it open.
    owners: RefCell<Vec<Owner>>,
    /// Connections given to a worker that ended or closed the listener before it took them; the next ones to give.
    returned: RefCell<VecDeque<tokio::net::TcpStream>>,
    /// Of `owners`.
    changed: Notify,
    /// `hand_out`, from the first `Message::Accept` on: by then a worker has called `listen` on the socket.
    accepting: RefCell<Option<tokio::task::JoinHandle<()>>>,
}

/// A worker's part in a listener.
struct Owner {
    link: Link,
    /// Its program has begun to accept.
    accepts: bool,
    /// Given and not taken by its program yet.
    waiting: VecDeque<tokio::net::TcpStream>,
    /// Given and not closed yet, those in `waiting` too.
    open: usize,
    /// When it was given one last, in connections of the listener.
    last: u64,
}

impl Shared {
    /// Accept no more; the socket closes with the last `Rc`.
    fn stop(&self) {
        if let Some(accepting) = self.accepting.borrow_mut().take() {
            accepting.abort();
        }
    }

    /// The place of the worker that gets the next connection: of those that take it soon the one with the fewest
    /// open, and of equal ones the one that has had none for the longest.
    fn next(&self) -> Option<usize> {
        let owners = self.owners.borrow();
        let ready = owners.iter().enumerate().filter(|(_, owner)| owner.accepts && owner.waiting.len() < AHEAD);
        ready.min_by_key(|(_, owner)| (owner.open, owner.last)).map(|(at, _)| at)
    }

    /// Until some worker takes a connection.
    async fn ready(&self) -> usize {
        loop {
            match self.next() {
                Some(at) => return at,
                None => self.changed.notified().await,
            }
        }
    }
}

/// Accept the connections of `shared` and give them to its workers. While none takes one, they wait in the system's
/// queue.
async fn hand_out(shared: Rc<Shared>, number: i32) {
    let listener = loop {
        match shared.socket.try_clone().and_then(|socket| tokio::net::TcpListener::from_std(socket.into())) {
            Ok(listener) => break listener,
            // No descriptor is free now.
            Err(error) => say(&format!("cannot accept connections yet: {error}")),
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    let mut given = 0;
    loop {
        shared.ready().await;
        let returned = shared.returned.borrow_mut().pop_front();
        let connection = match returned {
            Some(connection) => connection,
            None => tokio::select! {
                accepted = listener.accept() => match accepted {
                    Ok((connection, _)) => connection,
                    // That connection's own error, or no descriptor is free: the next try comes a little later.
                    Err(_) => {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                        continue;
                    }
                },
                // Perhaps one was returned.
                () = shared.changed.notified() => continue,
            },
        };
        loop {
            // Again: whoever was ready may have ended meanwhile.
            let at = shared.ready().await;
            let mut owners = shared.owners.borrow_mut();
            let owner = &mut owners[at];
            if send(&owner.link, Reply::Connection { number }, Some(connection.as_fd())).is_ok() {
                given += 1;
                owner.last = given;
                owner.open += 1;
                owner.waiting.push_back(connection);
                break;
            }
            // It is ending; its place goes when it is reaped.
            owner.accepts = false;
        }
    }
}

/// A line of the supervisor on standard error, written behind: a reader that does not read must not hold it up.
fn say(line: &str) {
    okkama_runtime_core::log::write(format!("okkama: {line}\n").as_bytes());
}

/// A worker told to stop did: with status 0, or by the signal itself when its program does not take it.
fn stopped_cleanly(status: ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt;
    status.success() || matches!(status.signal(), Some(libc::SIGTERM | libc::SIGINT))
}

/// The TCP listener a worker wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Address {
    endpoint: SocketAddr,
    reuse: bool,
    dual: bool,
}

/// What a worker tells the supervisor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Message {
    /// Answered with `Reply::Bound` or `Reply::Refused`.
    Bind(Address),
    /// The program accepts connections of the listener of this number.
    Accept(i32),
    /// It has taken the first of those it was given.
    Taken(i32),
    /// One that it had taken is closed.
    Gone(i32),
    /// The listener is closed.
    Close(i32),
}

impl Message {
    /// The kind; the family, reuse, dual stack, port and address of `Bind`; its scope or the number.
    const BYTES: usize = 26;

    fn encoded(self) -> [u8; Self::BYTES] {
        let mut bytes = [0; Self::BYTES];
        match self {
            Self::Bind(Address { endpoint, reuse, dual }) => {
                let (family, address, scope) = match endpoint {
                    SocketAddr::V4(v4) => (4, v4.ip().to_ipv6_mapped().octets(), 0),
                    SocketAddr::V6(v6) => (6, v6.ip().octets(), v6.scope_id()),
                };
                bytes[1..4].copy_from_slice(&[family, reuse.into(), dual.into()]);
                bytes[4..6].copy_from_slice(&endpoint.port().to_ne_bytes());
                bytes[6..22].copy_from_slice(&address);
                bytes[22..].copy_from_slice(&scope.to_ne_bytes());
            }
            Self::Accept(number) | Self::Taken(number) | Self::Gone(number) | Self::Close(number) => {
                bytes[0] = match self { Self::Accept(_) => 1, Self::Taken(_) => 2, Self::Gone(_) => 3, _ => 4 };
                bytes[22..].copy_from_slice(&number.to_ne_bytes());
            }
        }
        bytes
    }

    fn decoded(bytes: &[u8; Self::BYTES]) -> Self {
        let last: [u8; 4] = bytes[22..].try_into().expect("4 bytes");
        let number = i32::from_ne_bytes(last);
        match bytes[0] {
            1 => return Self::Accept(number),
            2 => return Self::Taken(number),
            3 => return Self::Gone(number),
            4 => return Self::Close(number),
            _ => {}
        }
        let port = u16::from_ne_bytes([bytes[4], bytes[5]]);
        let address: [u8; 16] = bytes[6..22].try_into().expect("16 bytes");
        let endpoint = if bytes[1] == 4 {
            SocketAddr::from((Ipv4Addr::from([address[12], address[13], address[14], address[15]]), port))
        } else {
            SocketAddrV6::new(Ipv6Addr::from(address), port, 0, u32::from_ne_bytes(last)).into()
        };
        Self::Bind(Address { endpoint, reuse: bytes[2] != 0, dual: bytes[3] != 0 })
    }
}

/// The bytes of a worker's next message that have come so far.
struct Messages {
    bytes: [u8; Message::BYTES],
    filled: usize,
}
impl Default for Messages {
    fn default() -> Self {
        Self { bytes: [0; Message::BYTES], filled: 0 }
    }
}

/// The next message; none when the worker closed the socket. Dropped while it waits, it loses nothing.
async fn next_message(link: &Link, messages: &mut Option<Messages>) -> Option<Message> {
    let Some(messages) = messages else {
        return std::future::pending().await;
    };
    loop {
        link.readable().await.ok()?;
        match link.try_read(&mut messages.bytes[messages.filled..]) {
            Ok(0) => return None,
            Ok(count) => messages.filled += count,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(_) => return None,
        }
        if messages.filled == Message::BYTES {
            messages.filled = 0;
            return Some(Message::decoded(&messages.bytes));
        }
    }
}

/// What the supervisor tells a worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reply {
    /// With the listener's socket and its number.
    Bound { number: i32 },
    /// The step of `bound_listener` that failed (`BIND_STAGES`) and its error.
    Refused { stage: i32, errno: i32 },
    /// With a connection of the listener.
    Connection { number: i32 },
    /// Finish.
    Stop,
}

impl Reply {
    const BYTES: usize = 12;

    fn encoded(self) -> [u8; Self::BYTES] {
        let words = match self {
            Self::Bound { number } => [0, number, 0],
            Self::Refused { stage, errno } => [1, stage, errno],
            Self::Connection { number } => [2, number, 0],
            Self::Stop => [3, 0, 0],
        };
        let mut bytes = [0; Self::BYTES];
        for (place, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *place = i32::to_ne_bytes(word);
        }
        bytes
    }

    fn decoded(bytes: &[u8; Self::BYTES]) -> Self {
        let word = |at: usize| i32::from_ne_bytes(bytes[4 * at..4 * at + 4].try_into().expect("4 bytes"));
        match word(0) {
            0 => Self::Bound { number: word(1) },
            1 => Self::Refused { stage: word(1), errno: word(2) },
            2 => Self::Connection { number: word(1) },
            _ => Self::Stop,
        }
    }
}

/// A few bytes into the socket of a worker that has at most `AHEAD` answers coming for each of its listeners and one for
/// a `Bind`: this does not block.
fn send(control: impl AsFd, reply: Reply, socket: Option<std::os::fd::BorrowedFd<'_>>) -> std::io::Result<()> {
    let bytes = reply.encoded();
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut ancillary = SendAncillaryBuffer::new(&mut space);
    let sockets = socket.as_ref().map(std::slice::from_ref);
    if let Some(sockets) = sockets {
        ancillary.push(SendAncillaryMessage::ScmRights(sockets));
    }
    match rustix::net::sendmsg(control, &[IoSlice::new(&bytes)], &mut ancillary, SendFlags::empty())? {
        Reply::BYTES => Ok(()),
        _ => Err(std::io::ErrorKind::WriteZero.into()),
    }
}

/// Received descriptors do not go on to what this process starts. Where the system cannot say so at once,
/// `fcntl` follows.
#[cfg(any(target_os = "linux", target_os = "android"))]
const RECEIVED: RecvFlags = RecvFlags::CMSG_CLOEXEC;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const RECEIVED: RecvFlags = RecvFlags::empty();

/// The next reply and its socket; none when the supervisor is gone.
fn receive(control: &UnixStream) -> Option<(Reply, Option<OwnedFd>)> {
    let mut bytes = [0; Reply::BYTES];
    let (mut filled, mut socket) = (0, None);
    while filled < bytes.len() {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut ancillary = RecvAncillaryBuffer::new(&mut space);
        match rustix::net::recvmsg(control, &mut [IoSliceMut::new(&mut bytes[filled..])], &mut ancillary, RECEIVED) {
            Ok(message) if message.bytes > 0 => filled += message.bytes,
            Err(rustix::io::Errno::INTR) => continue,
            Ok(_) | Err(_) => return None,
        }
        for message in ancillary.drain() {
            if let RecvAncillaryMessage::ScmRights(sockets) = message {
                socket = sockets.last().or(socket);
                if let Some(socket) = socket.as_ref().filter(|_| RECEIVED.is_empty()) {
                    let _ = rustix::io::fcntl_setfd(socket, rustix::io::FdFlags::CLOEXEC);
                }
            }
        }
    }
    Some((Reply::decoded(&bytes), socket))
}

/// A worker's side of the socket.
struct Control {
    number: i32,
    socket: Mutex<UnixStream>,
    /// The answers to `Message::Bind`.
    answers: Mutex<mpsc::Receiver<(Reply, Option<OwnedFd>)>>,
}
static CONTROL: OnceLock<Control> = OnceLock::new();
/// The supervisor has told this worker to finish.
static STOPPING: AtomicBool = AtomicBool::new(false);
/// What came for each listener this worker ever opened, by its number.
static ARRIVALS: Mutex<BTreeMap<i32, Arc<Mutex<Arrivals>>>> = Mutex::new(BTreeMap::new());

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

fn tell(message: Message) -> std::io::Result<()> {
    let control = CONTROL.get().ok_or(std::io::ErrorKind::NotConnected)?;
    held(&control.socket).write_all(&message.encoded())
}

/// The connections of one listener between the supervisor and the program.
#[derive(Default)]
struct Arrivals {
    /// A `Listener` of this process is open on it.
    open: bool,
    /// The supervisor knows that the program accepts.
    accepts: bool,
    waiting: VecDeque<std::io::Result<OwnedFd>>,
    waker: Option<Waker>,
}

/// A connection the program has taken; its end is told to the supervisor, which counts the open ones.
#[derive(Debug)]
pub(crate) struct Counted(i32);
impl Drop for Counted {
    fn drop(&mut self) {
        let _ = tell(Message::Gone(self.0));
    }
}

/// A listener that all workers share. Used and dropped on the VM thread, so the supervisor hears of its end before it
/// hears of the next one on the same address.
pub(crate) struct Listener {
    /// For its address and to listen on; the supervisor accepts. None only while it is dropped.
    socket: Option<Socket>,
    number: i32,
    arrivals: Arc<Mutex<Arrivals>>,
}

impl std::fmt::Debug for Listener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("prefork::Listener").field("number", &self.number).finish_non_exhaustive()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        *held(&self.arrivals) = Arrivals::default();
        // Before the supervisor hears of it: some worker may bind the address again then.
        self.socket = None;
        let _ = tell(Message::Close(self.number));
    }
}

/// An `accept` under way. Its end takes the waker back: the frame it names may be gone then, and since `deliver` wakes
/// holding the lock, no wake is still to come.
struct Accepting<'a>(&'a Listener);
impl Drop for Accepting<'_> {
    fn drop(&mut self) {
        held(&self.0.arrivals).waker = None;
    }
}

impl Listener {
    pub fn socket(&self) -> &Socket {
        self.socket.as_ref().expect("an open listener")
    }

    /// The next connection the supervisor gives this worker. Dropped while it waits, it loses none: the next call
    /// gets it.
    pub async fn accept(&self) -> std::io::Result<(tokio::net::TcpStream, Counted)> {
        let _accepting = Accepting(self);
        let connection = std::future::poll_fn(|cx| {
            let mut arrivals = held(&self.arrivals);
            if let Some(connection) = arrivals.waiting.pop_front() {
                return Poll::Ready(connection);
            }
            arrivals.waker = Some(cx.waker().clone());
            if !std::mem::replace(&mut arrivals.accepts, true) && let Err(error) = tell(Message::Accept(self.number)) {
                return Poll::Ready(Err(error));
            }
            Poll::Pending
        }).await;
        // Told also of one that did not get through.
        let _ = tell(Message::Taken(self.number));
        let counted = Counted(self.number);
        Ok((tokio::net::TcpStream::from_std(connection?.into())?, counted))
    }
}

/// A connection from the supervisor, or the reason why it did not get through; closed when the program has closed the
/// listener.
fn deliver(number: i32, connection: std::io::Result<OwnedFd>) {
    let Some(arrivals) = held(&ARRIVALS).get(&number).cloned() else { return };
    let mut arrivals = held(&arrivals);
    if !arrivals.open {
        return;
    }
    arrivals.waiting.push_back(connection);
    // Under the lock, see `Accepting`.
    if let Some(waker) = arrivals.waker.take() {
        waker.wake();
    }
}

/// Make this process a worker of the supervisor that started it, before it runs its program: take the socket from the
/// standard input, which is then empty.
fn become_worker(number: i32) -> Result<(), Error> {
    let failed = |error: std::io::Error| Error(format!("not a worker process: {error}"));
    let socket = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned().map_err(failed)?);
    // Any other standard input has no peer.
    socket.peer_addr().map_err(failed)?;
    let null = std::fs::File::open("/dev/null").map_err(failed)?;
    rustix::stdio::dup2_stdin(null).map_err(|error| failed(error.into()))?;
    let reader = socket.try_clone().map_err(failed)?;
    let (answer, answers) = mpsc::channel();
    std::thread::Builder::new().name("okkama-worker".into()).spawn(move || {
        while let Some(next) = receive(&reader) {
            match next {
                // It comes without its descriptor when this process has no more to give.
                (Reply::Connection { number }, connection) => {
                    deliver(number, connection.ok_or_else(|| std::io::Error::from_raw_os_error(libc::EMFILE)));
                }
                (Reply::Stop, _) => STOPPING.store(true, Ordering::Relaxed),
                next => { let _ = answer.send(next); }
            }
        }
        drop(answer);
        orphaned();
    }).map_err(failed)?;
    CONTROL.set(Control { number, socket: Mutex::new(socket), answers: Mutex::new(answers) }).map_err(|_| Error("already a worker process".into()))?;
    okkama_runtime_core::log::share_destination();
    okkama_runtime_core::native::keep_signals();
    Ok(())
}

/// The supervisor is gone, whatever ended it: stop as if it had asked, and do not outlive `GRACE`. If it had asked, a
/// second signal has ended it, and that ends the workers too, with what they started.
fn orphaned() {
    if STOPPING.load(Ordering::Relaxed) {
        let _ = rustix::process::kill_process_group(rustix::process::getpid(), Signal::KILL);
    }
    let _ = rustix::process::kill_process(rustix::process::getpid(), Signal::TERM);
    std::thread::sleep(GRACE);
    std::process::exit(1);
}

/// The step that failed and its error, as `bound_listener` names them.
type Refused = (&'static str, std::io::Error);

/// In a worker, the listener of `endpoint` that all workers share. None outside of one, and for port 0: a port the
/// system picks is this process's own.
pub(crate) fn listener(endpoint: SocketAddr, reuse: bool, dual: bool) -> Option<Result<Listener, Refused>> {
    let control = CONTROL.get().filter(|_| endpoint.port() != 0)?;
    let gone = || (BIND_STAGES[0], std::io::Error::from(std::io::ErrorKind::ConnectionReset));
    if tell(Message::Bind(Address { endpoint, reuse, dual })).is_err() {
        return Some(Err(gone()));
    }
    // Only the VM thread asks, so the answer is to this question.
    let answer = held(&control.answers).recv();
    Some(match answer {
        Ok((Reply::Bound { number }, Some(socket))) => {
            let arrivals = held(&ARRIVALS).entry(number).or_default().clone();
            if std::mem::replace(&mut held(&arrivals).open, true) {
                // To the supervisor both are one listener; to the system the second is an error.
                return Some(Err((BIND_STAGES[3], std::io::Error::from_raw_os_error(libc::EADDRINUSE))));
            }
            Ok(Listener { socket: Some(Socket::from(socket)), number, arrivals })
        }
        Ok((Reply::Refused { stage, errno }, _)) => {
            let stage = usize::try_from(stage).ok().and_then(|at| BIND_STAGES.get(at));
            Err((*stage.unwrap_or(&BIND_STAGES[0]), std::io::Error::from_raw_os_error(errno)))
        }
        Ok((Reply::Bound { number }, None)) => {
            let _ = tell(Message::Close(number));
            Err((BIND_STAGES[0], std::io::Error::from_raw_os_error(libc::EMFILE)))
        }
        Ok(_) | Err(_) => Err(gone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_number_of_processes_is_bounded_by_the_cpus() {
        assert_eq!((checked(1, 2), checked(8, 2)), (Ok(1), Ok(8)));
        for refused in [0, -1, 9, i64::MAX] {
            let message = checked(refused, 2).unwrap_err();
            assert!(message.contains("1 to 8") && message.starts_with(&format!("{refused} ")), "{message}");
        }
    }

    /// Outside of `okkama run` and `okkama exec` the command line does not name a program to start again.
    #[test]
    fn only_a_program_that_was_run_starts_workers() {
        let refused = supervise(1).err().unwrap();
        assert!(refused.contains("can start workers"), "{refused}");
        assert_eq!(worker(), 0);
    }

    #[test]
    fn a_message_keeps_what_it_says() {
        for endpoint in ["127.0.0.1:80", "0.0.0.0:65535", "[::1]:8080", "[fe80::1%7]:443"] {
            for (reuse, dual) in [(false, true), (true, false)] {
                let message = Message::Bind(Address { endpoint: endpoint.parse().unwrap(), reuse, dual });
                assert_eq!(Message::decoded(&message.encoded()), message);
            }
        }
        for message in [Message::Accept(0), Message::Taken(3), Message::Gone(1), Message::Close(70_000)] {
            assert_eq!(Message::decoded(&message.encoded()), message);
        }
    }

    #[test]
    fn a_reply_carries_a_socket_or_an_error() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (bound, refused) = (Reply::Bound { number: 2 }, Reply::Refused { stage: 3, errno: libc::EADDRINUSE });
        send(&ours, bound, Some(listener.as_fd())).unwrap();
        send(&ours, refused, None).unwrap();
        let (reply, socket) = receive(&theirs).unwrap();
        assert_eq!(reply, bound);
        let socket = socket.unwrap();
        assert_eq!(rustix::io::fcntl_getfd(&socket).unwrap(), rustix::io::FdFlags::CLOEXEC);
        assert_eq!(std::net::TcpListener::from(socket).local_addr().unwrap(), listener.local_addr().unwrap());
        let (reply, socket) = receive(&theirs).unwrap();
        assert_eq!((reply, socket.is_none()), (refused, true));
        send(&ours, Reply::Stop, None).unwrap();
        assert_eq!(receive(&theirs).unwrap().0, Reply::Stop);
        drop(ours);
        assert!(receive(&theirs).is_none());
    }

    /// The supervisor's half without processes. Connections go to the worker with the fewest open; what a worker did not
    /// take before it closed the listener goes to another; closed by all, the listener refuses.
    #[test]
    fn connections_go_to_whoever_has_the_fewest() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        tokio::task::LocalSet::new().block_on(&runtime, async {
            let supervisor = Supervisor {
                command: &[], processes: 2, shared: RefCell::default(), listening: watch::channel(false).0,
                stop: watch::channel(false).0,
            };
            let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let endpoint = probe.local_addr().unwrap();
            drop(probe);
            let bind = Message::Bind(Address { endpoint, reuse: true, dual: false });
            let link = || {
                let (ours, theirs) = UnixStream::pair().unwrap();
                ours.set_nonblocking(true).unwrap();
                theirs.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
                (Rc::new(tokio::net::UnixStream::from_std(ours).unwrap()), theirs)
            };
            let workers = [link(), link(), link()];
            for (ours, theirs) in &workers {
                supervisor.answer(ours, bind).await;
                let (reply, socket) = receive(theirs).unwrap();
                assert_eq!(reply, Reply::Bound { number: 0 });
                Socket::from(socket.unwrap()).listen(16).unwrap();
                assert!(!*supervisor.listening.borrow());
            }
            for (ours, _) in &workers {
                supervisor.answer(ours, Message::Accept(0)).await;
            }
            assert!(*supervisor.listening.borrow());
            let mut clients = Vec::new();
            // The next connection arrives at `worker`, and is the one its client opened.
            let mut arrives = async |worker: usize, new: bool| {
                if new {
                    clients.push(tokio::net::TcpStream::connect(endpoint).await.unwrap());
                }
                let theirs = workers[worker].1.try_clone().unwrap();
                let (reply, socket) = tokio::task::spawn_blocking(move || receive(&theirs)).await.unwrap().unwrap();
                assert_eq!(reply, Reply::Connection { number: 0 });
                let peer = std::net::TcpStream::from(socket.unwrap()).peer_addr().unwrap();
                clients.iter().position(|client| client.local_addr().unwrap() == peer).unwrap()
            };
            // A burst: nobody has taken anything, and each gets the same.
            for (client, worker) in [0, 1, 2, 0, 1, 2].into_iter().enumerate() {
                assert_eq!(arrives(worker, true).await, client);
            }
            for (ours, _) in &workers {
                supervisor.answer(ours, Message::Taken(0)).await;
            }
            // The second one's only taken connection is closed, so it has the fewest.
            supervisor.answer(&workers[1].0, Message::Gone(0)).await;
            assert_eq!(arrives(1, true).await, 6);
            // The first closes the listener with client 3 not taken: it goes on, as the third has fewer open.
            supervisor.answer(&workers[0].0, Message::Close(0)).await;
            supervisor.answer(&workers[2].0, Message::Taken(0)).await;
            assert_eq!(arrives(2, false).await, 3);
            for (ours, _) in &workers[1..] {
                assert!(supervisor.shared.borrow()[0].is_some());
                supervisor.answer(ours, Message::Close(0)).await;
            }
            assert!(std::net::TcpStream::connect(endpoint).is_err());
            // At once, without a wait for the old socket.
            supervisor.answer(&workers[1].0, bind).await;
            assert_eq!(receive(&workers[1].1).unwrap().0, Reply::Bound { number: 1 });
        });
    }

    #[test]
    fn only_a_worker_shares_a_listener() {
        assert!(listener("127.0.0.1:80".parse().unwrap(), true, false).is_none());
    }

    #[test]
    fn a_worker_stops_cleanly_by_itself_or_by_the_signal() {
        use std::os::unix::process::ExitStatusExt;
        let (exited, killed) = (ExitStatus::from_raw(3 << 8), ExitStatus::from_raw(libc::SIGKILL));
        assert!(!stopped_cleanly(exited) && !stopped_cleanly(killed));
        assert!(stopped_cleanly(ExitStatus::from_raw(0)) && stopped_cleanly(ExitStatus::from_raw(libc::SIGTERM)));
    }
}
