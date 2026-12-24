//! #1665: a pool owns its connections, so a lease leaves nothing with the root. #1666: a thread that waits for a
//! SQLite worker spins only where the worker can run meanwhile. #1669: and offers its CPU while it does.
mod tree;

use std::process::{Command, Output};

const LEASES: &str = r#"module leases;
import "db/sqlite" take SqliteMemory;
import "db/connection" take DbConnecting, DbConnection;
import "db/pool" take DbPool, PoolOptions;
import "time/clock" take SystemClock;
import "time/duration" take Duration;

object Memory does DbConnecting {
    Memory();
    async connection() is DbConnection { await SqliteMemory().connection(); }
}

async main() is int {
    let pool = DbPool(
        origin: Memory(),
        options: PoolOptions(minimum: 2, maximum: 4, idle_timeout: Duration(seconds: 0.rat()),
            lifetime: Duration(seconds: 0.rat()), acquisition_timeout: Duration(seconds: 30.rat())),
        clock: SystemClock()
    );
    defer await pool.settled();
    defer pool.close();
    for 0..50 -> _i {
        let db = await pool.connection();
        defer db.close();
        confirm (await db.query("SELECT 7 AS n").one()).int("n") == 7;
    }
    0;
}
"#;

fn program(name: &str) -> String {
    let path = std::env::temp_dir().join(format!("okkama-1665-{}-{name}.ok", std::process::id()));
    std::fs::write(&path, LEASES).unwrap();
    path.to_str().unwrap().to_owned()
}

/// The count of `event` in a `SPARROW_CORE_STATS` report; an event that never happened has no line.
fn count(output: &Output, event: &str) -> u64 {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let report = String::from_utf8_lossy(&output.stderr);
    assert!(report.contains("collections"), "no statistics: {report}");
    report.lines()
        .filter_map(|line| line.trim_start().split_once(' '))
        .find(|(_, name)| *name == event)
        .map_or(0, |(count, _)| count.parse().unwrap())
}

#[test]
fn a_pools_lease_leaves_nothing_with_the_root() {
    let out = std::env::temp_dir().join(format!("okkama-1665-{}-dev", std::process::id()));
    let output = tree::okkama().args(["run", &program("root")])
        .env("OKKAMA_DEV", "runtime").env("OKKAMA_DEV_OUT", &out).output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let summary = std::fs::read_to_string(out.join("summary.txt")).unwrap();
    assert!(summary.contains("sqlite jobs performed"), "no runtime counters: {summary}");
    let detached: Vec<_> = summary.lines().filter(|line| line.contains("detached to the root")).collect();
    assert!(detached.is_empty(), "{detached:?}");
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn a_scheduler_waiting_for_sqlite_spins_as_told() {
    let program = program("told");
    let run = |spin: &str| {
        tree::okkama().args(["run", &program]).env("SPARROW_CORE_STATS", "1").env("SPARROW_CORE_SPIN", spin)
            .output().unwrap()
    };
    assert!(count(&run("1"), "scheduler spin") > 0);
    let sleeping = run("0");
    assert_eq!(count(&sleeping, "scheduler spin"), 0);
    assert!(count(&sleeping, "scheduler idle wait") > 0);
}

/// A run that `taskset` leaves one CPU, as a small server does.
#[cfg(target_os = "linux")]
fn on_one_cpu(name: &str) -> Command {
    let cpu = std::fs::read_to_string("/proc/self/status").unwrap().lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:"))
        .map(|list| list.trim().split([',', '-']).next().unwrap().to_owned()).unwrap();
    let mut command = Command::new("taskset");
    command.args(["-c", &cpu, tree::OKKAMA, "run", &program(name)])
        .env("OKKAMA_STDLIB_DIR", tree::std_dir()).env("SPARROW_CORE_STATS", "1").env_remove("SPARROW_CORE_SPIN");
    command
}

#[cfg(target_os = "linux")]
#[test]
fn with_one_cpu_nothing_spins() {
    assert_eq!(count(&on_one_cpu("one").output().unwrap(), "scheduler spin"), 0);
}

/// Told to spin where the worker shares its CPU, the scheduler gets most answers during a spin: it lets the worker
/// run. A spin that kept the CPU would last to its end and sleep, every time.
#[cfg(target_os = "linux")]
#[test]
fn a_spin_gives_way_to_the_thread_that_has_work() {
    let output = on_one_cpu("way").env("SPARROW_CORE_SPIN", "1").output().unwrap();
    let (spins, sleeps) = (count(&output, "scheduler spin"), count(&output, "scheduler idle wait"));
    assert!(spins >= 50 && sleeps * 2 < spins, "{sleeps} sleeps in {spins} spins");
}

#[cfg(not(target_os = "linux"))]
#[test]
fn a_machine_with_several_cpus_spins() {
    let output = Command::new(tree::OKKAMA).args(["run", &program("several")])
        .env("OKKAMA_STDLIB_DIR", tree::std_dir()).env("SPARROW_CORE_STATS", "1").env_remove("SPARROW_CORE_SPIN")
        .output().unwrap();
    let several = std::thread::available_parallelism().is_ok_and(|cores| cores.get() > 1);
    assert_eq!(count(&output, "scheduler spin") > 0, several);
}
