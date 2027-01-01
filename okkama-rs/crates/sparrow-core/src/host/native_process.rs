//! Process ABI is a thin typed owner around Tokio children and OS pipes.
use crate::host::{
    Error,
    handle::Handle,
    {Outcome, ProviderError},
    native_io::Output,
    process_host::{self, Captured, Child, Command, Pipes, Refused},
    *,
};
use num_traits::ToPrimitive;
use okkama_runtime_abi::{Native, NativeFailure};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::Rc,
};
use tokio::process::{ChildStderr, ChildStdin, ChildStdout};
/// The places of a child's streams in `State::busy`.
const INPUT: usize = 0;
const OUTPUT: usize = 1;
const ERRORS: usize = 2;
/// The pipes of a running child.
#[derive(Debug, Default)]
pub(crate) struct State {
    input: Option<ChildStdin>,
    output: Option<ChildStdout>,
    errors: Option<ChildStderr>,
    finished: bool,
    closed: bool,
    /// A stream away in a pending operation.
    busy: [bool; 3],
}
/// A child and its pipes. It is killed and reaped when it goes ([`Child`]).
#[derive(Debug)]
pub(crate) struct Process {
    program: String,
    child: Rc<Child>,
    state: Rc<RefCell<State>>,
}
/// A stream away in a pending asynchronous read or write (#196). The guard
/// lives in the request's future, so it is dropped both when the operation
/// ends and when the request is cancelled (a `Within` timeout, a cancelled
/// task): either way the stream goes back to the state and `busy` clears
/// (#1010). Reads are cancel-safe, so nothing read is lost; a cancelled write
/// may have written a prefix of its bytes.
struct Away<S> {
    owner: Rc<RefCell<State>>,
    slot: usize,
    stream: Option<S>,
    give_back: fn(&mut State, S),
}
impl<S> Away<S> {
    /// Takes `stream`, just taken from `state`, the borrowed state of `owner`.
    fn new(owner: &Rc<RefCell<State>>, state: &mut State, slot: usize, stream: S, give_back: fn(&mut State, S)) -> Self {
        state.busy[slot] = true;
        Self { owner: owner.clone(), slot, stream: Some(stream), give_back }
    }
    fn stream(&mut self) -> &mut S {
        self.stream.as_mut().expect("the stream is away until the guard drops")
    }
}
impl<S> Drop for Away<S> {
    fn drop(&mut self) {
        // The state is never borrowed across an await; if it were, the stream
        // would go with the state, which is closing then.
        let Ok(mut state) = self.owner.try_borrow_mut() else { return };
        state.busy[self.slot] = false;
        if let Some(stream) = self.stream.take()
            && !state.closed
        {
            (self.give_back)(&mut state, stream);
        }
    }
}
#[derive(Debug)]
pub(crate) enum ProcessHandle {
    Process(Rc<Process>),
    Captured(Rc<Captured>),
}
impl Output for Captured {
    fn publish(self: Box<Self>, h: &mut Heap) -> Result<Slot, crate::natives::Refusal> {
        h.process_new(ProcessHandle::Captured(Rc::new(*self))).map_err(Into::into)
    }
}
fn failure(n: Native, code: &str, message: &str) -> NativeFailure {
    NativeFailure {
        domain: "core.process".into(),
        code: code.into(),
        operation: n.symbol().into(),
        message: message.into(),
    }
}
fn fail(n: Native, code: &str, message: &str) -> ProviderError {
    ProviderError::Native(failure(n, code, message))
}
fn host(n: Native, error: std::io::Error) -> NativeFailure {
    match crate::host::native_fs::host(n, error) {
        ProviderError::Native(mut e) => {
            e.domain = "core.process".into();
            e
        }
        _ => unreachable!(),
    }
}
/// Why a command did not start, for `ProcessFailure` of `os/process`: the
/// message is the program, the directory, or the program and the reason.
fn refused(n: Native, why: Refused) -> ProviderError {
    match why {
        Refused::Program(program) => fail(n, "not_found", &program),
        Refused::Directory(directory) => fail(n, "missing_directory", &directory),
        Refused::Host(program, reason) => fail(n, "refused", &format!("{program}: {}", host(n, reason).message)),
    }
}
/// The place of a command, a small integer that Okkama counted.
fn index(v: Slot) -> usize {
    v.bits as usize
}
pub(crate) fn handles(n: Native) -> bool {
    n.symbol().starts_with("runtime/process@1::")
}
impl Heap {
    fn process_new(&mut self, state: ProcessHandle) -> Result<Slot, Error> {
        Ok(Slot {
            tag: HANDLE,
            bits: self.handles.allocate(Handle::Process(state))?,
        })
    }
    fn process_handle(&self, v: Slot) -> Result<&ProcessHandle, Error> {
        if v.kind() != HANDLE {
            return Err(Error("expected process handle".into()));
        }
        match self.handles.get(v.bits)? {
            Handle::Process(state) => Ok(state),
            _ => Err(Error("expected process handle".into())),
        }
    }
    fn process(&self, v: Slot) -> Result<Rc<Process>, Error> {
        match self.process_handle(v)? {
            ProcessHandle::Process(process) => Ok(process.clone()),
            _ => Err(Error("expected ProcessState".into())),
        }
    }
    fn captured(&self, v: Slot) -> Result<Rc<Captured>, Error> {
        match self.process_handle(v)? {
            ProcessHandle::Captured(captured) => Ok(captured.clone()),
            _ => Err(Error("expected CapturedProcess".into())),
        }
    }
    /// The command of `a`: program, arguments, directory and environment.
    fn process_command(&mut self, n: Native, a: [Slot; 4]) -> Result<Command, ProviderError> {
        let checked = |s: &str| {
            if s.contains('\0') {
                Err(fail(n, "invalid_input", "a command has no NUL"))
            } else {
                Ok(s.to_owned())
            }
        };
        let program = checked(self.text(a[0])?)?;
        if program.is_empty() {
            return Err(fail(n, "invalid_input", "a command has a program"));
        }
        let arguments = self
            .elements(a[1])?
            .iter()
            .map(|v| checked(self.text(*v)?))
            .collect::<Result<Vec<_>, ProviderError>>()?;
        let directory = checked(self.text(a[2])?)?;
        if a[3].kind() != MAP {
            return Err(Error("expected environment map".into()).into());
        }
        let mut environment = BTreeMap::new();
        for (k, v) in self.map_entries(a[3])? {
            let name = checked(self.text(k)?)?;
            if name.is_empty() || name.contains('=') {
                return Err(fail(n, "invalid_input", "the name of a variable is not empty and has no ="));
            }
            environment.insert(name, checked(self.text(v)?)?);
        }
        Ok(Command {
            program,
            arguments,
            directory: self.working_directory()?.join(directory),
            environment,
        })
    }
    /// A limit in bytes: positive, and as large as the host can count.
    fn process_limit(&self, n: Native, v: Slot) -> Result<u64, ProviderError> {
        let limit = self.bigint(v)?;
        if *limit <= 0.into() {
            return Err(fail(n, "invalid_input", "a limit is a byte or more"));
        }
        Ok(limit.to_u64().unwrap_or(u64::MAX))
    }
    fn process_capture(&mut self, n: Native, a: &[Slot]) -> Result<Slot, ProviderError> {
        let columns = a[..5].iter().map(|v| self.elements(*v)).collect::<Result<Vec<_>, _>>()?;
        let count = columns[0].len();
        if count == 0 || columns.iter().any(|column| column.len() != count) {
            return Err(fail(n, "invalid_input", "a capture has a command or more"));
        }
        let mut commands = vec![];
        let mut limits = vec![];
        for i in 0..count {
            commands.push(self.process_command(n, [columns[0][i], columns[1][i], columns[2][i], columns[3][i]])?);
            limits.push(self.process_limit(n, columns[4][i])?);
        }
        let payload = self.native_bytes(a[5])?;
        let spawned = process_host::launch(&commands, Pipes { input: true, output: true }).map_err(|why| refused(n, why))?;
        let children = spawned.iter().map(|s| s.child.clone()).collect::<Vec<_>>();
        let body = async move { process_host::capture(spawned, payload, limits).await.map_err(|e| host(n, e)) };
        let cleanup = Box::new(move || {
            for child in &children {
                let _ = child.start_kill();
            }
            Box::pin(async move {
                for child in children {
                    child.terminate().await.map_err(|e| host(n, e))?;
                }
                Ok(())
            }) as std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), NativeFailure>>>>
        });
        Ok(self.native_io_with_cleanup(body, Some(cleanup))?)
    }
    pub(crate) fn native_process(&mut self, n: Native, a: &[Slot]) -> Result<Outcome, Error> {
        match self.process_execute(n, a) {
            Ok(v) => Ok(Outcome::Value(v)),
            Err(ProviderError::Engine(e)) => Err(e),
            // An async native answers a Future in every case: its refusal is
            // a Future that has already failed, as in `native_unix`.
            Err(ProviderError::Native(e)) => {
                let payload = self.native_failure_new(e)?;
                let failure = self.failure_new(crate::host::FailureKind::Native(payload))?;
                if n.signature().is_async {
                    self.future_with_state(crate::host::State::Ready(Err(failure)))
                        .map(Outcome::Value)
                } else {
                    Ok(Outcome::Failure(failure))
                }
            }
        }
    }
    fn process_execute(&mut self, n: Native, a: &[Slot]) -> Result<Slot, ProviderError> {
        use Native::*;
        let yes = Slot::boolean(true);
        match n {
            ProcessProcessCurrentId => return Ok(Slot::small(i64::from(std::process::id()))),
            ProcessPreforkWorker => return Ok(Slot::small(i64::from(crate::prefork::worker()))),
            ProcessPreforkStop => {
                crate::prefork::stop();
                return Ok(yes);
            }
            ProcessPreforkSupervise => {
                let ended = crate::prefork::supervise(self.int64(a[0])?.unwrap_or(i64::MAX)).map_err(|why| fail(n, "refused", &why))?;
                return Ok(self.native_io(async move { ended.await.map(|()| true).map_err(|why| failure(n, "failed", &why)) })?);
            }
            ProcessProcessArguments => {
                let args = self.arguments.clone();
                let values = args
                    .into_iter()
                    .map(|a| self.native_byte_array(a))
                    .collect::<Result<Vec<_>, _>>()?;
                return Ok(self.allocate_array(values)?);
            }
            ProcessProcessStart => {
                let command = self.process_command(n, [a[0], a[1], a[2], a[3]])?;
                let pipes = Pipes { input: a[4].bits != 0, output: a[5].bits != 0 };
                let one = process_host::launch(std::slice::from_ref(&command), pipes)
                    .map_err(|why| refused(n, why))?
                    .remove(0);
                let state = State { input: one.input, output: one.output, errors: one.errors, ..State::default() };
                return Ok(self.process_new(ProcessHandle::Process(Rc::new(Process {
                    program: command.program,
                    child: one.child,
                    state: Rc::new(RefCell::new(state)),
                })))?);
            }
            ProcessProcessCapture => return self.process_capture(n, a),
            ProcessCapturedExit => {
                let ending = self.captured(a[0])?.endings.get(index(a[1])).copied();
                return Ok(Slot::small(ending.ok_or_else(|| Error("no such command".into()))?));
            }
            ProcessCapturedOverflow => {
                return Ok(Slot::small(self.captured(a[0])?.overflow.map_or(-1, |index| index as i64)));
            }
            ProcessCapturedOutput => {
                let captured = self.captured(a[0])?;
                return Ok(self.native_byte_array(captured.output.clone())?);
            }
            ProcessCapturedErrors => {
                let errors = self.captured(a[0])?.errors.get(index(a[1])).cloned();
                return Ok(self.native_byte_array(errors.ok_or_else(|| Error("no such command".into()))?)?);
            }
            _ => {}
        }
        let process = self.process(a[0])?;
        let child = &process.child;
        let failed = |e| ProviderError::Native(host(n, e));
        let mut state = process.state.borrow_mut();
        match n {
            ProcessProcessId => Ok(Slot::small(i64::from(child.pid))),
            ProcessProcessRunning => Ok(Slot::boolean(child.running().map_err(failed)?)),
            ProcessProcessExit => {
                let child = child.clone();
                Ok(self.native_io(async move {
                    child.wait().await.map(process_host::ending).map_err(|e| host(n, e))
                })?)
            }
            ProcessProcessSignal => {
                let signal = self
                    .int64(a[1])?
                    .and_then(|number| i32::try_from(number).ok())
                    .and_then(rustix::process::Signal::from_named_raw)
                    .ok_or_else(|| fail(n, "invalid_input", "there is no such signal here"))?;
                Ok(Slot::boolean(child.signal(signal).map_err(failed)?))
            }
            ProcessProcessClose => {
                *state = State { closed: true, busy: state.busy, ..State::default() };
                child.close().map_err(failed)?;
                Ok(yes)
            }
            ProcessProcessClosed => Ok(Slot::boolean(state.closed)),
            ProcessProcessFinish => {
                state.finished = true;
                state.input.take();
                Ok(yes)
            }
            _ if state.closed => Err(fail(n, "already_closed", "the process is closed")),
            ProcessProcessWrite => {
                if state.finished {
                    return Err(fail(n, "already_closed", "the input of the process is finished"));
                }
                if state.busy[INPUT] {
                    return Err(fail(n, "busy", "one write at a time"));
                }
                let bytes = self.native_bytes(a[1])?;
                let Some(stream) = state.input.take() else {
                    return Err(fail(n, "broken_pipe", &process.program));
                };
                let mut away = Away::new(&process.state, &mut state, INPUT, stream, |state, stream| {
                    if !state.finished {
                        state.input = Some(stream);
                    }
                });
                let program = process.program.clone();
                Ok(self.native_io(async move {
                    use tokio::io::AsyncWriteExt;
                    match away.stream().write_all(&bytes).await {
                        Ok(()) => Ok(true),
                        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Err(failure(n, "broken_pipe", &program)),
                        Err(e) => Err(host(n, e)),
                    }
                })?)
            }
            ProcessProcessRead => {
                let errors = a[1].bits != 0;
                let limit = self.process_limit(n, a[2])?.min(65536) as usize;
                if state.busy[if errors { ERRORS } else { OUTPUT }] {
                    return Err(fail(n, "busy", "one read at a time"));
                }
                if errors {
                    let away = state.errors.take().map(|stream| {
                        Away::new(&process.state, &mut state, ERRORS, stream, |state, stream| state.errors = Some(stream))
                    });
                    Ok(self.native_io(async move { piece(away, limit).await.map_err(|e| host(n, e)) })?)
                } else {
                    let away = state.output.take().map(|stream| {
                        Away::new(&process.state, &mut state, OUTPUT, stream, |state, stream| state.output = Some(stream))
                    });
                    Ok(self.native_io(async move { piece(away, limit).await.map_err(|e| host(n, e)) })?)
                }
            }
            _ => Err(Error("unsupported process native".into()).into()),
        }
    }
}
/// At most `limit` bytes of the stream away in `away`; none at the end, or of
/// a stream that is not a pipe of ours.
async fn piece<S: tokio::io::AsyncRead + Unpin>(away: Option<Away<S>>, limit: usize) -> std::io::Result<Vec<u8>> {
    use tokio::io::AsyncReadExt;
    let mut bytes = Vec::with_capacity(limit);
    if let Some(mut away) = away {
        away.stream().take(limit as u64).read_buf(&mut bytes).await?;
    }
    Ok(bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context, Poll, Waker};

    fn away(owner: &Rc<RefCell<State>>, slot: usize) -> Away<u8> {
        // Marks the stream as given back.
        Away::new(owner, &mut owner.borrow_mut(), slot, 7, |state, _| state.finished = true)
    }

    /// #1010: a request cancelled while its stream is away (a `Within`
    /// timeout drops the future mid-read) gives the stream back and clears
    /// `busy`, as a finished one does.
    #[test]
    fn a_cancelled_operation_gives_the_stream_back() {
        let owner = Rc::new(RefCell::new(State::default()));
        let mut guard = away(&owner, OUTPUT);
        let mut request = Box::pin(async move {
            let _stream = guard.stream();
            std::future::pending::<()>().await;
            drop(guard);
        });
        assert!(request.as_mut().poll(&mut Context::from_waker(Waker::noop())) == Poll::Pending);
        assert!(owner.borrow().busy[OUTPUT], "away while the request waits");
        drop(request);
        let state = owner.borrow();
        assert!(!state.busy[OUTPUT] && state.finished, "back after the cancellation");
    }

    /// #1010: a stream that comes back to a closed process is dropped, and
    /// `busy` still clears.
    #[test]
    fn a_closed_process_does_not_take_the_stream_back() {
        let owner = Rc::new(RefCell::new(State::default()));
        let guard = away(&owner, INPUT);
        owner.borrow_mut().closed = true;
        drop(guard);
        let state = owner.borrow();
        assert!(!state.busy[INPUT] && !state.finished);
    }

    /// #1006: every async process native refuses with a Future that has
    /// already failed (none is left out of a hand-kept list); a synchronous
    /// one refuses with the failure itself.
    #[test]
    fn an_async_process_native_refuses_with_a_failed_future() {
        use crate::host::State as Settled;
        use okkama_sparrow::{ObjectDecl, Program, Type, TypeRef};
        let program = Program {
            types: vec![Type::Str],
            objects: vec![ObjectDecl {
                name: "NativeFailure".into(),
                fields: ["domain", "code", "operation", "message"]
                    .iter()
                    .map(|name| (name.to_string(), TypeRef(0)))
                    .collect(),
                does: vec![],
                destroy: None,
                order: vec![],
                builtin: true,
            }],
            ..Program::default()
        };
        let mut runtime = Runtime::new(crate::program::Loaded::new(program)).unwrap();
        crate::host::with_host(&mut runtime, true, |heap| {
            let program = heap.allocate_text("true".into()).unwrap();
            let missing = heap.allocate_text("okkama-no-such-program-7f3a".into()).unwrap();
            let directory = heap.allocate_text("/".into()).unwrap();
            let none = heap.allocate_array(vec![]).unwrap();
            let environment = heap.map_new([].into_iter()).unwrap();
            let pipes = Slot::boolean(true);
            let start = |program| vec![program, none, directory, environment, pipes, pipes];
            let Outcome::Value(process) = heap.native_process(Native::ProcessProcessStart, &start(program)).unwrap() else {
                panic!("a process")
            };
            let refused = heap.native_process(Native::ProcessProcessStart, &start(missing)).unwrap();
            assert!(matches!(refused, Outcome::Failure(_)), "a synchronous native: {refused:?}");
            heap.native_process(Native::ProcessProcessClose, &[process]).unwrap();
            let bytes = heap.native_byte_array(b"x".to_vec()).unwrap();
            let one = Slot::small(1);
            let calls = [
                (Native::ProcessProcessRead, vec![process, pipes, one]),
                (Native::ProcessProcessWrite, vec![process, bytes]),
                (Native::ProcessProcessCapture, vec![none, none, none, none, none, bytes]),
                (Native::ProcessPreforkSupervise, vec![one]),
            ];
            // Waiting for a process never refuses.
            let asynchronous: std::collections::BTreeSet<&str> = Native::ALL
                .iter()
                .filter(|n| n.module() == "runtime/process" && n.signature().is_async && **n != Native::ProcessProcessExit)
                .map(|n| n.symbol())
                .collect();
            let tried = calls.iter().map(|(n, _)| n.symbol()).collect();
            assert_eq!(asynchronous, tried, "every async process native is tried");
            for (native, arguments) in calls {
                // A closed process, a capture without commands, no program to start again.
                let Outcome::Value(future) = heap.native_process(native, &arguments).unwrap() else {
                    panic!("{native:?} refused without a Future")
                };
                let cell = heap.future(future).unwrap();
                assert!(cell.io.is_none(), "{native:?} left a request");
                assert!(matches!(cell.state, Settled::Ready(Err(_))), "{native:?}: {:?}", cell.state);
            }
        });
    }
}
