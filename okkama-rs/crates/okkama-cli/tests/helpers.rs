//! Every runtime helper of the Sparrow core runs in a test (H-06, #23): five
//! programs, some in several modes, reach all of them, and `--stats` counts each helper call.
mod tree;

use std::collections::BTreeSet;

/// Helper names counted while running `name`, with its stdout and status.
fn helpers_of(name: &str, budget: &[&str]) -> (BTreeSet<String>, String, Option<i32>) {
    helpers_with(name, budget, &[])
}

/// `helpers_of` with extra environment variables.
fn helpers_with(name: &str, budget: &[&str], env: &[(&str, &str)]) -> (BTreeSet<String>, String, Option<i32>) {
    // A step budget makes machine code poll, which reaches the poll helper.
    counted(name, &[&["--max-steps", "1000000000000"], budget].concat(), env)
}

/// The helpers of `okkama run ARGS name.ok`.
fn counted(name: &str, args: &[&str], env: &[(&str, &str)]) -> (BTreeSet<String>, String, Option<i32>) {
    let program = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/helpers/{name}.ok"));
    let output = tree::okkama()
        .arg("run")
        .args(args)
        .arg(&program)
        .env("SPARROW_CORE_STATS", "1")
        .envs(env.iter().copied())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    let seen = stderr
        .lines()
        .filter_map(|line| line.trim().split_once(" helper "))
        .map(|(_, helper)| helper.to_string())
        .collect();
    (seen, String::from_utf8_lossy(&output.stdout).into_owned(), output.status.code())
}

#[test]
fn every_runtime_helper_runs() {
    let (mut seen, stdout, status) = helpers_of("main", &[]);
    // Both programs end with a runtime error on purpose (trap, float).
    assert_eq!(status, Some(1));
    assert!(stdout.ends_with("20000\n99999\n113\n"), "{stdout}");
    let (float, _, status) = helpers_of("float", &[]);
    assert_eq!(status, Some(1));
    seen.extend(float);
    // #1470: a failed `confirm` reaches `trap`, now that an index out of bounds takes `index_trap`.
    let (trapped, _, status) = helpers_of("trap", &[]);
    assert_eq!(status, Some(1));
    seen.extend(trapped);
    // The memory budget caps the machine stack, so this one overflows fast.
    let (overflow, _, status) = helpers_of("overflow", &["--max-memory", "64M"]);
    assert_eq!(status, Some(1));
    seen.extend(overflow);
    // The development counters of #912 are emitted only when OKKAMA_DEV asks for them.
    let out = std::env::temp_dir().join(format!("okkama-helpers-dev-{}", std::process::id()));
    let (dev, _, _) = helpers_with("main", &[], &[("OKKAMA_DEV", "runtime"), ("OKKAMA_DEV_OUT", out.to_str().unwrap())]);
    let _ = std::fs::remove_dir_all(&out);
    seen.extend(dev);
    // #1186: builders take their site's learned room by default (`builder_learned`); `builder_new` is the path
    // with the hints off.
    let (plain_builders, _, _) = helpers_with("main", &[], &[("SPARROW_CORE_BUILDER_HINTS", "0")]);
    seen.extend(plain_builders);
    // #1404: the per-call entry counter is emitted only for its own diagnostic run, OKKAMA_DEV=jit-calls.
    let calls_out = std::env::temp_dir().join(format!("okkama-helpers-calls-{}", std::process::id()));
    let (calls, _, _) = helpers_with("main", &[], &[("OKKAMA_DEV", "jit-calls"), ("OKKAMA_DEV_OUT", calls_out.to_str().unwrap())]);
    let _ = std::fs::remove_dir_all(&calls_out);
    seen.extend(calls);
    // #1515: only a tiered run has functions without code for compiled code to call (`call_cold`); it behaves the same.
    let (tiered, tiered_stdout, status) = helpers_with("main", &[], &[("SPARROW_CORE_TIER", "2,2")]);
    assert_eq!((tiered_stdout, status), (stdout, Some(1)));
    seen.extend(tiered);
    // #1519: a loop entered from the interpreter with a builder at hand works on a copy of it, in a small-int version,
    // which a step budget rules out.
    let (entered, entered_stdout, status) = counted(
        "entered",
        &[],
        &[("SPARROW_CORE_TIER", "50,5000"), ("SPARROW_CORE_PROMOTE_BEHIND", "0")],
    );
    assert_eq!((entered_stdout.as_str(), status), ("39998 20000\n", Some(0)));
    seen.extend(entered);
    let missing: Vec<&str> = sparrow_core::jit::HELPERS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !seen.contains(*name))
        .collect();
    assert!(missing.is_empty(), "helpers no test runs: {missing:?}");
}
