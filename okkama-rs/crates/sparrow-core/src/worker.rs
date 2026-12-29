//! Process workers (`worker.spawn`, `worker.bind`): a synchronous action runs
//! in a child `sparrow --worker FILE.spb`; arguments and the result cross as
//! OKW3 transfer values (`worker_wire`; OKW2 carried a failure as text, #1507).
//!
//! Core words carry no tags, so values are encoded and decoded by the static
//! types of the entry function's parameters and result. Only primitives and
//! arrays and maps of them cross; traversal uses work buffers, never Rust
//! recursion. The Future of a spawn is a driver frame of a synthetic async
//! intrinsic (`program::WORKER`) whose driver polls the child process.

use crate::drivers::Step;
use crate::heap::{Integer, Payload};
use crate::primitives::State;
use crate::runtime::{Ctx, FailureKind, Runtime};
use crate::word::{Repr, Word};
use crate::worker_process::{Failure, Output, Request};
use crate::worker_wire::{Reader, count, encode, failed, refusal, reply, settled, text};
use okkama_sparrow::TypeRef;
use std::io::Write;
use std::rc::Rc;

const FRAME: &[u8; 4] = b"OKW3";
const TRAILER: &[u8; 4] = b"OKL1";
/// The receiver fields a bound action (`worker.bind`) passes to its worker
/// entry ahead of the call's arguments.
pub fn bind(runtime: &mut Runtime, action: Word, entry: Word, fields: Vec<(Word, Repr)>) -> Word {
    let bound = runtime.closure_copy(action);
    runtime.state_new(bound, State::WorkerBinding { entry, fields, pool: None });
    bound
}

/// Attach reuse to a copy: the caller's bound action and ordinary spawn stay unchanged.
pub(crate) fn pool_bind(runtime: &mut Runtime, receiver: Word) -> Result<Word, String> {
    let action = runtime.heap.field(receiver, 0);
    if runtime.worker_command.is_empty() || !runtime.loaded.worker_reuse_safe {
        return Ok(action);
    }
    let bound = (match runtime.heap.integer(runtime.heap.field(receiver, 1)) {
        Integer::Small(n) => Some(n),
        Integer::Big(n) if n.sign() == num_bigint::Sign::Plus => Some(i64::MAX),
        Integer::Big(_) => None,
    })
    .and_then(|n| usize::try_from(n).ok())
    .filter(|&n| n > 0)
    .ok_or_else(|| "invalid worker pool bound".to_owned())?;
    // Leave unsupported bindings to spawn, including the empty-input case.
    let Some(State::WorkerBinding { entry, fields, .. }) = runtime.states.get(&action) else {
        return Ok(action);
    };
    let (entry, fields) = (*entry, fields.clone());
    let pool = match runtime.states.get(&receiver) {
        Some(State::WorkerPool(pool)) => pool.clone(),
        _ => {
            let pool = crate::worker_process::Pool::new(bound);
            runtime.state_new(receiver, State::WorkerPool(pool.clone()));
            pool
        }
    };
    let bound = bind(runtime, action, entry, fields.clone());
    runtime.state_new(
        bound,
        State::WorkerBinding {
            entry,
            fields,
            pool: Some(pool),
        },
    );
    Ok(bound)
}

pub(crate) fn pool_close(runtime: &mut Runtime, frame: Word, receiver: Word) -> Step {
    let slot = runtime.driver_slot(frame);
    let object = crate::tasks::get(frame, slot);
    let request = if object == crate::word::UNBOUND {
        let Some(State::WorkerPool(pool)) = runtime.states.get(&receiver) else {
            return Step::Done(crate::word::UNBOUND);
        };
        let request = Request::closing(pool.clone());
        let object = runtime.heap.allocate_payload(Box::new(Call {
            request: request.clone(),
            result: None,
        }));
        crate::tasks::set(frame, slot, object);
        request
    } else {
        runtime
            .heap
            .payload::<Call>(object)
            .expect("pool close")
            .request
            .clone()
    };
    let waker = runtime.io.waker(frame);
    let polled = {
        let _tokio = runtime.io.tokio().enter();
        request.poll(&mut std::task::Context::from_waker(&waker))
    };
    match polled {
        std::task::Poll::Pending => {
            runtime.io.requests.insert(frame, u64::MAX);
            Step::Pending
        }
        std::task::Poll::Ready(result) => {
            runtime.io.requests.remove(&frame);
            match result {
                Ok(_) => Step::Done(crate::word::UNBOUND),
                Err(failure) => Step::Failed(
                    runtime.failure_new(FailureKind::Program(format!("cannot close spawn workers: {failure:?}"))),
                ),
            }
        }
    }
}
#[derive(Debug)]
struct Call {
    request: Rc<Request>,
    result: Option<TypeRef>,
}

impl Payload for Call {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// `worker.spawn`: encode the call, start the child and return its Future.
/// `direct` calls `entry` itself; otherwise `entry` is a bound action whose
/// receiver fields precede `arguments`.
// Out of line (0.7.3 micro regression): an emulated worker builds its `Runtime` by value (`worker_emulated::work`);
// inlined into `ops::rt_exec`, that put a whole `Runtime` on the frame of every generic instruction (13 KB of stack,
// probed page by page on each call), so the runtime's size decided the cost of `rt_exec`.
#[inline(never)]
#[cold]
pub fn spawn(runtime: &mut Runtime, ctx: *mut Ctx, entry: Word, arguments: &[Word], direct: bool) -> Result<Word, String> {
    if runtime.emulated_workers {
        return crate::worker_emulated::spawn(runtime, ctx, entry, arguments, direct);
    }
    if runtime.worker_command.is_empty() {
        return Err(crate::texts::NO_WORKER_COMMAND.into());
    }
    let (entry, arguments, pool) = if direct {
        (entry, arguments.to_vec(), None)
    } else {
        let Some(State::WorkerBinding { entry, fields, pool }) = runtime.states.get(&entry) else {
            return Err("spawn requires a synchronous bound object action whose receiver fields reconstruct it".into());
        };
        let mut values: Vec<Word> = fields.iter().map(|&(w, _)| w).collect();
        values.extend_from_slice(arguments);
        (*entry, values, pool.clone())
    };
    let function = crate::heap::payload(runtime.heap.header_of(entry)) as usize;
    let source = &runtime.loaded.program.functions[function];
    if source.params.len() != arguments.len() {
        return Err("worker entry cannot capture VM values".into());
    }
    let types: Vec<TypeRef> = source.params.iter().map(|r| source.registers[r.0 as usize]).collect();
    let (symbol, result) = (source.symbol.clone(), source.result);
    let directory = okkama_runtime_core::host::cwd();
    let mut request = Vec::new();
    text(&mut request, &directory.to_string_lossy())?;
    text(&mut request, &symbol)?;
    count(&mut request, arguments.len())?;
    for (&value, &ty) in arguments.iter().zip(&types) {
        encode(runtime, &mut request, value, ty)?;
    }
    let driver = runtime
        .loaded
        .worker(result)
        .ok_or_else(|| "worker.spawn without a worker Future type".to_owned())?;
    let future = runtime.future_new(driver, &[]);
    let request = match pool {
        Some(pool) => Request::pooled(pool, runtime.worker_command.clone(), request),
        None => Request::new(runtime.worker_command.clone(), request),
    };
    let object = runtime.heap.allocate_payload(Box::new(Call { request, result }));
    let slot = runtime.driver_slot(future);
    crate::tasks::set(future, slot, object);
    // A spawn starts its worker now.
    runtime.spawn(ctx, future);
    Ok(future)
}

/// The driver of a worker Future: poll the child; `deliver` cancels it (the
/// child is killed and reaped before the Future settles).
pub fn drive(runtime: &mut Runtime, frame: Word, deliver: bool) -> Step {
    let object = crate::tasks::get(frame, runtime.driver_slot(frame));
    let Some(call) = runtime.heap.payload::<Call>(object) else {
        // An emulated worker's report (#1127).
        return crate::worker_emulated::drive(runtime, frame, deliver);
    };
    let (request, result) = (call.request.clone(), call.result);
    if deliver {
        request.cancel();
    }
    let waker = runtime.io.waker(frame);
    let polled = {
        let _tokio = runtime.io.tokio().enter();
        let _local = runtime.io.local().enter();
        request.poll(&mut std::task::Context::from_waker(&waker))
    };
    let outcome = match polled {
        std::task::Poll::Pending => {
            // Keeps the scheduler waiting on external progress.
            runtime.io.requests.insert(frame, u64::MAX);
            return Step::Pending;
        }
        std::task::Poll::Ready(outcome) => outcome,
    };
    runtime.io.requests.remove(&frame);
    let failure = match outcome {
        Err(failure) => match &*failure {
            Failure::Cancelled => runtime.cancelled_failure(),
            Failure::Process(message) => failed(runtime, "transport", &format!("cannot execute spawn worker: {message}")),
        },
        Ok(output) => match settle(runtime, &output, result) {
            Ok(value) => return Step::Done(value),
            Err(failure) => failure,
        },
    };
    Step::Failed(failure)
}

/// The child's output: its own stdout before the response frame and its
/// stderr go to ours; the frame holds the reply.
fn settle(runtime: &mut Runtime, output: &Output, result: Option<TypeRef>) -> Result<Word, Word> {
    if !output.success {
        let message = if output.stderr.is_empty() {
            // No exit code: a signal ended the child (SIGKILL, SIGSEGV, the OOM
            // killer), which status 1 would hide (#1009).
            match output.code {
                Some(code) => format!("spawn worker exited with status {code}"),
                None => "spawn worker was killed by a signal".into(),
            }
        } else {
            String::from_utf8_lossy(&output.stderr).trim().to_owned()
        };
        return Err(failed(runtime, "exit", &message));
    }
    match framed(output) {
        Ok(reply) => settled(runtime, reply, result),
        Err(message) => Err(failed(runtime, "transport", &message)),
    }
}

/// The reply in the child's output, whose own writes are passed on.
fn framed(output: &Output) -> Result<&[u8], String> {
    let raw = &output.stdout;
    if raw.len() < 17 || !raw.ends_with(TRAILER) {
        return Err("invalid worker response trailer".into());
    }
    let end = raw.len() - 12;
    let length = u64::from_be_bytes(raw[end..end + 8].try_into().expect("eight bytes"));
    let start = usize::try_from(length)
        .ok()
        .and_then(|length| end.checked_sub(length))
        .ok_or_else(|| "invalid worker response length".to_owned())?;
    if !raw[start..end].starts_with(FRAME) {
        let found = raw.get(start..start + 4).unwrap_or(&raw[start..end]);
        return Err(format!("unsupported worker response frame version {} (this runtime reads OKW3)",
            String::from_utf8_lossy(found)));
    }
    // The action's output, into the process buffer (#132).
    okkama_runtime_core::stdout::write(&raw[..start]).map_err(|e| e.to_string())?;
    std::io::stderr().write_all(&output.stderr).map_err(|e| e.to_string())?;
    Ok(&raw[start + 4..end])
}

/// The child side: run the requested entry over the decoded arguments and
/// frame its reply for the parent.
pub fn respond(runtime: &mut Box<Runtime>, request: &[u8], stack: u64) -> Vec<u8> {
    let outcome = (|| -> Result<Vec<u8>, String> {
        let mut reader = Reader::new(request);
        let directory = reader.text()?;
        let target = reader.text()?;
        let program = &runtime.loaded.program;
        let entry = program
            .functions
            .iter()
            .position(|f| f.symbol == target)
            .ok_or_else(|| "unknown worker entry".to_owned())?;
        let source = &program.functions[entry];
        let types: Vec<TypeRef> = source.params.iter().map(|r| source.registers[r.0 as usize]).collect();
        let result = source.result;
        if reader.count()? != types.len() {
            return Err("worker argument count mismatch".into());
        }
        let mut arguments = Vec::with_capacity(types.len());
        for ty in types {
            arguments.push(reader.value(runtime, ty)?);
        }
        reader.finish()?;
        let path = std::fs::canonicalize(directory).map_err(|e| e.to_string())?;
        if !path.is_dir() {
            return Err("worker working directory is not a directory".into());
        }
        okkama_runtime_core::host::set_cwd(path);
        let value = runtime.run_to_stop(entry, &arguments, stack);
        Ok(reply(runtime, value, result))
    })();
    let mut response = FRAME.to_vec();
    response.extend(outcome.unwrap_or_else(|message| refusal("transport", &message)));
    let length = response.len() as u64;
    response.extend_from_slice(&length.to_be_bytes());
    response.extend_from_slice(TRAILER);
    response
}

#[cfg(test)]
mod wire_tests {
    use super::*;

    fn runtime() -> Runtime {
        let program = okkama_sparrow::assemble(
            "sparrow 22\nmodule \"wire\" \"1.0.0\"\n\
             type t0 int\ntype t1 str\ntype t2 map t1 t0\ntype t3 array t2\ntype t4 array t3\ntype t5 bool\n\
             function f0 \"main\" {\nregisters [t5]\nparams [r0]\nresult t5\n0: ret r0\n}\n",
        )
        .unwrap();
        Runtime::new(crate::program::Loaded::new(program)).unwrap()
    }
    fn str_(out: &mut Vec<u8>, s: &str) {
        out.push(3);
        text(out, s).unwrap();
    }
    fn int(out: &mut Vec<u8>, n: &str) {
        out.push(1);
        text(out, n).unwrap();
    }
    /// A map of `entries` (keys already in key order) on the wire.
    fn map(out: &mut Vec<u8>, entries: &[(&str, &str)]) {
        out.push(8);
        count(out, entries.len()).unwrap();
        for (k, v) in entries {
            str_(out, k);
            int(out, v);
        }
    }

    /// #452: nested arrays of maps round-trip byte for byte -- depth-first,
    /// arrays in order, maps in key order, empty containers included -- and
    /// the frames walk a wide map without copying its entries.
    #[test]
    fn nested_arrays_and_maps_round_trip_byte_for_byte() {
        let mut wire = Vec::new();
        wire.push(7);
        count(&mut wire, 3).unwrap();
        wire.push(7);
        count(&mut wire, 2).unwrap();
        map(&mut wire, &[("a", "1"), ("b", "-2"), ("c", "123456789012345678901234567890")]);
        map(&mut wire, &[]);
        wire.push(7);
        count(&mut wire, 0).unwrap();
        wire.push(7);
        count(&mut wire, 1).unwrap();
        let wide: Vec<(String, String)> = (0..500).map(|i| (format!("k{i:04}"), i.to_string())).collect();
        let wide: Vec<(&str, &str)> = wide.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        map(&mut wire, &wide);

        let mut runtime = runtime();
        let mut reader = Reader::new(&wire);
        let value = reader.value(&mut runtime, TypeRef(4)).unwrap();
        reader.finish().unwrap();
        let mut again = Vec::new();
        encode(&runtime, &mut again, value, TypeRef(4)).unwrap();
        assert_eq!(again, wire);
    }

    /// #1507: what is not the program's own error is a `NativeFailure` of `core.worker`; one a worker's native raised
    /// keeps its four fields; a reply that says what this program does not know is a transport failure.
    #[test]
    fn a_dead_worker_and_a_broken_reply_are_failures_of_core_worker() {
        let program = okkama_sparrow::assemble(
            "sparrow 22\nmodule \"dead\" \"1.0.0\"\ntype t0 int\ntype t1 str\n\
             object obj0 \"NativeFailure\" builtin {\nfield \"domain\" t1\nfield \"code\" t1\nfield \"operation\" t1\nfield \"message\" t1\n}\n\
             function f0 \"main\" {\nregisters [t0]\nparams []\nresult t0\n0: const r0, int 0\n1: ret r0\n}\nentry f0\n",
        )
        .unwrap();
        let mut runtime = Runtime::new(crate::program::Loaded::new(program)).unwrap();
        fn fields(runtime: &Runtime, failure: Word) -> [String; 4] {
            let FailureKind::Native(object) = runtime.failure(failure).unwrap().kind else { panic!("not native") };
            [0, 1, 2, 3].map(|index| runtime.heap.text(runtime.heap.field(object, index)).to_owned())
        }
        let output = |stdout: &[u8], code| Output { stdout: stdout.to_vec(), stderr: Vec::new(), success: code == Some(0), code };
        for (output, code, message) in [
            (output(b"", Some(3)), "exit", "spawn worker exited with status 3"),
            (output(b"", None), "exit", "spawn worker was killed by a signal"),
            (output(b"no frame at all here", Some(0)), "transport", "invalid worker response trailer"),
        ] {
            let failure = settle(&mut runtime, &output, None).unwrap_err();
            assert_eq!(fields(&runtime, failure), ["core.worker", code, "spawn", message]);
        }
        for (reply, message) in [
            (&b"\x07"[..], "invalid worker response status"),
            (b"\x00\x00\x00\x00\x00", "invalid worker response failure"),
            (b"\x00\x00\x00\x00\x01\x09", "invalid worker response failure"),
            (b"\x00\x00\x00\x00\x01\x01\x00\x00\x00\x01X\x00\x00\x00\x09", "the worker threw X, which this program does not declare"),
            (b"\x01\x00\x00", "trailing spawn data"),
            (b"\x00\x00\x00", "truncated spawn value"),
        ] {
            let failure = settled(&mut runtime, reply, None).unwrap_err();
            assert_eq!(fields(&runtime, failure), ["core.worker", "transport", "spawn", message]);
        }
        let own = runtime.native_failure("core.fs", "not_found", "stat", "no such file");
        let (own, cause) = (runtime.failure_new(own), runtime.failure_new(FailureKind::Panic("first".into())));
        runtime.heap.payload_mut::<crate::runtime::Failure>(own).unwrap().cause = Some(cause);
        let sent = reply(&runtime, Err(crate::runtime::Stop::Failure(own, crate::Error(String::new()))), None);
        let failure = settled(&mut runtime, &sent, None).unwrap_err();
        assert_eq!(fields(&runtime, failure), ["core.fs", "not_found", "stat", "no such file"]);
        let cause = runtime.failure(failure).unwrap().cause.unwrap();
        assert_eq!(fields(&runtime, cause), ["core.worker", "panic", "spawn", "first"]);
    }

    /// #1141, #1507: a runtime failure of the child reaches the parent as its message, without the child's prefix;
    /// this program has no `NativeFailure`, so it is a runtime failure there too.
    #[test]
    fn a_worker_failure_reaches_the_parent_as_its_message() {
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(|| {
                let program = okkama_sparrow::assemble(
                    "sparrow 22\nmodule \"failing\" \"1.0.0\"\ntype t0 int\n\
                     function f0 \"confirms\" {\nregisters [t0]\nparams []\nresult t0\n0: trap confirm, \"confirm failed\"\n}\n",
                )
                .unwrap();
                let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap());
                let mut request = Vec::new();
                text(&mut request, &std::env::current_dir().unwrap().to_string_lossy()).unwrap();
                text(&mut request, "confirms").unwrap();
                count(&mut request, 0).unwrap();
                let response = respond(&mut runtime, &request, 32 << 20);
                let output = Output { stdout: response, stderr: Vec::new(), success: true, code: Some(0) };
                let failure = settle(&mut runtime, &output, None).unwrap_err();
                let kind = &runtime.failure(failure).unwrap().kind;
                assert!(matches!(kind, FailureKind::Program(message) if message == "confirm failed"), "{kind:?}");
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[test]
    fn pool_binding_is_run_local_and_preserves_the_original_executor_and_action() {
        let program = okkama_sparrow::assemble(r#"sparrow 22
module "pool-binding" "1.0.0"
type t0 int
type t1 fn [t0] -> t0
type t2 object obj0
object obj0 "PrivatePool" {
 field "action" t1
 field "workers" t0
}
function f0 "entry" {
 registers [t0]
 params [r0]
 result t0
 0: ret r0
}
"#).unwrap();
        let mut runtime = Runtime::new(crate::program::Loaded::new(program)).unwrap();
        let action = runtime.heap.closure_new(0, &[]);
        let entry = runtime.heap.closure_new(0, &[]);
        let field = runtime.heap.int(7);
        let action = bind(&mut runtime, action, entry, vec![(field, Repr::Int)]);
        let bound = runtime.heap.int(2);
        let receiver = runtime.heap.object_new(0, &[action, bound]);
        assert_eq!(pool_bind(&mut runtime, receiver).unwrap(), action);
        assert!(runtime.worker_command.is_empty(), "embedded execution never gains processes");
        assert!(!runtime.states.contains_key(&receiver));
        runtime.worker_command = vec!["unused-worker".into()];
        runtime.loaded.worker_reuse_safe = false;
        assert_eq!(pool_bind(&mut runtime, receiver).unwrap(), action,
            "process-launching programs retain per-item process-group teardown");
        runtime.loaded.worker_reuse_safe = true;
        let pooled = pool_bind(&mut runtime, receiver).unwrap();
        assert_ne!(pooled, action);
        assert!(matches!(runtime.states.get(&action), Some(State::WorkerBinding { pool: None, .. })));
        let Some(State::WorkerBinding { pool: Some(first), fields, .. }) = runtime.states.get(&pooled) else { panic!("pooled binding"); };
        assert_eq!(fields, &[(field, Repr::Int)]);
        let first = first.clone();
        let other_receiver = runtime.heap.object_new(0, &[action, bound]);
        let other = pool_bind(&mut runtime, other_receiver).unwrap();
        let Some(State::WorkerBinding { pool: Some(second), .. }) = runtime.states.get(&other) else { panic!("second pool"); };
        assert!(!Rc::ptr_eq(&first, second), "results calls must never share pools");
    }

    #[test]
    fn private_pool_intrinsics_validate_the_fields_and_action_type() {
        for (action, bound, result, valid) in [
            ("t1", "t0", "t1", true),
            ("t3", "t0", "t1", false),
            ("t1", "t3", "t1", false),
            ("t1", "t0", "t3", false),
        ] {
            let source = format!(r#"sparrow 22
module "pool-contract" "1.0.0"
type t0 int
type t1 fn [t0] -> t0
type t2 object obj0
type t3 str
object obj0 "PrivatePool" {{
 field "action" {action}
 field "workers" {bound}
}}
function f0 "bind" intrinsic "okkama.map.ParallelMapWorkers.bound" [] [] {{
 registers [t2]
 params [r0]
 result {result}
}}
"#);
            let program = okkama_sparrow::assemble(&source).unwrap();
            let loaded = crate::program::Loaded::new(program);
            assert_eq!(crate::contracts::check(&loaded).is_ok(), valid, "{source}");
        }
    }

}
