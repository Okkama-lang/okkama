// SPDX-License-Identifier: MIT OR Apache-2.0
//! Callback tests use a call-local fake host, without linking Sparrow.
use super::*;
use std::{ffi::{c_void, CStr}, ptr, sync::atomic::{AtomicUsize, Ordering}};

#[repr(C)]
struct Fake {
    call: okk_call,
    failure: Option<(String, String)>,
    fail_status: u32,
    state_status: u32,
    text_status: u32,
    states: Vec<(*const okk_state_type, *mut c_void)>,
    /// `bytes` of each `state_new`, in order.
    declared: Vec<usize>,
    text: String,
}
impl Fake {
    fn new() -> Self { Self { call: okk_call { host: &HOST }, failure: None, fail_status: OKK_OK,
        state_status: OKK_OK, text_status: OKK_OK, states: Vec::new(), declared: Vec::new(), text: "owned input".into() } }
    fn raw(&mut self) -> *mut okk_call { (self as *mut Self).cast() }
    fn invoke(&mut self, index: usize, args: &[okk_slot]) -> (u32, okk_slot) {
        let mut out = okk_slot::default();
        let status = unsafe { __OKK_EXPORTS[index].sync.unwrap()(self.raw(), args.as_ptr(), &mut out) };
        (status, out)
    }
}
impl Drop for Fake {
    fn drop(&mut self) {
        for (ty, payload) in self.states.drain(..) {
            if !payload.is_null() { unsafe { ((*ty).drop)(payload); } }
        }
    }
}
unsafe fn fake<'a>(c: *mut okk_call) -> &'a mut Fake { unsafe { &mut *c.cast::<Fake>() } }
unsafe extern "C" fn fail(c: *mut okk_call, code: *const u8, cn: usize, msg: *const u8, mn: usize) -> u32 {
    let c = unsafe { fake(c) };
    c.failure = Some((unsafe { std::str::from_utf8(std::slice::from_raw_parts(code, cn)).unwrap().into() },
        unsafe { std::str::from_utf8(std::slice::from_raw_parts(msg, mn)).unwrap().into() }));
    c.fail_status
}
unsafe extern "C" fn state_new(c: *mut okk_call, ty: *const okk_state_type, payload: *mut c_void, bytes: usize, out: *mut okk_slot) -> u32 {
    let c = unsafe { fake(c) };
    c.declared.push(bytes);
    if c.state_status != OKK_OK { return c.state_status; }
    let slot = okk_slot { kind: OKK_STATE, bits: c.states.len() as u64 };
    c.states.push((ty, payload));
    unsafe { *out = slot; }
    OKK_OK
}
unsafe extern "C" fn state_get(c: *mut okk_call, s: okk_slot, ty: *const okk_state_type, out: *mut *mut c_void) -> u32 {
    let c = unsafe { fake(c) };
    let Some((actual, payload)) = c.states.get(s.bits as usize) else { return OKK_BAD_TOKEN; };
    if *actual != ty { return OKK_BAD_SHAPE; }
    if payload.is_null() { c.failure = Some(("already_closed".into(), "closed".into())); return OKK_FAILED; }
    unsafe { *out = *payload; }
    OKK_OK
}
unsafe extern "C" fn state_release(c: *mut okk_call, s: okk_slot, ty: *const okk_state_type) -> u32 {
    let mut payload = ptr::null_mut();
    let status = unsafe { state_get(c, s, ty, &mut payload) };
    if status != OKK_OK { return status; }
    unsafe { fake(c).states[s.bits as usize].1 = ptr::null_mut(); ((*ty).drop)(payload); }
    OKK_OK
}
unsafe extern "C" fn text(c: *mut okk_call, _: okk_slot, out: *mut *const u8, len: *mut usize) -> u32 {
    let c = unsafe { fake(c) };
    unsafe { *out = c.text.as_ptr(); *len = c.text.len(); }
    OKK_OK
}
unsafe extern "C" fn text_new(c: *mut okk_call, data: *const u8, len: usize, out: *mut okk_slot) -> u32 {
    if unsafe { fake(c) }.text_status != OKK_OK { return unsafe { fake(c) }.text_status; }
    let value = if len == 0 { String::new() } else { unsafe { std::str::from_utf8(std::slice::from_raw_parts(data, len)).unwrap().to_owned() } };
    unsafe { fake(c).text = value; *out = okk_slot { kind: OKK_STRING, bits: 0 }; }
    OKK_OK
}
unsafe extern "C" fn bytes(_: *mut okk_call, _: okk_slot, _: *mut *const u8, _: *mut usize) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn bytes_new(_: *mut okk_call, _: *const u8, _: usize, _: *mut okk_slot) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn bytes_reserve(_: *mut okk_call, _: usize, _: *mut *mut u8, _: *mut okk_slot) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn bigint_read(_: *mut okk_call, _: okk_slot, _: *mut i32, _: *mut *const u8, _: *mut usize) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn bigint_new(_: *mut okk_call, _: i32, _: *const u8, _: usize, _: *mut okk_slot) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn rat_parts(_: *mut okk_call, _: okk_slot, _: *mut okk_slot, _: *mut okk_slot) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn rat_new(_: *mut okk_call, _: okk_slot, _: okk_slot, _: *mut okk_slot) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn array_len(_: *mut okk_call, _: okk_slot, _: *mut usize) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn array_get(_: *mut okk_call, _: okk_slot, _: usize, _: *mut okk_slot) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn array_read(_: *mut okk_call, _: okk_slot, _: usize, _: *mut okk_slot, _: usize) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn array_new(_: *mut okk_call, _: *const okk_slot, _: usize, _: *mut okk_slot) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn map_len(_: *mut okk_call, _: okk_slot, _: *mut usize) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn map_entries(_: *mut okk_call, _: okk_slot, _: *mut okk_slot, _: *mut okk_slot, _: usize) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn map_new(_: *mut okk_call, _: *const okk_slot, _: *const okk_slot, _: usize, _: *mut okk_slot) -> u32 { OKK_UNSUPPORTED }
unsafe extern "C" fn interrupted(_: *mut okk_call, _: *mut u32) -> u32 { OKK_UNSUPPORTED }
static HOST: okk_host = okk_host { text, bytes, text_new, bytes_new, bytes_reserve, bigint_read, bigint_new, rat_parts, rat_new, array_len, array_get, array_read, array_new, map_len, map_entries, map_new, state_new, state_get, state_release, fail, interrupted };

static IMAGE_DROPS: AtomicUsize = AtomicUsize::new(0);
static DROPS: AtomicUsize = AtomicUsize::new(0);
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[state] struct Counter(i64);
impl Drop for Counter { fn drop(&mut self) { DROPS.fetch_add(1, Ordering::SeqCst); } }
#[state(shared)] struct Image(String);
impl Drop for Image { fn drop(&mut self) { IMAGE_DROPS.fetch_add(1, Ordering::SeqCst); } }
#[native] fn sum(a: i64, b: i64) -> i64 { a + b }
#[native] fn refusal() -> Result<i64, Failure> { Err(Failure::new("bad_input", "test refusal")) }
#[native] fn panicking() -> i64 { panic!("user panic"); }
#[native] fn create() -> Counter { Counter(42) }
#[native] fn release(value: Counter) { assert_eq!(value.0, 42); }
#[native] fn alias(a: &mut Counter, b: &Counter) -> i64 { a.0 += b.0; a.0 }
#[native] fn read(a: &Counter) -> i64 { a.0 }
#[native] fn image() -> Image { Image("shared".into()) }
#[native(blocking)] fn blocking(image: Shared<Image>, text: &str) -> String { format!("{} {text}", image.clone().0) }
#[native(blocking)] fn async_panic() -> i64 { panic!("pool panic"); }
#[native] #[allow(clippy::too_many_arguments)] fn types(a: Vec<Vec<i64>>, b: BTreeMap<String, Option<i64>>, c: Option<String>, d: BigInt, e: f64, f: bool, g: u8, h: char, i: &[u8]) -> Result<(), Failure> {
    let _ = (a, b, c, d, e, f, g, h, i); Ok(())
}
#[native(release)] fn close_image(value: Shared<Image>) { drop(value); }
#[native] fn mutate_image(value: &mut Image) { value.0.clear(); }
#[native(blocking)] fn make_counter() -> Counter { Counter(42) }
#[native] fn nonfinite() -> f64 { f64::NAN }
// #1290: a source the functions below take from; a give-back puts the value back at its head.
static SOURCE: std::sync::Mutex<std::collections::VecDeque<String>> = std::sync::Mutex::new(std::collections::VecDeque::new());
static GIVEN_BACK: AtomicUsize = AtomicUsize::new(0);
static COUNTERS_BACK: std::sync::Mutex<Vec<Counter>> = std::sync::Mutex::new(Vec::new());
fn pop() -> Option<String> { SOURCE.lock().unwrap().pop_front() }
fn put_back(value: String) { GIVEN_BACK.fetch_add(1, Ordering::SeqCst); SOURCE.lock().unwrap().push_front(value); }
#[native(blocking)] fn take_text() -> Taken<Option<String>> { Taken::new(pop(), |v| if let Some(v) = v { put_back(v) }) }
/// Takes, then holds the value until the host asks the call to stop.
#[native(blocking)] fn take_waiting(cancel: &Cancel) -> Taken<String> {
    let taken = Taken::new(pop().unwrap(), put_back);
    while !cancel.requested() { std::thread::sleep(std::time::Duration::from_millis(1)); }
    taken
}
#[native(blocking)] fn take_or_fail(fail: bool) -> Result<Taken<String>, Failure> {
    if fail { return Err(Failure::new("empty", "nothing to take")); }
    Ok(Taken::new(pop().unwrap(), put_back))
}
#[native] fn take_now() -> Taken<String> { Taken::new(pop().unwrap(), put_back) }
#[native(blocking)] fn take_counter() -> Taken<Counter> { Taken::new(Counter(7), |c| COUNTERS_BACK.lock().unwrap().push(c)) }
#[native(blocking)] fn take_then_panic() -> Taken<String> { let _taken = Taken::new(pop().unwrap(), put_back); panic!("after taking"); }
/// #1301: states that report the native memory they own.
#[state(bytes = held)] struct Picture(Vec<u8>);
impl Picture { fn held(&self) -> usize { self.0.capacity() } }
#[state(bytes = held, shared)] struct Frame(Vec<u8>);
impl Frame { fn held(&self) -> usize { if self.0.is_empty() { usize::MAX } else { self.0.capacity() } } }
#[native] fn picture(size: i64) -> Picture { Picture(Vec::with_capacity(size as usize)) }
#[native(blocking)] fn frame(size: i64) -> Frame { Frame(vec![1; size as usize]) }
/// #1301 × #1290: a `bytes` method that panics while a `Taken` delivers its state.
#[state(bytes = boom)] struct Bomb(i64);
impl Bomb { fn boom(&self) -> usize { panic!("bytes of {}", self.0) } }
static BOMBS_BACK: std::sync::Mutex<Vec<i64>> = std::sync::Mutex::new(Vec::new());
#[native(blocking)] fn take_bomb() -> Taken<Bomb> { Taken::new(Bomb(9), |b| BOMBS_BACK.lock().unwrap().push(b.0)) }
extension!("sdk/test", [sum, refusal, panicking, create, release, alias, read, image, blocking, async_panic, types, nonfinite, close_image, mutate_image, make_counter,
    take_text, take_waiting, take_or_fail, take_now, take_counter, take_then_panic, picture, frame, take_bomb], states: [Counter, Image, Picture, Frame, Bomb]);

#[test]
fn sdk_signatures_and_parameter_names_are_static() {
    let text = |p| unsafe { CStr::from_ptr(p) }.to_str().unwrap();
    assert_eq!(text(__OKK_EXPORTS[0].symbol), "sdk/test@0::sum/2");
    assert_eq!(text(__OKK_EXPORTS[0].params), "a, b");
    assert_eq!(text(__OKK_EXPORTS[8].signature), "async (Image, string) -> string");
    assert_eq!(text(__OKK_EXPORTS[10].signature), "(@@int, %string:?int, ?string, int, float, bool, byte, char, @byte) -> void");
    assert_eq!(text(__OKK_STATES[0].name), "Counter");
}

#[test]
fn sdk_sync_shims_contain_panics_errors_and_conversion_failures() {
    let mut c = Fake::new();
    let int = |bits| okk_slot { bits, kind: OKK_INT };
    assert_eq!(c.invoke(0, &[int(17), int(29)]), (OKK_OK, int(46)));
    assert_eq!(c.invoke(0, &[okk_slot { kind: OKK_BIGINT, bits: 0 }, int(0)]).0, OKK_FAILED);
    assert_eq!(c.failure.as_ref().unwrap().0, "out_of_range");
    assert_eq!(c.invoke(1, &[]).0, OKK_FAILED);
    assert_eq!(c.failure, Some(("bad_input".into(), "test refusal".into())));
    c.fail_status = OKK_STOPPED;
    assert_eq!(c.invoke(1, &[]).0, OKK_STOPPED);
    assert_eq!(c.invoke(2, &[]).0, OKK_PANIC);
    c.fail_status = OKK_OK;
    assert_eq!(c.invoke(11, &[]).0, OKK_FAILED);
    assert_eq!(c.failure.as_ref().unwrap().0, "not_finite");
    assert_eq!(c.invoke(0, &[okk_slot::default(), int(0)]).0, OKK_BAD_KIND);
}

#[test]
fn sdk_states_release_once_and_reject_aliasing_before_user_code() {
    let _lock = LOCK.lock().unwrap();
    DROPS.store(0, Ordering::SeqCst);
    let mut c = Fake::new();
    let (status, value) = c.invoke(3, &[]);
    assert_eq!(status, OKK_OK);
    assert_eq!(c.invoke(5, &[value, value]).0, OKK_FAILED);
    assert_eq!(c.failure.as_ref().unwrap().0, "state_borrowed");
    assert_eq!(c.invoke(6, &[value]).1.bits, 42);
    assert_eq!(c.invoke(4, &[value]).0, OKK_OK);
    assert_eq!(DROPS.load(Ordering::SeqCst), 1);
    assert_eq!(c.invoke(4, &[value]).0, OKK_FAILED);
    c.state_status = OKK_STOPPED;
    assert_eq!(c.invoke(3, &[]).0, OKK_STOPPED);
    assert_eq!(DROPS.load(Ordering::SeqCst), 2);
    drop(c);
    assert_eq!(DROPS.load(Ordering::SeqCst), 2);
    let mut c = Fake::new(); c.invoke(3, &[]); drop(c);
    assert_eq!(DROPS.load(Ordering::SeqCst), 3);
}

#[test]
fn sdk_blocking_jobs_copy_views_and_retain_released_shared_states() {
    let _lock = LOCK.lock().unwrap();
    IMAGE_DROPS.store(0, Ordering::SeqCst);
    let mut c = Fake::new();
    let (_, state) = c.invoke(7, &[]);
    let callbacks = unsafe { &*__OKK_EXPORTS[8].r#async };
    let mut job = ptr::null_mut();
    assert_eq!(unsafe { (callbacks.prepare)(c.raw(), [state, okk_slot::default()].as_ptr(), &mut job) }, OKK_OK);
    assert_eq!(c.invoke(13, &[state]).0, OKK_FAILED);
    c.text.clear();
    assert_eq!(c.invoke(12, &[state]).0, OKK_OK);
    assert_eq!(IMAGE_DROPS.load(Ordering::SeqCst), 0);
    let address = job as usize;
    std::thread::spawn(move || unsafe { (callbacks.execute)(address as *mut c_void, ptr::null()); }).join().unwrap();
    assert_eq!(IMAGE_DROPS.load(Ordering::SeqCst), 1);
    let mut out = okk_slot::default();
    assert_eq!(unsafe { (callbacks.complete)(c.raw(), job, &mut out) }, OKK_OK);
    assert_eq!(c.text, "shared owned input");
    unsafe { (callbacks.drop)(job); }
    let (_, state) = c.invoke(7, &[]);
    assert_eq!(unsafe { (callbacks.prepare)(c.raw(), [state, okk_slot::default()].as_ptr(), &mut job) }, OKK_OK);
    assert_eq!(c.invoke(12, &[state]).0, OKK_OK);
    unsafe { (callbacks.drop)(job); }
    assert_eq!(IMAGE_DROPS.load(Ordering::SeqCst), 2);
    job = ptr::dangling_mut();
    assert_eq!(unsafe { (callbacks.prepare)(c.raw(), [state, okk_slot::default()].as_ptr(), &mut job) }, OKK_FAILED);
    assert!(job.is_null());
    let callbacks = unsafe { &*__OKK_EXPORTS[9].r#async };
    assert_eq!(unsafe { (callbacks.prepare)(c.raw(), ptr::null(), &mut job) }, OKK_OK);
    unsafe { (callbacks.execute)(job, ptr::null()); }
    assert_eq!(unsafe { (callbacks.complete)(c.raw(), job, &mut out) }, OKK_PANIC);
    unsafe { (callbacks.drop)(job); }
    assert_eq!(unsafe { (callbacks.prepare)(c.raw(), ptr::null(), &mut job) }, OKK_OK);
    // Cancellation can drop a prepared job before execute or complete.
    unsafe { (callbacks.drop)(job); }
}

#[test]
fn sdk_cancelled_results_and_panicking_destructors_stay_inside_callbacks() {
    let _lock = LOCK.lock().unwrap();
    DROPS.store(0, Ordering::SeqCst);
    let callbacks = unsafe { &*__OKK_EXPORTS[14].r#async };
    let mut c = Fake::new();
    let mut job = ptr::null_mut();
    assert_eq!(unsafe { (callbacks.prepare)(c.raw(), ptr::null(), &mut job) }, OKK_OK);
    unsafe { (callbacks.execute)(job, ptr::null()); (callbacks.drop)(job); }
    assert_eq!(DROPS.load(Ordering::SeqCst), 1);
    struct Bomb;
    impl Drop for Bomb { fn drop(&mut self) { panic!("destructor panic"); } }
    let payload = Box::new(__private::Payload::Plain(std::cell::RefCell::new(Some(Bomb))));
    unsafe { __private::drop_state::<Bomb>(Box::into_raw(payload).cast()); }
}

#[native(release)] fn close_ref(value: &Counter, mode: i64) -> Result<(), Failure> {
    assert_eq!(value.0, 42);
    match mode { 1 => Err(Failure::new("close_failed", "close failure")), 2 => panic!("close panic"), _ => Ok(()) }
}
#[native(release)] fn close_mut(value: &mut Counter) { value.0 += 1; }
#[native(release)] fn close_shared(value: Shared<Image>, mode: i64) -> Result<(), Failure> {
    assert_eq!(value.0, "shared");
    match mode { 1 => Err(Failure::new("close_failed", "close failure")), 2 => panic!("close panic"), _ => Ok(()) }
}
#[test]
fn sdk_release_runs_after_success_failure_panic_and_invalid_arguments() {
    let _lock = LOCK.lock().unwrap();
    DROPS.store(0, Ordering::SeqCst);
    IMAGE_DROPS.store(0, Ordering::SeqCst);
    let mut c = Fake::new();
    type Close = unsafe extern "C" fn(*mut okk_call, *const okk_slot, *mut okk_slot) -> u32;
    for (mode, expected) in [(0, OKK_OK), (1, OKK_FAILED), (2, OKK_PANIC)] {
        for (create, close) in [(3, __okk_close_ref::sync as Close), (7, __okk_close_shared::sync as Close)] {
            let (_, state) = c.invoke(create, &[]);
            let retained: Option<Shared<Image>> = if create == 7 {
                Some(unsafe { __private::Call::new(c.raw()) }.read(state).unwrap())
            } else { None };
            let before = IMAGE_DROPS.load(Ordering::SeqCst);
            let mut out = okk_slot::default();
            assert_eq!(unsafe { close(c.raw(), [state, okk_slot { kind: OKK_INT, bits: mode }].as_ptr(), &mut out) }, expected);
            assert!(c.states[state.bits as usize].1.is_null());
            if mode == 1 { assert_eq!(c.failure.as_ref().unwrap().0, "close_failed"); }
            assert_eq!(IMAGE_DROPS.load(Ordering::SeqCst), before);
            drop(retained);
            assert_eq!(IMAGE_DROPS.load(Ordering::SeqCst), before + usize::from(create == 7));
        }
    }
    let (_, state) = c.invoke(3, &[]);
    let mut out = okk_slot::default();
    assert_eq!(unsafe { __okk_close_mut::sync(c.raw(), [state].as_ptr(), &mut out) }, OKK_OK);
    let (_, state) = c.invoke(3, &[]);
    assert_eq!(unsafe { __okk_close_ref::sync(c.raw(), [state, okk_slot::default()].as_ptr(), &mut out) }, OKK_BAD_KIND);
    assert!(c.states[state.bits as usize].1.is_null());
    drop(c);
    assert_eq!(DROPS.load(Ordering::SeqCst), 5);
    assert_eq!(IMAGE_DROPS.load(Ordering::SeqCst), 3);
}


/// #1290 at the shim: what a blocking `Taken` function took goes back exactly when `complete` did not publish it.
mod taken {
    use super::*;
    use std::{sync::{atomic::AtomicU32, MutexGuard}, thread, time::Duration};
    const TEXT: usize = 15; const WAITING: usize = 16; const OR_FAIL: usize = 17; const NOW: usize = 18; const COUNTER: usize = 19; const PANIC: usize = 20;
    fn setup(items: &[&str]) -> MutexGuard<'static, ()> {
        let lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        *SOURCE.lock().unwrap() = items.iter().map(|s| s.to_string()).collect();
        GIVEN_BACK.store(0, Ordering::SeqCst);
        lock
    }
    fn source() -> Vec<String> { SOURCE.lock().unwrap().iter().cloned().collect() }
    fn callbacks(index: usize) -> &'static okk_async { unsafe { &*__OKK_EXPORTS[index].r#async } }
    fn prepare(c: &mut Fake, index: usize, args: &[okk_slot]) -> *mut c_void {
        let mut job = ptr::null_mut();
        assert_eq!(unsafe { (callbacks(index).prepare)(c.raw(), args.as_ptr(), &mut job) }, OKK_OK);
        job
    }
    fn complete(c: &mut Fake, index: usize, job: *mut c_void) -> u32 {
        let mut out = okk_slot::default();
        unsafe { (callbacks(index).complete)(c.raw(), job, &mut out) }
    }
    fn strings(items: &[&str]) -> Vec<String> { items.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn taken_a_delivered_value_is_never_given_back() {
        let _lock = setup(&["a", "b"]);
        let mut c = Fake::new();
        let job = prepare(&mut c, TEXT, &[]);
        unsafe { (callbacks(TEXT).execute)(job, ptr::null()) };
        assert_eq!(complete(&mut c, TEXT, job), OKK_OK);
        assert_eq!(c.text, "a");
        // A cancellation after complete (a settled await, Bible 20.5) changes nothing: drop gives nothing back.
        unsafe { (callbacks(TEXT).drop)(job) };
        assert_eq!((GIVEN_BACK.load(Ordering::SeqCst), source()), (0, strings(&["b"])));
        // `None` is delivered as well, and an empty Option has nothing to give back.
        SOURCE.lock().unwrap().clear();
        let job = prepare(&mut c, TEXT, &[]);
        unsafe { (callbacks(TEXT).execute)(job, ptr::null()) };
        assert_eq!(complete(&mut c, TEXT, job), OKK_OK);
        unsafe { (callbacks(TEXT).drop)(job) };
        assert_eq!(GIVEN_BACK.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn taken_a_cancel_after_execute_returned_gives_the_value_back() {
        let _lock = setup(&["a", "b"]);
        let mut c = Fake::new();
        let job = prepare(&mut c, TEXT, &[]);
        unsafe { (callbacks(TEXT).execute)(job, ptr::null()) };
        assert_eq!(source(), ["b"]);
        // The host skips complete and drops the job.
        unsafe { (callbacks(TEXT).drop)(job) };
        assert_eq!((GIVEN_BACK.load(Ordering::SeqCst), source()), (1, strings(&["a", "b"])));
        // A job dropped before execute took nothing and gives nothing back.
        let job = prepare(&mut c, TEXT, &[]);
        unsafe { (callbacks(TEXT).drop)(job) };
        assert_eq!(GIVEN_BACK.load(Ordering::SeqCst), 1);
    }

    #[repr(C)]
    struct Flag { header: okk_cancel, set: AtomicU32 }
    unsafe extern "C" fn flag(raw: *const okk_cancel) -> u32 { unsafe { (*raw.cast::<Flag>()).set.load(Ordering::SeqCst) } }

    #[test]
    fn taken_a_cancel_before_execute_returns_gives_the_value_back() {
        let _lock = setup(&["a", "b"]);
        let mut c = Fake::new();
        let job = prepare(&mut c, WAITING, &[]);
        let cancel = Flag { header: okk_cancel { cancelled: flag }, set: AtomicU32::new(0) };
        thread::scope(|scope| {
            let (job, cancel_ptr) = (job as usize, &cancel.header as *const okk_cancel as usize);
            let worker = scope.spawn(move || unsafe { (callbacks(WAITING).execute)(job as *mut c_void, cancel_ptr as *const okk_cancel) });
            thread::sleep(Duration::from_millis(20));
            assert_eq!(source(), ["b"]);
            cancel.set.store(1, Ordering::SeqCst);
            worker.join().unwrap();
        });
        unsafe { (callbacks(WAITING).drop)(job) };
        assert_eq!((GIVEN_BACK.load(Ordering::SeqCst), source()), (1, strings(&["a", "b"])));
    }

    #[test]
    fn taken_a_refused_host_allocation_keeps_the_value_until_drop() {
        let _lock = setup(&["a", "b"]);
        let mut c = Fake::new();
        let job = prepare(&mut c, TEXT, &[]);
        unsafe { (callbacks(TEXT).execute)(job, ptr::null()) };
        c.text_status = OKK_STOPPED;
        assert_eq!(complete(&mut c, TEXT, job), OKK_STOPPED);
        // Still in the job: drop gives it back, once.
        assert_eq!(GIVEN_BACK.load(Ordering::SeqCst), 0);
        unsafe { (callbacks(TEXT).drop)(job) };
        assert_eq!((GIVEN_BACK.load(Ordering::SeqCst), source()), (1, strings(&["a", "b"])));
        // A refused state keeps its payload too.
        COUNTERS_BACK.lock().unwrap().clear();
        DROPS.store(0, Ordering::SeqCst);
        c.state_status = OKK_STOPPED;
        let job = prepare(&mut c, COUNTER, &[]);
        unsafe { (callbacks(COUNTER).execute)(job, ptr::null()) };
        assert_eq!(complete(&mut c, COUNTER, job), OKK_STOPPED);
        unsafe { (callbacks(COUNTER).drop)(job) };
        assert_eq!((COUNTERS_BACK.lock().unwrap().iter().map(|c| c.0).collect::<Vec<_>>(), DROPS.load(Ordering::SeqCst)), (vec![7], 0));
        COUNTERS_BACK.lock().unwrap().clear();
        assert_eq!(DROPS.load(Ordering::SeqCst), 1);
        // Accepted, the state belongs to the host and nothing comes back.
        c.state_status = OKK_OK;
        let job = prepare(&mut c, COUNTER, &[]);
        unsafe { (callbacks(COUNTER).execute)(job, ptr::null()) };
        assert_eq!(complete(&mut c, COUNTER, job), OKK_OK);
        unsafe { (callbacks(COUNTER).drop)(job) };
        assert!(COUNTERS_BACK.lock().unwrap().is_empty());
    }

    #[test]
    fn taken_failures_panics_and_sync_results() {
        let _lock = setup(&["a", "b", "c"]);
        let mut c = Fake::new();
        // A Failure took nothing: nothing to give back.
        let job = prepare(&mut c, OR_FAIL, &[okk_slot { kind: OKK_BOOL, bits: 1 }]);
        unsafe { (callbacks(OR_FAIL).execute)(job, ptr::null()) };
        assert_eq!(complete(&mut c, OR_FAIL, job), OKK_FAILED);
        assert_eq!(c.failure.as_ref().unwrap().0, "empty");
        unsafe { (callbacks(OR_FAIL).drop)(job) };
        assert_eq!(GIVEN_BACK.load(Ordering::SeqCst), 0);
        // Ok(Taken), refused by the host: given back.
        let job = prepare(&mut c, OR_FAIL, &[okk_slot { kind: OKK_BOOL, bits: 0 }]);
        unsafe { (callbacks(OR_FAIL).execute)(job, ptr::null()) };
        c.text_status = OKK_STOPPED;
        assert_eq!(complete(&mut c, OR_FAIL, job), OKK_STOPPED);
        unsafe { (callbacks(OR_FAIL).drop)(job) };
        assert_eq!((GIVEN_BACK.load(Ordering::SeqCst), source()), (1, strings(&["a", "b", "c"])));
        // A panic after taking unwinds through the Taken: given back.
        let job = prepare(&mut c, PANIC, &[]);
        unsafe { (callbacks(PANIC).execute)(job, ptr::null()) };
        assert_eq!(GIVEN_BACK.load(Ordering::SeqCst), 2);
        assert_eq!(complete(&mut c, PANIC, job), OKK_PANIC);
        unsafe { (callbacks(PANIC).drop)(job) };
        // A sync function: refused, back at once; accepted, delivered.
        assert_eq!(c.invoke(NOW, &[]).0, OKK_STOPPED);
        assert_eq!(GIVEN_BACK.load(Ordering::SeqCst), 3);
        c.text_status = OKK_OK;
        assert_eq!(c.invoke(NOW, &[]).0, OKK_OK);
        assert_eq!((c.text.as_str(), GIVEN_BACK.load(Ordering::SeqCst), source()), ("a", 3, strings(&["b", "c"])));
    }

    /// #1301: a state's `bytes` method that panics in `complete` leaves the value in the job, which gives it back.
    #[test]
    fn taken_a_panicking_bytes_method_gives_the_state_back() {
        const BOMB: usize = 23;
        let _lock = setup(&[]);
        BOMBS_BACK.lock().unwrap().clear();
        let mut c = Fake::new();
        let job = prepare(&mut c, BOMB, &[]);
        unsafe { (callbacks(BOMB).execute)(job, ptr::null()) };
        assert_eq!(complete(&mut c, BOMB, job), OKK_PANIC);
        assert!(c.declared.is_empty(), "nothing offered to the host");
        assert!(BOMBS_BACK.lock().unwrap().is_empty(), "kept in the job until it drops");
        unsafe { (callbacks(BOMB).drop)(job) };
        assert_eq!(*BOMBS_BACK.lock().unwrap(), [9]);
    }

    #[test]
    fn taken_keeps_the_okkama_signature_of_its_value() {
        let text = |p| unsafe { CStr::from_ptr(p) }.to_str().unwrap();
        assert_eq!(text(__OKK_EXPORTS[TEXT].signature), "async () -> ?string");
        assert_eq!(text(__OKK_EXPORTS[OR_FAIL].signature), "async (bool) -> string");
        assert_eq!(text(__OKK_EXPORTS[NOW].signature), "() -> string");
        assert_eq!(text(__OKK_EXPORTS[COUNTER].signature), "async () -> Counter");
    }
}

/// #1301: `state_new` gets the payload box plus what `#[state(bytes = method)]` reports, from sync and blocking
/// natives and for Box and Arc storage; a state without it, the box alone; past u32::MAX, the host's ABI 1 limit.
#[test]
fn sdk_states_declare_their_native_memory() {
    // A Counter drops here: keep the drop counts of the other tests exact.
    let _lock = LOCK.lock().unwrap();
    let mut c = Fake::new();
    let int = |bits| okk_slot { bits, kind: OKK_INT };
    assert_eq!(c.invoke(21, &[int(1 << 20)]).0, OKK_OK);
    assert_eq!(c.invoke(3, &[]).0, OKK_OK);
    let callbacks = unsafe { &*__OKK_EXPORTS[22].r#async };
    for size in [4096, 0] {
        let mut job = ptr::null_mut();
        assert_eq!(unsafe { (callbacks.prepare)(c.raw(), [int(size)].as_ptr(), &mut job) }, OKK_OK);
        let mut out = okk_slot::default();
        unsafe { (callbacks.execute)(job, ptr::null()); }
        assert_eq!(unsafe { (callbacks.complete)(c.raw(), job, &mut out) }, OKK_OK);
        unsafe { (callbacks.drop)(job); }
    }
    let boxed = |n: usize| size_of::<__private::Payload<Picture>>() + n;
    assert_eq!(c.declared, [boxed(1 << 20), size_of::<__private::Payload<Counter>>(),
        size_of::<__private::Payload<Frame>>() + 4096, u32::MAX as usize]);
}
