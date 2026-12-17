//! `...` stubs at launch (#1402): every launch warns of each stub site of the program on stderr before user code,
//! from source and from a built `.spb`, on the JIT and on the interpreter; a stub that runs panics with the same
//! text at its site.
mod tree;

use std::path::{Path, PathBuf};
use std::process::Output;

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stubs")
}

/// `okkama ARGS` in the fixtures' directory, so that files are named relative to it; `interpret` runs Sparrow's
/// interpreter instead of the JIT.
fn okkama(args: &[&str], interpret: bool) -> Output {
    let mut command = tree::okkama();
    command.current_dir(dir()).args(args).env("OKKAMA_TRACE", "1");
    if interpret {
        command.env("SPARROW_CORE_INTERPRET", "1");
    } else {
        command.env_remove("SPARROW_CORE_INTERPRET");
    }
    command.output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A built `.spb` of `source`, in a directory of its own.
fn built(source: &str, name: &str) -> PathBuf {
    let out = std::env::temp_dir().join(format!("okkama-stubs-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let spb = out.join("app.spb");
    let build = okkama(&["build", source, "-o", spb.to_str().unwrap()], false);
    assert!(build.status.success(), "{}", text(&build.stderr));
    spb
}

const SHOP_SITES: &str = "unimplemented at \"lib/shop.ok\" line 7\n\
                          unimplemented at \"lib/shop.ok\" line 11\n\
                          unimplemented at \"lib/shop.ok\" line 18\n";

#[test]
fn every_launch_warns_of_every_site_before_user_code() {
    // The imported module's unused `book` and `available` (no code of them is left), its `price` entered on the
    // branch without the stub, and the root's unused `Later.plan`: one line each, before the program's own
    // stderr; nothing on stdout, exit 0.
    // Modules in load order (`lib/shop` is imported before `lib/plan`, the root last), lines ascending in each.
    let expected = format!(
        "{SHOP_SITES}unimplemented at \"lib/plan.ok\" line 8\nunimplemented at \"lib/plan.ok\" line 10\n\
         unimplemented at \"main.ok\" line 11\nuser code\n"
    );
    let spb = built("main.ok", "warn");
    for interpret in [false, true] {
        for output in [okkama(&["run", "main.ok"], interpret), okkama(&["exec", spb.to_str().unwrap()], interpret)] {
            assert_eq!((text(&output.stdout), text(&output.stderr)), ("10\n".to_string(), expected.clone()));
            assert_eq!(output.status.code(), Some(0));
        }
    }
    std::fs::remove_dir_all(spb.parent().unwrap()).unwrap();
}

#[test]
fn a_stub_that_runs_panics_with_its_warning() {
    // The warning and the panic name the same site; the defer runs, the run exits 1.
    let spb = built("reached.ok", "panic");
    for interpret in [false, true] {
        let run = okkama(&["run", "reached.ok"], interpret);
        let exec = okkama(&["exec", spb.to_str().unwrap()], interpret);
        for output in [&run, &exec] {
            assert_eq!(text(&output.stdout), "before\ndeferred\n");
            assert_eq!(output.status.code(), Some(1));
            let stderr = text(&output.stderr);
            let report = stderr.strip_prefix(SHOP_SITES).unwrap_or_else(|| panic!("warnings first:\n{stderr}"));
            assert!(report.starts_with("Panic: unimplemented at \"lib/shop.ok\" line 18\n"), "{stderr}");
            assert!(report.contains("  at lib.shop::Shop.price (lib/shop.ok:18:9)\n"), "{stderr}");
        }
        // From source the report points at the call in the root file.
        assert!(text(&run.stderr).contains("  --> reached.ok:10:5\n"), "{}", text(&run.stderr));
    }
    std::fs::remove_dir_all(spb.parent().unwrap()).unwrap();
}

/// The sites of `placement.ok`: a stub is legal wherever a statement is (owner, 2026-12-12).
const PRODUCTION: [u32; 7] = [9, 19, 25, 29, 33, 48, 51];

fn warnings(lines: &[u32]) -> String {
    lines.iter().map(|line| format!("unimplemented at \"placement.ok\" line {line}\n")).collect()
}

#[test]
fn a_stub_stands_wherever_a_statement_does() {
    // A fake's body (9, code of every build since #1494), a constructor's branch (19) and body (25), destroy (29),
    // a successor action (33), an anonymous action (48) and main (51): a plain run, and an artifact, warn of the
    // production code only, lines ascending.
    let spb = built("placement.ok", "placement");
    for interpret in [false, true] {
        for output in [okkama(&["run", "placement.ok"], interpret), okkama(&["exec", spb.to_str().unwrap()], interpret)] {
            assert_eq!((text(&output.stdout), text(&output.stderr)), ("main\n".to_string(), warnings(&PRODUCTION)));
            assert_eq!(output.status.code(), Some(0));
        }
    }
    std::fs::remove_dir_all(spb.parent().unwrap()).unwrap();
}

#[test]
fn a_test_run_also_warns_of_test_bodies() {
    // `run -t` adds the object's test (37), in line order; both tests reach a stub (the fake's at 9).
    let mut all = PRODUCTION.to_vec();
    all.push(37);
    all.sort();
    for interpret in [false, true] {
        let output = okkama(&["run", "-t", "placement.ok"], interpret);
        let stderr = text(&output.stderr);
        assert!(stderr.starts_with(&warnings(&all)), "{stderr}");
        assert_eq!(stderr.matches("unimplemented at").count(), all.len(), "{stderr}");
        let report = text(&output.stdout);
        assert!(report.contains("Panic: unimplemented at \"placement.ok\" line 37"), "{report}");
        assert!(report.contains("Panic: unimplemented at \"placement.ok\" line 9"), "{report}");
        assert_eq!(output.status.code(), Some(1));
    }
}
