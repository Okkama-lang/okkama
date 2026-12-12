//! #7 diagnostic only: identical native kernels on caller vs connection-owned worker.
//! This is not an inline SQLite runtime, and does not model VM cancellation/row publication.
#![allow(unsafe_code)]
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::io::Write;
use std::sync::{atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}, mpsc};
use std::time::{Duration, Instant};

struct Counting;
static COUNT: AtomicBool = AtomicBool::new(false);
static ALLOCS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static BYTES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
thread_local! { static SIDE: Cell<usize> = const { Cell::new(0) }; }
fn record(bytes: usize) {
    if COUNT.load(Relaxed) {
        let side = SIDE.try_with(Cell::get).unwrap_or(0);
        ALLOCS[side].fetch_add(1, Relaxed);
        BYTES[side].fetch_add(bytes as u64, Relaxed);
    }
}
// SAFETY: forwards the same pointers and layouts unchanged to System.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size()); unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size()); unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size); unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) { unsafe { System.dealloc(ptr, layout) } }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

struct Engine {
    db: rusqlite::Connection,
    data: Vec<u8>,
    path: std::path::PathBuf,
}
impl Engine {
    fn new(size: usize) -> Self {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x INTEGER); WITH RECURSIVE c(k) AS (SELECT 1 UNION ALL SELECT k+1 FROM c WHERE k<1000) INSERT INTO t SELECT k,k FROM c;").unwrap();
        Self { db, data: (0..size).map(|i| (i%251) as u8).collect(),
               path: std::env::temp_dir().join(format!("okkama-7-probe-{}", std::process::id())) }
    }
    fn run(&mut self, op: &str, i: usize) -> u64 {
        match op {
            "noop" => black_box(i as u64),
            "prepared" => self.db.prepare_cached("SELECT x FROM t WHERE id=?").unwrap()
                .query_row([(i%1000+1) as i64], |row| row.get::<_,i64>(0)).unwrap() as u64,
            "unprepared" => self.db.query_row("SELECT x FROM t WHERE id=?", [(i%1000+1) as i64], |row| row.get::<_,i64>(0)).unwrap() as u64,
            "insert" => self.db.execute("INSERT INTO t(x) VALUES (?)", [i as i64]).unwrap() as u64,
            "batch100" => {
                let tx = self.db.transaction().unwrap();
                for k in 0..100 { tx.execute("INSERT INTO t(x) VALUES (?)", [(i+k) as i64]).unwrap(); }
                tx.commit().unwrap(); 100
            }
            "scan1000" => {
                let mut stmt = self.db.prepare_cached("SELECT x FROM t").unwrap();
                stmt.query_map([], |r| r.get::<_,i64>(0)).unwrap().map(Result::unwrap).sum::<i64>() as u64
            }
            "sha256" => {
                let mut h = okkama_native::Hasher::new("sha256", &[], 0).unwrap();
                h.update(black_box(&self.data)); h.finish(0).unwrap()[0] as u64
            }
            "zlib" => miniz_oxide::deflate::compress_to_vec_zlib(black_box(&self.data), 6).len() as u64,
            "fs-write" | "fs-sync" => {
                let mut file = std::fs::File::create(&self.path).unwrap();
                file.write_all(&self.data).unwrap();
                if op == "fs-sync" { file.sync_all().unwrap(); }
                self.data.len() as u64
            }
            _ => panic!("unknown operation {op}"),
        }
    }
}
impl Drop for Engine {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.path); }
}

type Job = (usize, tokio::sync::oneshot::Sender<u64>);
fn serve(queue: mpsc::Receiver<Job>, op: String, size: usize, spin: bool) -> (u64,u64,u64) {
    SIDE.with(|s| s.set(1));
    let mut engine = Engine::new(size);
    let (mut hits, mut waits, mut returns) = (0,0,0);
    loop {
        let start = Instant::now();
        let mut turns = 0u32;
        let job = loop {
            match queue.try_recv() {
                Ok(job) => { hits+=1; break Some(job); }
                Err(mpsc::TryRecvError::Disconnected) => break None,
                Err(mpsc::TryRecvError::Empty) => {
                    std::hint::spin_loop(); turns+=1;
                    if !spin || (turns.is_multiple_of(64) && start.elapsed()>=Duration::from_micros(50)) {
                        waits+=1;
                        let job = queue.recv().ok();
                        if job.is_some() { returns+=1; }
                        break job;
                    }
                }
            }
        };
        let Some((i,reply)) = job else { break; };
        let _ = reply.send(engine.run(&op,i));
    }
    (hits,waits,returns)
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mode = &args[1]; let op = &args[2];
    let n: usize = args[3].parse().unwrap();
    let size: usize = args[4].parse().unwrap();
    let repeats: usize = args[5].parse().unwrap();
    COUNT.store(std::env::var_os("PROBE_ALLOCS").is_some(),Relaxed);
    let mut check = 0u64;
    let counts = if mode == "inline" {
        let mut engine = Engine::new(size);
        for i in 0..(n+2)*repeats { check=check.wrapping_add(black_box(engine.run(op,i))); }
        (0,0,0)
    } else {
        let (send,queue) = mpsc::channel();
        let spin = mode == "spin";
        let operation = op.clone();
        let thread = std::thread::spawn(move || serve(queue,operation,size,spin));
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            for i in 0..(n+2)*repeats {
                let (reply,received) = tokio::sync::oneshot::channel();
                send.send((i,reply)).unwrap();
                check=check.wrapping_add(black_box(received.await.unwrap()));
            }
        });
        drop(send);
        thread.join().unwrap()
    };
    println!("check {check}");
    eprintln!("PROBE {{\"hits\":{},\"waits\":{},\"recv_jobs\":{},\"allocs\":[{},{}],\"bytes\":[{},{}]}}", counts.0,counts.1,counts.2,
        ALLOCS[0].load(Relaxed),ALLOCS[1].load(Relaxed),BYTES[0].load(Relaxed),BYTES[1].load(Relaxed));
}
