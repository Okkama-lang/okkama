// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1256: an extension may name its functions and types as it likes. The names below are the ones the generated
//! code uses itself (the SDK's hidden helpers, the shim's own items, std prelude names), plus `std::io::{Read,
//! Write}` and a one-argument `Result` alias, which a driver crate typically has in scope. This file is an ordinary
//! extension crate: that it compiles is the main check; the calls below run the sync and blocking shims of the
//! colliding names through the descriptor (integer arguments need no host table).
#![allow(dead_code, non_upper_case_globals)]

use okkama_ext::{extension, native, state, Failure, Shared};
use std::{ffi::CStr, io::{Read, Write}, ptr};

type Result<T> = std::result::Result<T, Failure>;
// Constants named like the shim's locals: a `let` of the same name would read as a pattern.
const c: i64 = 0;
const a: i64 = 0;
const out: i64 = 0;
const result: i64 = 0;
// Named like the generated `okkama_extension_attach`'s parameter would be without its prefix (#1321).
const extras: i64 = 0;
// A blanket trait whose method has a std trait method's name (`ToOwned::to_owned`).
trait Clash { fn to_owned(&self) -> u8 { 0 } }
impl<T: ?Sized> Clash for T {}

// The SDK's hidden helpers (okkama_ext::__private).
#[native] fn execute(value: i64) -> i64 { value + 1 }
#[native] fn guard(value: i64) -> i64 { value + 2 }
#[native] fn job(value: i64) -> i64 { value + 3 }
#[native] fn status(value: i64) -> i64 { value + 4 }
#[native] fn view(value: i64) -> i64 { value + 5 }
#[native] fn drop_state(value: i64) -> i64 { value + 6 }
// The shim's own items and std prelude names.
#[native] fn sync(value: i64) -> i64 { value + 7 }
#[native] fn prepare(value: i64) -> i64 { value + 8 }
#[native] fn run(value: i64) -> i64 { value + 9 }
#[native] fn complete(value: i64) -> i64 { value + 10 }
#[native] fn cleanup(value: i64) -> i64 { value + 11 }
#[native] fn drop(value: i64) -> i64 { value + 12 }
// Call's methods.
#[native] fn read(value: i64) -> i64 { value + 13 }
#[native] fn write(value: i64) -> i64 { value + 14 }
#[native] fn take(value: i64) -> std::result::Result<i64, Failure> { Ok(value + 15) }
// The same names as blocking natives (prepare/execute/complete/drop of the job).
#[native(blocking)] fn blocking_execute(value: i64) -> i64 { execute(value) * 10 }
#[native(blocking)] fn r#box(value: String) -> String { value }
// A copied text argument and a stored borrowed result: both go through `to_owned`.
#[native(blocking)] fn text_copy(value: &str) -> &str { value }
#[native(blocking)] fn bytes_copy(value: &[u8]) -> &[u8] { value }

// State types named like the SDK's types and the shim's job type.
#[state] struct Job(i64);
#[state] struct Call(i64);
#[state(shared)] struct Work(i64);
#[native] fn new_job(value: i64) -> Job { Job(value) }
#[native] fn job_value(job: &Job) -> i64 { job.0 }
#[native] fn call_value(call: &mut Call) -> i64 { call.0 }
#[native(blocking)] fn work_value(work: Shared<Work>) -> i64 { work.0 }
#[native(release)] fn close_work(work: Shared<Work>) { std::mem::drop(work); }
#[native(release)] fn close_job(job: &Job) { let _ = job; }

extension!("names/native", [execute, guard, job, status, view, drop_state, sync, prepare, run, complete, cleanup, drop,
    read, write, take, blocking_execute, r#box, text_copy, bytes_copy, new_job, job_value, call_value, work_value, close_work, close_job],
    states: [Job, Call, Work]);

fn export(name: &str) -> &'static okkama_ext_abi::okk_export {
    __OKK_EXPORTS.iter()
        .find(|e| unsafe { CStr::from_ptr(e.symbol) }.to_str().unwrap() == format!("names/native@0::{name}/1"))
        .unwrap_or_else(|| panic!("no export {name}"))
}
/// Integer reads and writes never touch the host table, so a call without one is enough here.
fn call_sync(name: &str, value: i64) -> i64 {
    let mut call = okkama_ext_abi::okk_call { host: ptr::null() };
    let mut slot = okkama_ext_abi::okk_slot::default();
    let argument = okkama_ext_abi::okk_slot { bits: value as u64, kind: okkama_ext_abi::OKK_INT };
    let status = unsafe { export(name).sync.unwrap()(&mut call, &argument, &mut slot) };
    assert_eq!(status, okkama_ext_abi::OKK_OK, "{name}");
    assert_eq!(slot.kind, okkama_ext_abi::OKK_INT, "{name}");
    slot.bits as i64
}

#[test]
fn sync_natives_named_like_sdk_helpers_run() {
    for (index, name) in ["execute", "guard", "job", "status", "view", "drop_state", "sync", "prepare", "run",
        "complete", "cleanup", "drop", "read", "write", "take"].into_iter().enumerate() {
        assert_eq!(call_sync(name, 100), 101 + index as i64, "{name}");
    }
}

#[test]
fn a_blocking_native_runs_its_job() {
    let shims = unsafe { &*export("blocking_execute").r#async };
    let mut call = okkama_ext_abi::okk_call { host: ptr::null() };
    let argument = okkama_ext_abi::okk_slot { bits: 4, kind: okkama_ext_abi::OKK_INT };
    let mut job = ptr::null_mut();
    assert_eq!(unsafe { (shims.prepare)(&mut call, &argument, &mut job) }, okkama_ext_abi::OKK_OK);
    unsafe { (shims.execute)(job, ptr::null()) };
    let mut slot = okkama_ext_abi::okk_slot::default();
    assert_eq!(unsafe { (shims.complete)(&mut call, job, &mut slot) }, okkama_ext_abi::OKK_OK);
    unsafe { (shims.drop)(job) };
    assert_eq!(slot.bits as i64, 50);
    // The user's `Read`, `Write` and `Result` stay usable beside the generated code.
    let mut text = String::new();
    "x".as_bytes().read_to_string(&mut text).unwrap();
    let mut sink = Vec::new();
    sink.write_all(text.as_bytes()).unwrap();
    let _: Result<()> = Ok(());
}
