//! The SDK's conformance extension (#1238), built from the packaged crates against a released host: the CLI's
//! Rust sample (okkama-cli/tests/extensions/rust) plus a blocking function that sees cancellation (#1257), the
//! watcher's callback and future (#1289), values given back when the host discards them (#1290) and a state that
//! declares its native memory (#1301).
use okkama_ext::{native, state, extension, Cancel, Failure, Shared, Taken, BigInt};
use std::{collections::BTreeMap, sync::atomic::{AtomicI64, Ordering}};

#[native] fn add(a: i64, b: i64) -> i64 { a + b }
#[native] fn negate(value: bool) -> bool { !value }
#[native] fn floating(value: f64) -> f64 { value * 2.0 }
#[native] fn byte_copy(value: u8) -> u8 { value }
#[native] fn character(value: char) -> char { value }
#[native] fn text_copy(value: &str) -> &str { value }
#[native] fn bytes_copy(value: &[u8]) -> Vec<u8> { value.to_vec() }
#[native] fn integers(value: Vec<i64>) -> Vec<i64> { value }
#[native] fn bytes_owned(value: Vec<u8>) -> Vec<u8> { value }
#[native] fn dictionary(value: BTreeMap<String, i64>) -> BTreeMap<String, i64> { value }
#[native] fn nested(value: Vec<BTreeMap<String, Option<i64>>>) -> Vec<BTreeMap<String, Option<i64>>> { value }
#[native] fn maybe(value: Option<String>) -> Option<String> { value }
#[native] fn big(value: BigInt) -> BigInt { value + 1 }
#[native] fn failure() -> Result<i64, Failure> { Err(Failure::new("sample_failure", "Rust failure")) }
#[native] fn panic_sync() -> i64 { panic!("Rust panic") }
#[native] fn not_finite() -> f64 { f64::INFINITY }

static DROPPED: AtomicI64 = AtomicI64::new(0);
#[state] struct Counter(i64);
impl Drop for Counter { fn drop(&mut self) { DROPPED.fetch_add(1, Ordering::SeqCst); } }
#[native] fn create(value: i64) -> Counter { Counter(value) }
#[native] fn read(counter: &Counter) -> i64 { counter.0 }
#[native] fn increment(counter: &mut Counter) -> i64 { counter.0 += 1; counter.0 }
#[native] fn release(counter: Counter) { drop(counter); }
#[native] fn drops() -> i64 { DROPPED.load(Ordering::SeqCst) }
#[native] fn alias(a: &mut Counter, b: &Counter) -> i64 { a.0 += b.0; a.0 }

static IMAGE_DROPPED: AtomicI64 = AtomicI64::new(0);
static JOB_GATE: (std::sync::Mutex<bool>, std::sync::Condvar) = (std::sync::Mutex::new(false), std::sync::Condvar::new());
#[state(shared)] struct Image(String);
impl Drop for Image { fn drop(&mut self) { IMAGE_DROPPED.fetch_add(1, Ordering::SeqCst); } }
#[native(release)] fn close(image: Shared<Image>) { drop(image); }
#[native] fn image_drops() -> i64 { IMAGE_DROPPED.load(Ordering::SeqCst) }
#[native] fn finish_job() {
    *JOB_GATE.0.lock().unwrap() = true;
    JOB_GATE.1.notify_all();
}
#[native(blocking)] fn held_image(image: Shared<Image>) -> String {
    let (ready, _) = JOB_GATE.1.wait_timeout_while(JOB_GATE.0.lock().unwrap(),
        std::time::Duration::from_secs(5), |ready| !*ready).unwrap();
    assert!(*ready, "host must release the state before finishing the job");
    image.0.clone()
}
#[native] fn image(value: &str) -> Image { Image(value.into()) }
#[native(blocking)] fn borrowed(value: &str) -> &str { value }
#[native(blocking)] fn uppercase(value: &str) -> String { value.to_uppercase() }
#[native(blocking)] fn shared(image: Shared<Image>, suffix: &[u8]) -> Result<String, Failure> {
    let copy = image.clone();
    Ok(format!("{}:{}", copy.0.to_uppercase(), suffix.len()))
}
#[native(blocking)] fn panic_async() -> i64 { panic!("blocking panic") }
#[native(blocking)] fn fail_async() -> Result<String, Failure> { Err(Failure::new("async_failure", "blocking failure")) }

static CANCEL_SEEN: AtomicI64 = AtomicI64::new(0);
/// Polls until the host asks it to stop (counted) or `limit_ms` pass.
#[native(blocking)] fn wait_for_cancel(limit_ms: i64, cancel: &Cancel) -> i64 {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(limit_ms as u64);
    while std::time::Instant::now() < end {
        if cancel.requested() { CANCEL_SEEN.fetch_add(1, Ordering::SeqCst); return 1; }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    0
}
#[native] fn cancel_seen() -> i64 { CANCEL_SEEN.load(Ordering::SeqCst) }

static WATCH_FIRED: AtomicI64 = AtomicI64::new(0);
/// Sleeps on a condition that only the watcher's callback wakes (#1289): no polling here.
#[native(blocking)] fn wait_watched(limit_ms: i64, cancel: &Cancel) -> i64 {
    let woken = std::sync::Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
    let wake = woken.clone();
    let _guard = cancel.on_cancel(move || { *wake.0.lock().unwrap() = true; wake.1.notify_all(); });
    let (fired, _) = woken.1.wait_timeout_while(woken.0.lock().unwrap(),
        std::time::Duration::from_millis(limit_ms as u64), |fired| !*fired).unwrap();
    if *fired { WATCH_FIRED.fetch_add(1, Ordering::SeqCst); 1 } else { 0 }
}
struct Unpark(std::thread::Thread);
impl std::task::Wake for Unpark { fn wake(self: std::sync::Arc<Self>) { self.0.unpark(); } }
/// Blocks on `cancel.wait()` with a minimal executor (#1289): the watcher wakes the parked thread.
#[native(blocking)] fn wait_future(limit_ms: i64, cancel: &Cancel) -> i64 {
    use std::future::Future;
    let waker = std::task::Waker::from(std::sync::Arc::new(Unpark(std::thread::current())));
    let mut context = std::task::Context::from_waker(&waker);
    let mut future = std::pin::pin!(cancel.wait());
    let end = std::time::Instant::now() + std::time::Duration::from_millis(limit_ms as u64);
    loop {
        if future.as_mut().poll(&mut context).is_ready() { WATCH_FIRED.fetch_add(1, Ordering::SeqCst); return 1; }
        let now = std::time::Instant::now();
        if now >= end { return 0; }
        std::thread::park_timeout(end - now);
    }
}
#[native] fn watch_fired() -> i64 { WATCH_FIRED.load(Ordering::SeqCst) }

static QUEUE: std::sync::Mutex<std::collections::VecDeque<i64>> = std::sync::Mutex::new(std::collections::VecDeque::new());
static GIVEN_BACK: AtomicI64 = AtomicI64::new(0);
fn taken(value: Option<i64>) -> Taken<Option<i64>> {
    Taken::new(value, |value| if let Some(value) = value {
        QUEUE.lock().unwrap().push_front(value);
        GIVEN_BACK.fetch_add(1, Ordering::SeqCst);
    })
}
#[native] fn queue_fill(count: i64) { QUEUE.lock().unwrap().extend(0..count); }
#[native] fn queue_size() -> i64 { QUEUE.lock().unwrap().len() as i64 }
#[native] fn given_back() -> i64 { GIVEN_BACK.load(Ordering::SeqCst) }
/// Takes the front value at once (#1290).
#[native] fn take_now() -> Taken<Option<i64>> { taken(QUEUE.lock().unwrap().pop_front()) }
/// Takes the front value, then works `delay_ms` without looking at cancellation (#1290).
#[native(blocking)] fn take_later(delay_ms: i64) -> Taken<Option<i64>> {
    let value = QUEUE.lock().unwrap().pop_front();
    std::thread::sleep(std::time::Duration::from_millis(delay_ms as u64));
    taken(value)
}

/// Native memory reserved, not written: the host counts its capacity (#1301).
#[state(shared, bytes = held)] struct Buffer(Vec<u8>);
impl Buffer { fn held(&self) -> usize { self.0.capacity() } }
#[native] fn buffer(size: i64) -> Buffer { Buffer(Vec::with_capacity(size as usize)) }
#[native] fn buffer_size(buffer: &Buffer) -> i64 { buffer.0.capacity() as i64 }
#[native(release)] fn free_buffer(buffer: Shared<Buffer>) { drop(buffer); }

extension!("rust_sample", [add, negate, floating, byte_copy, character, text_copy, bytes_copy, integers, bytes_owned,
    dictionary, nested, maybe, big, failure, panic_sync, not_finite, create, read, increment, release, drops, alias,
    image, close, image_drops, finish_job, held_image, borrowed, uppercase, shared, panic_async, fail_async,
    wait_for_cancel, cancel_seen, wait_watched, wait_future, watch_fired, queue_fill, queue_size, given_back, take_now,
    take_later, buffer, buffer_size, free_buffer], states: [Counter, Image, Buffer]);
