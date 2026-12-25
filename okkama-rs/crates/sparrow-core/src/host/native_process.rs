//! Process ABI is a thin typed owner around Tokio children and OS pipes.
use crate::host::{
    Error,
    handle::Handle,
    {Outcome, ProviderError},
    native_io::Output,
    process_host::{self, Captured, Child, Command},
    *,
};
use okkama_runtime_abi::{Native, NativeFailure};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs::File,
    io::{Read, Write},
    os::unix::process::ExitStatusExt,
    rc::Rc,
};
#[derive(Debug, Default)]
pub(crate) struct State {
    child: Option<Rc<Child>>,
    input: Option<File>,
    output: Option<File>,
    errors: Option<File>,
    input_closed: bool,
    closed: bool,
    capturing: bool,
    /// The streams read or written asynchronously (#196): once a stream is
    /// used so, it stays a tokio stream here.
    input_async: Option<tokio::process::ChildStdin>,
    output_async: Option<tokio::process::ChildStdout>,
    errors_async: Option<tokio::process::ChildStderr>,
    /// A stream away in a pending operation: input, output, errors.
    busy: [bool; 3],
}
impl State {
    fn close(&mut self) -> std::io::Result<()> {
        self.closed = true;
        self.input_closed = true;
        self.input.take();
        self.output.take();
        self.errors.take();
        self.input_async.take();
        self.output_async.take();
        self.errors_async.take();
        if let Some(child) = &self.child {
            child.close()?;
        }
        Ok(())
    }
    /// Whether output (`slot` 1) or errors (2) moved to the async side: a
    /// stream read asynchronously once is read so afterwards (#196, #1010).
    fn read_asynchronously(&self, slot: usize) -> bool {
        let moved = match slot {
            1 => self.output_async.is_some(),
            _ => self.errors_async.is_some(),
        };
        moved || self.busy[slot]
    }
    fn cancel(&mut self) {
        self.closed = true;
        self.input_closed = true;
        self.input.take();
        self.output.take();
        self.errors.take();
        self.input_async.take();
        self.output_async.take();
        self.errors_async.take();
    }
}
impl Drop for State {
    fn drop(&mut self) {
        let _ = self.close();
    }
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
#[derive(Debug, Default)]
pub(crate) struct Pipeline {
    commands: Vec<Command>,
    children: Vec<Rc<Child>>,
    started: bool,
    closed: bool,
    capturing: bool,
}
impl Drop for Pipeline {
    fn drop(&mut self) {
        for child in &self.children {
            let _ = child.close();
        }
    }
}
#[derive(Debug)]
pub(crate) enum ProcessHandle {
    State(Rc<RefCell<State>>),
    Pipeline(Rc<RefCell<Pipeline>>),
    Captured(Rc<Captured>),
}
impl Output for Captured {
    fn publish(self: Box<Self>, h: &mut Heap) -> Result<Slot, crate::natives::Refusal> {
        h.process_new(ProcessHandle::Captured(Rc::new(*self))).map_err(Into::into)
    }
}
struct Status(std::process::ExitStatus);
impl Output for Status {
    fn publish(self: Box<Self>, h: &mut Heap) -> Result<Slot, crate::natives::Refusal> {
        h.process_status(self.0).map_err(Into::into)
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
    fn process_state(&self, v: Slot) -> Result<Rc<RefCell<State>>, Error> {
        match self.process_handle(v)? {
            ProcessHandle::State(state) => Ok(state.clone()),
            _ => Err(Error("expected ProcessState".into())),
        }
    }
    fn process_pipeline(&self, v: Slot) -> Result<Rc<RefCell<Pipeline>>, Error> {
        match self.process_handle(v)? {
            ProcessHandle::Pipeline(state) => Ok(state.clone()),
            _ => Err(Error("expected PipelineState".into())),
        }
    }
    fn process_status(&mut self, status: std::process::ExitStatus) -> Result<Slot, Error> {
        let (state, code) = if let Some(signal) = status.signal() {
            (
                2,
                match signal {
                    libc::SIGTERM => 1,
                    libc::SIGKILL => 2,
                    libc::SIGINT => 3,
                    _ => 0,
                },
            )
        } else {
            (1, i64::from(status.code().unwrap_or(0)))
        };
        let state_key = self.allocate_text("state".into())?;
        let code_key = self.allocate_text("code".into())?;
        self.map_new(
            [
                (state_key, Slot::small(state)),
                (code_key, Slot::small(code)),
            ]
            .into_iter(),
        )
    }
    fn process_command(&mut self, n: Native, a: &[Slot]) -> Result<Command, ProviderError> {
        let checked = |s: &str| {
            if s.contains('\0') {
                Err(fail(n, "invalid_input", "Process text contains NUL"))
            } else {
                Ok(s.to_owned())
            }
        };
        let program = checked(self.text(a[1])?)?;
        let directory = checked(self.text(a[3])?)?;
        if program.is_empty() || directory.is_empty() {
            return Err(fail(
                n,
                "invalid_input",
                "Program and directory must be nonempty",
            ));
        }
        let arguments = self
            .elements(a[2])?
            .iter()
            .map(|v| checked(self.text(*v)?))
            .collect::<Result<Vec<_>, ProviderError>>()?;
        if a[4].kind() != MAP {
            return Err(Error("expected environment map".into()).into());
        }
        let mut environment = BTreeMap::new();
        for (k, v) in self.map_entries(a[4])? {
            let name = checked(self.text(k)?)?;
            if name.is_empty() || name.contains('=') {
                return Err(fail(n, "invalid_input", "Invalid process environment name"));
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
            ProcessProcessStateCreate => {
                return Ok(self.process_new(ProcessHandle::State(Rc::new(RefCell::new(
                    State::default(),
                ))))?);
            }
            ProcessPipelineStateCreate => {
                return Ok(
                    self.process_new(ProcessHandle::Pipeline(Rc::new(RefCell::new(
                        Pipeline::default(),
                    ))))?,
                );
            }
            _ => {}
        }
        if n.symbol().contains("::captured_") {
            let ProcessHandle::Captured(result) = self.process_handle(a[0])? else {
                return Err(Error("expected captured process".into()).into());
            };
            let result = result.clone();
            return match n {
                ProcessCapturedProcessStatus => Ok(self.process_status(result.statuses[0])?),
                ProcessCapturedPipelineStatuses => {
                    let values = result
                        .statuses
                        .iter()
                        .map(|s| self.process_status(*s))
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(self.allocate_array(values)?)
                }
                ProcessCapturedProcessOverflow | ProcessCapturedPipelineOverflowStream => {
                    Ok(Slot::small(result.overflow.0))
                }
                ProcessCapturedPipelineOverflowIndex => Ok(Slot::small(result.overflow.1)),
                ProcessCapturedProcessOutput | ProcessCapturedPipelineOutput => {
                    Ok(self.native_byte_array(result.output.clone())?)
                }
                ProcessCapturedProcessErrors => {
                    Ok(self.native_byte_array(result.errors[0].clone())?)
                }
                ProcessCapturedPipelineErrors => {
                    let values = result
                        .errors
                        .iter()
                        .map(|b| self.native_byte_array(b.clone()))
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(self.allocate_array(values)?)
                }
                _ => Err(Error("unsupported captured process native".into()).into()),
            };
        }
        if matches!(n, ProcessPipelineStateAdd | ProcessPipelineStateCapture) {
            let shared = self.process_pipeline(a[0])?;
            let mut state = shared.borrow_mut();
            if state.closed {
                return Err(fail(n, "already_closed", "Pipeline is closed"));
            }
            if state.started || state.capturing {
                return Err(fail(n, "invalid_input", "Pipeline has already started"));
            }
            if n == ProcessPipelineStateAdd {
                state.commands.push(self.process_command(n, a)?);
                return Ok(yes);
            }
            let limit = self.bigint(a[2])?.into_owned();
            if limit <= 0.into() {
                return Err(fail(n, "invalid_input", "Capture limit must be positive"));
            }
            use num_traits::ToPrimitive;
            let limit = limit.to_i64().unwrap_or(i64::MAX) as u64;
            if state.commands.is_empty() {
                return Err(fail(n, "invalid_input", "Pipeline must contain a command"));
            }
            let mut spawned = process_host::launch(&state.commands)
                .map_err(|e| ProviderError::Native(host(n, e)))?;
            let children = spawned.iter().map(|s| s.child.clone()).collect::<Vec<_>>();
            state.children = children.clone();
            state.started = true;
            state.capturing = true;
            let input = spawned.first_mut().and_then(|s| s.input.take());
            let output = spawned.last_mut().and_then(|s| s.output.take());
            let errors = spawned.iter_mut().map(|s| s.errors.take()).collect();
            let payload = self.native_bytes(a[1])?;
            drop(state);
            let cancelled = shared.clone();
            let cleanup_children = children.clone();
            let body = async move {
                let result =
                    process_host::capture(children.clone(), input, output, errors, payload, limit)
                        .await;
                if result.is_err() {
                    for child in &children {
                        let _ = child.start_kill();
                    }
                    for child in &children {
                        let _ = child.wait().await;
                    }
                }
                shared.borrow_mut().closed = true;
                result.map_err(|e| host(n, e))
            };
            let cleanup = Box::new(move || {
                cancelled.borrow_mut().closed = true;
                for child in &cleanup_children {
                    let _ = child.start_kill();
                }
                Box::pin(async move {
                    for child in cleanup_children {
                        child.terminate().await.map_err(|e| host(n, e))?;
                    }
                    Ok(())
                })
                    as std::pin::Pin<
                        Box<dyn std::future::Future<Output = Result<(), NativeFailure>>>,
                    >
            });
            return Ok(self.native_io_with_cleanup(body, Some(cleanup))?);
        }
        let shared = self.process_state(a[0])?;
        let mut state = shared.borrow_mut();
        if n == ProcessProcessStateClose {
            state
                .close()
                .map_err(|e| ProviderError::Native(host(n, e)))?;
            return Ok(yes);
        }
        if n == ProcessProcessStateInputClosed {
            return Ok(Slot::boolean(state.closed || state.input_closed));
        }
        if n == ProcessProcessStateInputClose && (state.closed || state.input_closed) {
            return Ok(yes);
        }
        if state.closed {
            return Err(fail(n, "already_closed", "Process is closed"));
        }
        if n == ProcessProcessStateStarted {
            return Ok(Slot::boolean(state.child.is_some()));
        }
        if n == ProcessProcessStateStart {
            if state.child.is_some() {
                return Ok(yes);
            }
            let command = self.process_command(n, a)?;
            let mut spawned = process_host::launch(&[command])
                .map_err(|e| ProviderError::Native(host(n, e)))?
                .remove(0);
            state.child = Some(spawned.child);
            state.input = spawned.input.take();
            state.output = spawned.output.take();
            state.errors = spawned.errors.take();
            return Ok(yes);
        }
        let child = state
            .child
            .clone()
            .ok_or_else(|| fail(n, "invalid_input", "Process has not started"))?;
        match n {
            ProcessProcessStateId => Ok(Slot::small(i64::from(child.pid))),
            ProcessProcessStateRunning => Ok(Slot::boolean(
                child
                    .running()
                    .map_err(|e| ProviderError::Native(host(n, e)))?,
            )),
            ProcessProcessStateExit => Ok(self.native_io(async move {
                child.wait().await.map(Status).map_err(|e| host(n, e))
            })?),
            ProcessProcessStateSignal => {
                let signal = match self.int64(a[1])? {
                    Some(0) => rustix::process::Signal::INT,
                    Some(1) => rustix::process::Signal::TERM,
                    Some(2) => rustix::process::Signal::KILL,
                    _ => return Err(fail(n, "unsupported", "Unsupported process signal")),
                };
                child
                    .signal(signal)
                    .map_err(|e| ProviderError::Native(host(n, e)))?;
                Ok(yes)
            }
            ProcessProcessStateInputClose => {
                state.input_closed = true;
                state.input.take();
                state.input_async.take();
                Ok(yes)
            }
            ProcessProcessStateInputFlush | ProcessProcessStateInputWrite => {
                if state.input_closed {
                    return Err(fail(n, "already_closed", "Process input is closed"));
                }
                if n == ProcessProcessStateInputFlush {
                    return Ok(yes);
                }
                let bytes = self.native_bytes(a[1])?;
                if bytes.is_empty() {
                    return Ok(Slot::small(0));
                }
                let input = state
                    .input
                    .as_mut()
                    .ok_or_else(|| fail(n, "broken_pipe", "Process input unavailable"))?;
                input
                    .write_all(&bytes)
                    .and_then(|()| input.flush())
                    .map_err(|e| ProviderError::Native(host(n, e)))?;
                Ok(Slot::small(bytes.len() as i64))
            }
            ProcessProcessStateOutputRead | ProcessProcessStateErrorsRead => {
                let limit = self.bigint(a[1])?.into_owned();
                if limit <= 0.into() {
                    return Err(fail(n, "invalid_input", "Read limit must be positive"));
                }
                use num_traits::ToPrimitive;
                let limit = limit.to_i64().unwrap_or(i64::MAX).min(65536) as usize;
                // A stream read asynchronously once is read so afterwards
                // (`Process.streams`): it has moved to the async side, and a
                // blocking read here would take it for the end (#1010).
                let output = n == ProcessProcessStateOutputRead;
                if state.read_asynchronously(if output { 1 } else { 2 }) {
                    return Err(fail(
                        n,
                        "invalid_input",
                        "This stream is read asynchronously; read it through streams()",
                    ));
                }
                let pipe = if output { &mut state.output } else { &mut state.errors };
                let Some(pipe) = pipe else {
                    return Ok(self.native_byte_array(vec![])?);
                };
                let mut bytes = vec![0; limit];
                let size = loop {
                    match pipe.read(&mut bytes) {
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        result => break result.map_err(|e| ProviderError::Native(host(n, e)))?,
                    }
                };
                bytes.truncate(size);
                Ok(self.native_byte_array(bytes)?)
            }
            ProcessProcessStateOutputReadAsync | ProcessProcessStateErrorsReadAsync => {
                let limit = self.bigint(a[1])?.into_owned();
                if limit <= 0.into() {
                    return Err(fail(n, "invalid_input", "Read limit must be positive"));
                }
                use num_traits::ToPrimitive;
                let limit = limit.to_i64().unwrap_or(i64::MAX).min(65536) as usize;
                let output = n == ProcessProcessStateOutputReadAsync;
                let slot = if output { 1 } else { 2 };
                if state.busy[slot] {
                    return Err(fail(n, "invalid_input", "A read of this stream is already waiting"));
                }
                use tokio::io::AsyncReadExt;
                if output {
                    let stream = match (state.output_async.take(), state.output.take()) {
                        (Some(stream), _) => Some(stream),
                        (None, Some(file)) => {
                            Some(process_host::async_output(file).map_err(|e| ProviderError::Native(host(n, e)))?)
                        }
                        (None, None) => None,
                    };
                    let Some(stream) = stream else {
                        drop(state);
                        return Ok(self.native_io(async move { Ok::<Vec<u8>, NativeFailure>(vec![]) })?);
                    };
                    state.busy[slot] = true;
                    drop(state);
                    let mut away = Away {
                        owner: shared.clone(),
                        slot,
                        stream: Some(stream),
                        give_back: |state, stream| state.output_async = Some(stream),
                    };
                    return Ok(self.native_io(async move {
                        let mut bytes = vec![0; limit];
                        let result = away.stream().read(&mut bytes).await;
                        drop(away);
                        let size = result.map_err(|e| host(n, e))?;
                        bytes.truncate(size);
                        Ok(bytes)
                    })?);
                }
                let stream = match (state.errors_async.take(), state.errors.take()) {
                    (Some(stream), _) => Some(stream),
                    (None, Some(file)) => {
                        Some(process_host::async_errors(file).map_err(|e| ProviderError::Native(host(n, e)))?)
                    }
                    (None, None) => None,
                };
                let Some(stream) = stream else {
                    drop(state);
                    return Ok(self.native_io(async move { Ok::<Vec<u8>, NativeFailure>(vec![]) })?);
                };
                state.busy[slot] = true;
                drop(state);
                let mut away = Away {
                    owner: shared.clone(),
                    slot,
                    stream: Some(stream),
                    give_back: |state, stream| state.errors_async = Some(stream),
                };
                Ok(self.native_io(async move {
                    let mut bytes = vec![0; limit];
                    let result = away.stream().read(&mut bytes).await;
                    drop(away);
                    let size = result.map_err(|e| host(n, e))?;
                    bytes.truncate(size);
                    Ok(bytes)
                })?)
            }
            ProcessProcessStateInputWriteAsync => {
                if state.input_closed {
                    return Err(fail(n, "already_closed", "Process input is closed"));
                }
                if state.busy[0] {
                    return Err(fail(n, "invalid_input", "A write of this stream is already waiting"));
                }
                let bytes = self.native_bytes(a[1])?;
                if bytes.is_empty() {
                    drop(state);
                    return Ok(self.native_io(async move { Ok::<i64, NativeFailure>(0) })?);
                }
                let stream = match (state.input_async.take(), state.input.take()) {
                    (Some(stream), _) => stream,
                    (None, Some(file)) => {
                        process_host::async_input(file).map_err(|e| ProviderError::Native(host(n, e)))?
                    }
                    (None, None) => return Err(fail(n, "broken_pipe", "Process input unavailable")),
                };
                state.busy[0] = true;
                drop(state);
                let mut away = Away {
                    owner: shared.clone(),
                    slot: 0,
                    stream: Some(stream),
                    give_back: |state, stream| {
                        if !state.input_closed {
                            state.input_async = Some(stream);
                        }
                    },
                };
                Ok(self.native_io(async move {
                    use tokio::io::AsyncWriteExt;
                    let result = async {
                        away.stream().write_all(&bytes).await?;
                        away.stream().flush().await
                    }
                    .await;
                    drop(away);
                    result.map_err(|e| host(n, e))?;
                    Ok(bytes.len() as i64)
                })?)
            }
            ProcessProcessStateCapture => {
                let limit = self.bigint(a[2])?.into_owned();
                if limit <= 0.into() {
                    return Err(fail(n, "invalid_input", "Capture limit must be positive"));
                }
                use num_traits::ToPrimitive;
                let limit = limit.to_i64().unwrap_or(i64::MAX) as u64;
                if state.capturing || state.input_closed {
                    return Err(fail(
                        n,
                        "invalid_input",
                        "Process input unavailable for capture",
                    ));
                }
                let payload = self.native_bytes(a[1])?;
                state.capturing = true;
                state.input_closed = true;
                let input = state.input.take();
                let output = state.output.take();
                let errors = vec![state.errors.take()];
                drop(state);
                let cancelled = shared.clone();
                let cleanup_child = child.clone();
                let body = async move {
                    let result = process_host::capture(
                        vec![child.clone()],
                        input,
                        output,
                        errors,
                        payload,
                        limit,
                    )
                    .await;
                    if result.is_err() {
                        let _ = child.terminate().await;
                    }
                    shared.borrow_mut().cancel();
                    result.map_err(|e| host(n, e))
                };
                let cleanup = Box::new(move || {
                    cancelled.borrow_mut().cancel();
                    let _ = cleanup_child.start_kill();
                    Box::pin(async move { cleanup_child.terminate().await.map_err(|e| host(n, e)) })
                        as std::pin::Pin<
                            Box<dyn std::future::Future<Output = Result<(), NativeFailure>>>,
                        >
                });
                Ok(self.native_io_with_cleanup(body, Some(cleanup))?)
            }
            _ => Err(Error("unsupported process native".into()).into()),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context, Poll, Waker};

    fn away(owner: &Rc<RefCell<State>>, slot: usize) -> Away<u8> {
        owner.borrow_mut().busy[slot] = true;
        Away {
            owner: owner.clone(),
            slot,
            stream: Some(7),
            // Marks the stream as given back.
            give_back: |state, _| state.capturing = true,
        }
    }

    /// #1010: a request cancelled while its stream is away (a `Within`
    /// timeout drops the future mid-read) gives the stream back and clears
    /// `busy`, as a finished one does.
    #[test]
    fn a_cancelled_operation_gives_the_stream_back() {
        let owner = Rc::new(RefCell::new(State::default()));
        let mut guard = away(&owner, 1);
        let mut request = Box::pin(async move {
            let _stream = guard.stream();
            std::future::pending::<()>().await;
            drop(guard);
        });
        assert!(request.as_mut().poll(&mut Context::from_waker(Waker::noop())) == Poll::Pending);
        assert!(owner.borrow().busy[1], "away while the request waits");
        drop(request);
        let state = owner.borrow();
        assert!(!state.busy[1] && state.capturing, "back after the cancellation");
    }

    /// #1010: a blocking read after an asynchronous one would take the moved
    /// stream for the end; the stream is known to be on the async side.
    #[test]
    fn a_stream_read_asynchronously_stays_so() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_io().build().unwrap();
        let _entered = runtime.enter();
        let mut state = State::default();
        assert!(!state.read_asynchronously(1) && !state.read_asynchronously(2));
        let (reader, _writer) = std::io::pipe().unwrap();
        let reader = File::from(std::os::fd::OwnedFd::from(reader));
        state.output_async = Some(process_host::async_output(reader).unwrap());
        assert!(state.read_asynchronously(1));
        assert!(!state.read_asynchronously(2));
        state.busy[2] = true;
        assert!(state.read_asynchronously(2), "a read away in a request counts too");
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
                builtin: true,
            }],
            ..Program::default()
        };
        let mut runtime = Runtime::new(crate::program::Loaded::new(program)).unwrap();
        crate::host::with_host(&mut runtime, false, |heap| {
            let Outcome::Value(state) = heap.native_process(Native::ProcessProcessStateCreate, &[]).unwrap() else {
                panic!("process state")
            };
            let Outcome::Value(pipeline) = heap.native_process(Native::ProcessPipelineStateCreate, &[]).unwrap() else {
                panic!("pipeline state")
            };
            let bytes = heap.native_byte_array(b"x".to_vec()).unwrap();
            let one = Slot::small(1);
            let calls = [
                (Native::ProcessProcessStateExit, vec![state]),
                (Native::ProcessProcessStateOutputReadAsync, vec![state, one]),
                (Native::ProcessProcessStateErrorsReadAsync, vec![state, one]),
                (Native::ProcessProcessStateInputWriteAsync, vec![state, bytes]),
                (Native::ProcessProcessStateCapture, vec![state, bytes, one]),
                (Native::ProcessPipelineStateCapture, vec![pipeline, bytes, one]),
                (Native::ProcessPreforkSupervise, vec![one]),
            ];
            let asynchronous: std::collections::BTreeSet<&str> = Native::ALL
                .iter()
                .filter(|n| n.module() == "runtime/process" && n.signature().is_async)
                .map(|n| n.symbol())
                .collect();
            let tried = calls.iter().map(|(n, _)| n.symbol()).collect();
            assert_eq!(asynchronous, tried, "every async process native is tried");
            for (native, arguments) in calls {
                // A process that has not started, a pipeline without commands, no program to start again.
                let Outcome::Value(future) = heap.native_process(native, &arguments).unwrap() else {
                    panic!("{native:?} refused without a Future")
                };
                let cell = heap.future(future).unwrap();
                assert!(cell.io.is_none(), "{native:?} left a request");
                assert!(matches!(cell.state, Settled::Ready(Err(_))), "{native:?}: {:?}", cell.state);
            }
            let refused = heap.native_process(Native::ProcessProcessStateId, &[state]).unwrap();
            assert!(matches!(refused, Outcome::Failure(_)), "a synchronous native: {refused:?}");
        });
    }

    /// #1010: a stream that comes back to a closed process is dropped, and
    /// `busy` still clears.
    #[test]
    fn a_closed_process_does_not_take_the_stream_back() {
        let owner = Rc::new(RefCell::new(State::default()));
        let guard = away(&owner, 0);
        owner.borrow_mut().closed = true;
        drop(guard);
        let state = owner.borrow();
        assert!(!state.busy[0] && !state.capturing);
    }
}
