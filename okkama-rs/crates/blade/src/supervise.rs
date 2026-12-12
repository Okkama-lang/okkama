//! `blade run --all` (#1406): one process per app, started together and watched until they end.
//!
//! - **Output**: every line an app writes, to stdout or stderr, goes to Blade's own stdout or stderr behind the
//!   app's name, `[cmd/web] …`. Apps read no stdin (one terminal cannot feed several programs).
//! - **An app that ends**: with status 0 it ends alone and the others go on; with any other status, or killed by a
//!   signal, Blade stops the others and exits with that app's status (128 + the signal for a signal).
//! - **Stopping**: SIGTERM to each app still running, SIGKILL to one still running five seconds later; every app is
//!   waited for, so none is left behind.
//! - **Interrupts**: Ctrl-C reaches the apps directly (they share Blade's process group); SIGINT or SIGTERM to Blade
//!   stops the apps as above and Blade exits with 128 + the signal.
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// How long an app has to end after SIGTERM before it is killed.
const GRACE: Duration = Duration::from_secs(5);

/// Start every `(app, command)` and watch them; the exit status Blade should end with.
#[cfg(unix)]
pub fn run(apps: Vec<(String, Command)>) -> Result<i32, String> {
    signals::install();
    let result = watch(apps);
    signals::restore();
    result
}

#[cfg(not(unix))]
pub fn run(_apps: Vec<(String, Command)>) -> Result<i32, String> {
    Err("`blade run --all` needs Unix; run each app with `blade run APP`".into())
}

struct Running<P = Child> {
    app: String,
    child: P,
    ended: Option<ExitStatus>,
}

#[cfg(unix)]
/// What watching needs of a started app; [`Child`] in Blade, a scripted stand-in in the tests.
trait Process {
    fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>>;
    /// Asks the app to end (SIGTERM).
    fn terminate(&mut self);
    fn kill(&mut self) -> std::io::Result<()>;
    fn wait(&mut self) -> std::io::Result<ExitStatus>;
}

#[cfg(unix)]
impl Process for Child {
    fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
        Child::try_wait(self)
    }

    fn terminate(&mut self) {
        // The child is ours and not yet waited for, so its pid is still its own.
        let _ = Command::new("kill").arg("-TERM").arg(self.id().to_string()).stdout(Stdio::null())
            .stderr(Stdio::null()).status();
    }

    fn kill(&mut self) -> std::io::Result<()> {
        Child::kill(self)
    }

    fn wait(&mut self) -> std::io::Result<ExitStatus> {
        Child::wait(self)
    }
}

#[cfg(unix)]
fn watch(apps: Vec<(String, Command)>) -> Result<i32, String> {
    let mut running: Vec<Running> = Vec::new();
    let mut pumps = Vec::new();
    for (app, mut command) in apps {
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                stop(&mut running);
                return Err(format!("app {app}: cannot start {}: {error}", command.get_program().to_string_lossy()));
            }
        };
        let prefix = format!("[{app}] ");
        if let Some(out) = child.stdout.take() {
            pumps.push(pump(out, prefix.clone(), false));
        }
        if let Some(err) = child.stderr.take() {
            pumps.push(pump(err, prefix, true));
        }
        running.push(Running { app, child, ended: None });
    }
    let result = supervise(&mut running);
    for pump in pumps {
        let _ = pump.join();
    }
    result
}

#[cfg(unix)]
/// Watches the started apps until they end, or until one fails or Blade is interrupted and the rest are stopped.
/// Whatever ends the watch, no app is left running (#1466): when an app's status cannot be read, the apps are
/// stopped before the error is returned.
fn supervise<P: Process>(running: &mut [Running<P>]) -> Result<i32, String> {
    loop {
        if let Some(signal) = signals::received() {
            stop(running);
            return Ok(128 + signal);
        }
        let mut failed = None;
        for app in running.iter_mut().filter(|app| app.ended.is_none()) {
            match app.child.try_wait() {
                Ok(Some(status)) => {
                    app.ended = Some(status);
                    eprintln!("blade: app {} ended ({status})", app.app);
                    if !status.success() {
                        failed.get_or_insert(Ok(status_code(status)));
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    failed = Some(Err(format!("app {}: cannot read its status: {error}", app.app)));
                    break;
                }
            }
        }
        if let Some(outcome) = failed {
            stop(running);
            return outcome;
        }
        if running.iter().all(|app| app.ended.is_some()) {
            return Ok(0);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(unix)]
/// SIGTERM to every app still running, SIGKILL after the grace, and wait for each.
fn stop<P: Process>(running: &mut [Running<P>]) {
    for app in running.iter_mut().filter(|app| app.ended.is_none()) {
        app.child.terminate();
    }
    let deadline = Instant::now() + GRACE;
    for app in running.iter_mut().filter(|app| app.ended.is_none()) {
        loop {
            match app.child.try_wait() {
                Ok(Some(status)) => {
                    app.ended = Some(status);
                    break;
                }
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
                _ => {
                    let _ = app.child.kill();
                    app.ended = app.child.wait().ok();
                    break;
                }
            }
        }
        if let Some(status) = app.ended {
            eprintln!("blade: app {} stopped ({status})", app.app);
        }
    }
}

fn status_code(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    status.code().unwrap_or(1)
}

/// Copies `from` line by line to Blade's stdout (or stderr), each line behind `prefix`.
fn pump(from: impl std::io::Read + Send + 'static, prefix: String, error: bool) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        use std::io::{BufRead, Write};
        let mut reader = std::io::BufReader::new(from);
        let mut line = Vec::new();
        loop {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if !line.ends_with(b"\n") {
                        line.push(b'\n');
                    }
                    let written = if error {
                        let mut out = std::io::stderr().lock();
                        out.write_all(prefix.as_bytes()).and_then(|()| out.write_all(&line))
                    } else {
                        let mut out = std::io::stdout().lock();
                        out.write_all(prefix.as_bytes()).and_then(|()| out.write_all(&line)).and_then(|()| out.flush())
                    };
                    if written.is_err() {
                        break;
                    }
                }
            }
        }
    })
}

#[cfg(unix)]
mod signals {
    use signal_hook::consts::{SIGINT, SIGTERM};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    struct Installed {
        ids: Vec<signal_hook::SigId>,
        flags: [(i32, Arc<AtomicBool>); 2],
    }

    static INSTALLED: Mutex<Option<Installed>> = Mutex::new(None);

    /// SIGINT and SIGTERM are noted instead of ending Blade, so it can stop and reap the apps. A handler (not
    /// SIG_IGN) is reset by exec, so the apps start with the default disposition.
    pub fn install() {
        let flags = [(SIGINT, Arc::new(AtomicBool::new(false))), (SIGTERM, Arc::new(AtomicBool::new(false)))];
        let ids = flags
            .iter()
            .filter_map(|(signal, flag)| signal_hook::flag::register(*signal, Arc::clone(flag)).ok())
            .collect();
        *INSTALLED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Installed { ids, flags });
    }

    pub fn restore() {
        if let Some(installed) = INSTALLED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take() {
            for id in installed.ids {
                signal_hook::low_level::unregister(id);
            }
        }
    }

    pub fn received() -> Option<i32> {
        let installed = INSTALLED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        installed.as_ref()?.flags.iter().find(|(_, flag)| flag.load(Ordering::SeqCst)).map(|(signal, _)| *signal)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::os::unix::process::ExitStatusExt;
    use std::rc::Rc;

    /// What happened to a scripted app.
    #[derive(Default)]
    struct Log {
        terminated: bool,
        killed: bool,
    }

    /// A stand-in for a child: runs until asked to end, or reports that its status cannot be read.
    struct Scripted {
        broken: bool,
        log: Rc<RefCell<Log>>,
    }

    impl Process for Scripted {
        fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
            if self.broken {
                return Err(std::io::Error::from_raw_os_error(10)); // ECHILD
            }
            let log = self.log.borrow();
            Ok((log.terminated || log.killed).then(|| ExitStatus::from_raw(15)))
        }

        fn terminate(&mut self) {
            self.log.borrow_mut().terminated = true;
        }

        fn kill(&mut self) -> std::io::Result<()> {
            self.log.borrow_mut().killed = true;
            Ok(())
        }

        fn wait(&mut self) -> std::io::Result<ExitStatus> {
            if self.broken { Err(std::io::Error::from_raw_os_error(10)) } else { Ok(ExitStatus::from_raw(9)) }
        }
    }

    fn app(name: &str, broken: bool) -> (Running<Scripted>, Rc<RefCell<Log>>) {
        let log = Rc::new(RefCell::new(Log::default()));
        let child = Scripted { broken, log: Rc::clone(&log) };
        (Running { app: name.to_string(), child, ended: None }, log)
    }

    /// #1466: an app whose status cannot be read ends the watch with an error, and the apps still running are
    /// stopped first, before and after it in the list; none is left behind.
    #[test]
    fn a_status_that_cannot_be_read_stops_every_app() {
        let (before, before_log) = app("cmd/before", false);
        let (broken, broken_log) = app("cmd/broken", true);
        let (after, after_log) = app("cmd/after", false);
        let mut running = vec![before, broken, after];
        let error = supervise(&mut running).unwrap_err();
        assert!(error.starts_with("app cmd/broken: cannot read its status"), "{error}");
        for (name, log) in [("before", &before_log), ("after", &after_log)] {
            assert!(log.borrow().terminated, "{name} was not stopped");
            assert!(!log.borrow().killed, "{name} ended on SIGTERM and needs no SIGKILL");
        }
        assert!(running[0].ended.is_some() && running[2].ended.is_some());
        // The broken one is asked to end too, and killed when its status still cannot be read.
        assert!(broken_log.borrow().terminated && broken_log.borrow().killed);
    }
}
