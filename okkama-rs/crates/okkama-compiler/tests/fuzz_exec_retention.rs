//! #1214: the `exec` fuzz target keeps nothing per run. A libFuzzer process runs thousands of programs, so whatever a
//! run leaves behind — heap, JIT code, the VM thread's stack, mappings — adds up until the RSS limit stops the
//! campaign. Its own binary: the counted bytes are the whole process's, and other tests would move them.
#[path = "../../../fuzz/fuzz_targets/support/lowering.rs"]
#[allow(dead_code)]
mod lowering;
#[path = "../../../fuzz/fuzz_targets/support/linking.rs"]
#[allow(dead_code)]
mod linking;
use sparrow_core::budget::{Counted, counted_bytes, set_memory_probe};

// The exec target's memory budget reads this allocator, as in the target.
#[global_allocator]
static ALLOCATOR: Counted<std::alloc::System> = Counted(std::alloc::System);

/// Programs over the outcomes a run can end in: a result through std's async code, an uncaught error, an exhausted
/// memory budget, a loop stopped by the step budget and recursion stopped by the step budget.
const PROGRAMS: [(&str, bool); 5] = [
    (
        "module app;\nimport \"async/channel\" take Channel, ChannelClosed;\n\
         async main() is int { let channel is Channel<int> = Channel(capacity: 2); let sending = channel.sending();\n\
         await sending.send(20); await sending.send(22); sending.close(); let receiving = channel.receiving();\n\
         let sum = await receiving.item() + await receiving.item();\n\
         let after = try { await receiving.item(); } catch error is ChannelClosed { 0; }; sum + after; }",
        true,
    ),
    ("module app;\nmain() is int { let xs = [1, 2, 3]; xs[5]; }\n", false),
    (
        "module app;\nobject Grow {\n    Grow();\n    twice(s is string) is int { if s.length() < 0 { 0; } else { self.twice(s + s); } }\n}\n\
         main() is int { Grow().twice(\"0123456789abcdef\"); }\n",
        false,
    ),
    ("module app;\nmain() is int { let xs = [1]; loop { last if xs.size() == 0; } 0; }\n", false),
    (
        "module app;\nobject Down {\n    Down();\n    go(n is int) is int { if n < 0 { 0; } else { 1 + self.go(n + 1); } }\n}\n\
         main() is int { Down().go(0); }\n",
        false,
    ),
];

/// The process's mappings, where the system lists them.
fn mappings() -> Option<usize> {
    std::fs::read_to_string("/proc/self/maps").ok().map(|maps| maps.lines().count())
}

fn round() {
    for (text, succeeds) in PROGRAMS {
        let outcome = linking::run(text.as_bytes()).unwrap_or_else(|| panic!("not a program: {text}"));
        assert_eq!(outcome.is_ok(), succeeds, "{text}: {outcome:?}");
    }
}

#[test]
fn runs_of_the_exec_target_leave_nothing_behind() {
    set_memory_probe(counted_bytes);
    // Warm-up: the std modules parsed once per process (#1091) and the runtime's one-time state.
    for _ in 0..3 {
        round();
    }
    let (bytes, maps) = (counted_bytes(), mappings());
    for _ in 0..30 {
        round();
    }
    let grown = counted_bytes() as i64 - bytes as i64;
    // 150 runs: a leak of one small allocation per run stays under this, one of a frame, a heap or a code page not.
    assert!(grown < 64 << 10, "150 exec runs kept {grown} bytes");
    if let (Some(before), Some(after)) = (maps, mappings()) {
        assert!(after <= before + 8, "150 exec runs left mappings behind: {before} → {after}");
    }
}
