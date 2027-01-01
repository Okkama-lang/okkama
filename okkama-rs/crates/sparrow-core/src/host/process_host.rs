//! Rust process ownership: Tokio owns child readiness/reaping and the pipes.
//! Synchronous close waits for termination without reaping outside Tokio.
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::Future,
    io,
    path::{Path, PathBuf},
    pin::Pin,
    process::{ExitStatus, Stdio},
    rc::Rc,
    task::{Context, Poll, Waker},
};
use tokio::process::{ChildStderr, ChildStdin, ChildStdout};
#[derive(Debug, Clone)]
pub(crate) struct Command {
    pub program: String,
    pub arguments: Vec<String>,
    pub directory: PathBuf,
    pub environment: BTreeMap<String, String>,
}
/// Why a command did not start.
#[derive(Debug)]
pub(crate) enum Refused {
    /// There is no such program.
    Program(String),
    /// There is no such directory to run it in.
    Directory(String),
    /// Anything else: the program and the reason.
    Host(String, io::Error),
}
impl Command {
    fn executable(&self) -> PathBuf {
        let path = self.environment.get("PATH").map(String::as_str);
        let found = program_file(&self.directory, path, &self.program).unwrap_or_else(|| PathBuf::from(&self.program));
        self.directory.join(found)
    }
}
/// The program that `name` runs: itself when it has a `/`, or else the first one in the directories of `path`. A
/// relative path in it is one from `directory`, and so is a relative answer.
pub(crate) fn program_file(directory: &Path, path: Option<&str>, name: &str) -> Option<PathBuf> {
    let runs = |file: &PathBuf| {
        let file = directory.join(file);
        file.is_file() && nix::unistd::access(&file, nix::unistd::AccessFlags::X_OK).is_ok()
    };
    if name.contains('/') {
        return Some(PathBuf::from(name)).filter(runs);
    }
    path.unwrap_or("/usr/bin:/bin").split(':').map(|entry| Path::new(entry).join(name)).find(runs)
}
#[derive(Debug)]
pub(crate) struct Child {
    pub pid: u32,
    child: RefCell<tokio::process::Child>,
    result: RefCell<Option<Result<ExitStatus, String>>>,
    changed: tokio::sync::watch::Sender<()>,
    reaper: RefCell<Option<Waker>>,
}
impl Child {
    fn publish(&self, result: io::Result<ExitStatus>) {
        *self.result.borrow_mut() = Some(result.map_err(|e| e.to_string()));
        self.changed.send_replace(());
        if let Some(waker) = self.reaper.borrow_mut().take() {
            waker.wake();
        }
    }
    fn poll(&self, cx: &mut Context<'_>) -> Poll<()> {
        if self.result.borrow().is_some() {
            return Poll::Ready(());
        }
        *self.reaper.borrow_mut() = Some(cx.waker().clone());
        let result = {
            let mut child = self.child.borrow_mut();
            let future = child.wait();
            let mut future = std::pin::pin!(future);
            future.as_mut().poll(cx)
        };
        match result {
            Poll::Ready(result) => {
                self.publish(result);
                Poll::Ready(())
            }
            Poll::Pending => Poll::Pending,
        }
    }
    fn new(child: tokio::process::Child) -> Rc<Self> {
        let (changed, _) = tokio::sync::watch::channel(());
        let state = Rc::new(Self {
            pid: child.id().expect("new child"),
            child: RefCell::new(child),
            result: RefCell::new(None),
            changed,
            reaper: RefCell::new(None),
        });
        let weak = Rc::downgrade(&state);
        tokio::task::spawn_local(std::future::poll_fn(move |cx| {
            weak.upgrade()
                .map_or(Poll::Ready(()), |state| state.poll(cx))
        }));
        state
    }
    pub fn running(&self) -> io::Result<bool> {
        if self.result.borrow().is_some() {
            return Ok(false);
        }
        let status = self.child.borrow_mut().try_wait()?;
        if let Some(status) = status {
            self.publish(Ok(status));
            Ok(false)
        } else {
            Ok(true)
        }
    }
    /// Sends `signal`; whether the child was still there to get it.
    pub fn signal(&self, signal: Signal) -> io::Result<bool> {
        if !self.running()? {
            return Ok(false);
        }
        let pid = Pid::from_raw(self.pid as i32).expect("child pid");
        rustix::process::kill_process(pid, signal)?;
        Ok(true)
    }
    pub fn start_kill(&self) -> io::Result<()> {
        if self.running()? {
            self.child.borrow_mut().start_kill()?;
        }
        Ok(())
    }
    pub async fn wait(&self) -> io::Result<ExitStatus> {
        let mut changed = self.changed.subscribe();
        loop {
            if let Some(result) = self.result.borrow().as_ref() {
                return result.clone().map_err(io::Error::other);
            }
            changed
                .changed()
                .await
                .map_err(|_| io::Error::other("Child reaper closed"))?;
        }
    }
    pub async fn terminate(&self) -> io::Result<()> {
        self.start_kill()?;
        self.wait().await.map(|_| ())
    }
    pub fn close(&self) -> io::Result<()> {
        if !self.running()? {
            return Ok(());
        }
        let mut child = self.child.borrow_mut();
        child.start_kill()?;
        let pid = Pid::from_raw(self.pid as i32).expect("child pid");
        // NOWAIT observes termination but leaves ownership of waitpid/reaping
        // with Tokio. This is the synchronous Okkama close contract only.
        loop {
            match rustix::process::waitid(
                WaitId::Pid(pid),
                WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
            ) {
                Ok(_) => break,
                Err(e) if e == rustix::io::Errno::INTR => continue,
                Err(e) => return Err(e.into()),
            }
        }
        let status = child
            .try_wait()?
            .ok_or_else(|| io::Error::other("Child termination was not observable"))?;
        drop(child);
        self.publish(Ok(status));
        Ok(())
    }
}
impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.close();
        if let Some(waker) = self.reaper.get_mut().take() {
            waker.wake();
        }
    }
}
#[derive(Debug)]
pub(crate) struct Spawned {
    pub child: Rc<Child>,
    pub input: Option<ChildStdin>,
    pub output: Option<ChildStdout>,
    pub errors: Option<ChildStderr>,
}
/// Which streams of the commands are pipes of ours; the others are the streams
/// of this process.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pipes {
    pub input: bool,
    pub output: bool,
}
/// Starts `commands`, the output of each going to the next. When one does not
/// start, those before it are killed and reaped as they are dropped.
pub(crate) fn launch(commands: &[Command], pipes: Pipes) -> Result<Vec<Spawned>, Refused> {
    let stream = |piped: bool| if piped { Stdio::piped() } else { Stdio::inherit() };
    // Buffered output goes before the child's own (#132).
    let _ = okkama_runtime_core::stdout::flush();
    let mut spawned: Vec<Spawned> = vec![];
    for command in commands {
        let refused = |reason| Refused::Host(command.program.clone(), reason);
        let mut builder = tokio::process::Command::new(command.executable());
        builder
            .args(&command.arguments)
            .current_dir(&command.directory)
            .env_clear()
            .envs(&command.environment)
            .kill_on_drop(true)
            .stdout(stream(pipes.output))
            .stderr(stream(pipes.output));
        builder.stdin(match spawned.last_mut().and_then(|before| before.output.take()) {
            Some(output) => output.into_owned_fd().map(Stdio::from).map_err(refused)?,
            None => stream(pipes.input),
        });
        let mut child = builder.spawn().map_err(|reason| {
            if !command.directory.is_dir() {
                Refused::Directory(command.directory.display().to_string())
            } else if reason.kind() == io::ErrorKind::NotFound {
                Refused::Program(command.program.clone())
            } else {
                refused(reason)
            }
        })?;
        spawned.push(Spawned {
            input: child.stdin.take(),
            output: child.stdout.take(),
            errors: child.stderr.take(),
            child: Child::new(child),
        });
    }
    Ok(spawned)
}
/// The exit code, or the signal that ended the child, negative.
pub(crate) fn ending(status: ExitStatus) -> i64 {
    use std::os::unix::process::ExitStatusExt;
    i64::from(status.code().unwrap_or_else(|| -status.signal().unwrap_or(0)))
}
#[derive(Debug)]
pub(crate) struct Captured {
    pub endings: Vec<i64>,
    pub output: Vec<u8>,
    pub errors: Vec<Vec<u8>>,
    /// The command that wrote more than its limit.
    pub overflow: Option<usize>,
}
/// What a capture stopped at.
enum Stopped {
    Overflow(usize),
    Failed(io::Error),
}
impl From<io::Error> for Stopped {
    fn from(error: io::Error) -> Self {
        Stopped::Failed(error)
    }
}
/// Reads `stream` to its end; more than `limit` bytes stop the capture.
async fn drain(
    stream: Option<impl tokio::io::AsyncRead + Unpin>,
    into: &mut Vec<u8>,
    limit: u64,
    index: usize,
) -> Result<(), Stopped> {
    use tokio::io::AsyncReadExt;
    let Some(mut stream) = stream else { return Ok(()) };
    loop {
        into.reserve(8192);
        if stream.read_buf(into).await? == 0 {
            return Ok(());
        }
        if into.len() as u64 > limit {
            return Err(Stopped::Overflow(index));
        }
    }
}
/// Gives the first command its input. One that takes less of it, or ends, is
/// no failure of the capture.
async fn feed(input: Option<ChildStdin>, payload: Vec<u8>) -> Result<(), Stopped> {
    use tokio::io::AsyncWriteExt;
    let Some(mut input) = input else { return Ok(()) };
    match input.write_all(&payload).await {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error.into()),
        _ => Ok(()),
    }
}
type Stream<'a> = Pin<Box<dyn Future<Output = Result<(), Stopped>> + 'a>>;
/// Waits for all of `streams`, or for the first that stops the capture.
async fn finished(mut streams: Vec<Stream<'_>>) -> Result<(), Stopped> {
    std::future::poll_fn(move |cx| {
        let mut index = 0;
        while index < streams.len() {
            match streams[index].as_mut().poll(cx) {
                Poll::Ready(Ok(())) => drop(streams.swap_remove(index)),
                Poll::Ready(stopped) => return Poll::Ready(stopped),
                Poll::Pending => index += 1,
            }
        }
        if streams.is_empty() { Poll::Ready(Ok(())) } else { Poll::Pending }
    })
    .await
}
/// Feeds the first of `spawned`, reads all that they write, each within its
/// limit, and waits for them to end. Whatever stops that kills them all.
pub(crate) async fn capture(mut spawned: Vec<Spawned>, payload: Vec<u8>, limits: Vec<u64>) -> io::Result<Captured> {
    let last = spawned.len() - 1;
    let input = spawned[0].input.take();
    let output = spawned[last].output.take();
    let mut result = Captured { endings: vec![], output: vec![], errors: vec![vec![]; spawned.len()], overflow: None };
    let mut streams: Vec<Stream> = vec![
        Box::pin(feed(input, payload)),
        Box::pin(drain(output, &mut result.output, limits[last], last)),
    ];
    for (index, (one, into)) in spawned.iter_mut().zip(&mut result.errors).enumerate() {
        streams.push(Box::pin(drain(one.errors.take(), into, limits[index], index)));
    }
    let ended = finished(streams).await;
    if ended.is_err() {
        for one in &spawned {
            one.child.start_kill()?;
        }
    }
    for one in &spawned {
        result.endings.push(ending(one.child.wait().await?));
    }
    match ended {
        Ok(()) => Ok(result),
        Err(Stopped::Overflow(index)) => Ok(Captured { overflow: Some(index), ..result }),
        Err(Stopped::Failed(error)) => Err(error),
    }
}
