//! Call stacks of uncaught failures on Sparrow (#10): `okkama run` maps them
//! to source; `okkama exec` of a built `.spb` maps them to source through the
//! map `okkama build` writes beside it, names the functions only without one,
//! and prints them in Sparrow terms under `OKKAMA_TRACE=vm` (#1403);
//! `OKKAMA_TRACE=off` leaves them out.
mod tree;

use std::path::{Path, PathBuf};
use std::process::Output;

fn program(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/traces/{name}.ok"))
}

fn okkama(args: &[&str], path: &Path, trace: bool) -> Output {
    okkama_traced(args, path, if trace { "1" } else { "off" })
}

fn okkama_traced(args: &[&str], path: &Path, trace: &str) -> Output {
    let mut command = tree::okkama();
    command.args(args).arg(path);
    command.env("OKKAMA_TRACE", trace);
    command.output().unwrap()
}

/// The map `okkama build` writes beside `output` (#1403).
fn map_of(output: &Path) -> PathBuf {
    let mut name = output.as_os_str().to_owned();
    name.push(".map");
    PathBuf::from(name)
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The place and the stack: everything from the source snippet on.
fn place_and_stack(text: &str) -> &str {
    let start = text.find(" --> ").or_else(|| text.find("  --> ")).unwrap_or_else(|| panic!("no place in:\n{text}"));
    &text[text[..start].rfind('\n').map_or(0, |i| i + 1)..]
}

/// Programs whose uncaught failure is reported with its place and stack, causes
/// and cleanup failures included (#270).
const REPORTED: [&str; 9] = ["recursion", "closure", "rethrow", "task", "cause", "chain", "cleanup", "deep", "collect"];

#[test]
fn sparrow_reports_failures_causes_and_cleanup() {
    // Every root and cause has a place and stack; secondary cleanup
    // failures keep their text-only entries.
    for name in REPORTED {
        let path = program(name);
        let report = okkama(&["run"], &path, true);
        assert_eq!(report.status.code(), Some(1), "{name}: {}", stderr(&report));
        let report = stderr(&report);
        assert!(report.contains("Stack trace (most recent call first):\n"), "{name}:\n{report}");
        assert!(place_and_stack(&report).len() < report.len(), "{name}");
        if name == "cleanup" || name == "collect" {
            let stacks = if name == "cleanup" { 2 } else { 1 };
            assert_eq!(report.matches("Stack trace (most recent call first):").count(), stacks, "{report}");
            for secondary in report.split("Secondary cleanup failure:\n").skip(1) {
                assert!(secondary.starts_with("  CloseError:") || secondary.starts_with("  Broken:"), "{report}");
                let entry = secondary.split("Caused by:").next().unwrap();
                assert!(!entry.contains("  Stack trace (most recent call first):"), "{report}");
            }
        }
    }
    let cause = stderr(&okkama(&["run"], &program("cause"), false));
    assert!(cause.starts_with("OrderError: OrderError.failed(7)\nCaused by:\n  StoreError: StoreError.closed\n"), "{cause}");
    let cleanup = stderr(&okkama(&["run"], &program("cleanup"), false));
    assert!(
        cleanup.starts_with(
            "JobError: JobError.broken\nSecondary cleanup failure:\n  CloseError: CloseError.stuck(\"b\")\n\
             Secondary cleanup failure:\n  CloseError: CloseError.stuck(\"a\")\nCaused by:\n  StoreError: StoreError.closed\n"
        ),
        "{cleanup}"
    );
    // AllFutures: the first failure observed stays primary, the rest follow
    // in input order, a failure given twice once (#443, #445); siblings
    // woken before the cancellation fail on their own (#546).
    let collect = stderr(&okkama(&["run"], &program("collect"), true));
    assert!(
        collect.starts_with(
            "Broken: Broken.broken(\"f3\")\nSecondary cleanup failure:\n  Broken: Broken.broken(\"f1\")\n\
             Secondary cleanup failure:\n  Broken: Broken.broken(\"f0\")\n\
             Secondary cleanup failure:\n  Broken: Broken.broken(\"f2\")\n  --> "
        ),
        "{collect}"
    );
    let report = stderr(&okkama(&["run"], &program("recursion"), true));
    let stack = &report[report.find("Stack trace").unwrap()..];
    let frames: Vec<&str> = stack.lines().skip(1).map(|line| line.split(" (").next().unwrap()).collect();
    assert_eq!(frames, ["  at Worker.fail", "  at Worker.fail", "  at main"], "{report}");
    assert!(stack.contains("  (\u{00d7}2)\n"), "{report}");
}

/// #1403: `okkama exec` of a built program draws the stack `okkama run` draws, from the map `okkama build` wrote;
/// without the map it names the functions and nothing else; Sparrow terms (instruction numbers and texts) only
/// under `OKKAMA_TRACE=vm`; `OKKAMA_TRACE=off` leaves the stack out.
#[test]
fn bytecode_runs_draw_the_source_stack_from_the_map_and_sparrow_terms_only_when_asked() {
    let output = std::env::temp_dir().join(format!("okkama-traces-{}.spb", std::process::id()));
    let status = tree::okkama()
        .args(["build", "-o"])
        .arg(&output)
        .arg(program("recursion"))
        .status()
        .unwrap();
    assert!(status.success());
    assert!(map_of(&output).is_file(), "build writes the map beside the artifact");
    let source = stderr(&okkama(&["run"], &program("recursion"), true));
    let traced = stderr(&okkama(&["exec"], &output, true));
    let vm = stderr(&okkama_traced(&["exec"], &output, "vm"));
    let plain = stderr(&okkama(&["exec"], &output, false));
    std::fs::rename(map_of(&output), map_of(&output).with_extension("away")).unwrap();
    let unmapped = stderr(&okkama(&["exec"], &output, true));
    let _ = std::fs::remove_file(map_of(&output).with_extension("away"));
    let _ = std::fs::remove_file(&output);
    assert_eq!(traced, source, "exec with the map draws what run draws");
    assert!(traced.contains("  at Worker.fail (") && traced.contains("  at main ("), "{traced}");
    assert!(!traced.contains(" [f") && !traced.contains("Sparrow"), "{traced}");
    assert!(
        vm.starts_with("Panic: stop\nStack trace (Sparrow, most recent call first):\n  at Worker.fail [f"),
        "{vm}"
    );
    assert!(vm.contains(": panic r") && vm.contains("  at main [f"), "{vm}");
    assert!(unmapped.starts_with("Panic: stop\nStack trace (most recent call first):\n  at Worker.fail\n"), "{unmapped}");
    assert!(unmapped.contains("\n  at main\n") && !unmapped.contains("-->") && !unmapped.contains(" [f"), "{unmapped}");
    assert_eq!(plain, "Panic: stop\n");
}

#[test]
fn cause_stacks_preserve_each_origin() {
    for (name, entries) in [("chain", 3), ("rethrow", 1), ("cause", 2), ("cause_callee", 2)] {
        let output = okkama(&["run"], &program(name), true);
        let text = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{text}");
        println!("=== {name} ===\n{text}");
        assert_eq!(text.matches("Caused by:").count(), entries - 1, "{text}");
        assert_eq!(text.matches("Stack trace (most recent call first):").count(), entries, "{text}");
        assert_eq!(text.matches("--> ").count(), entries, "{text}");
        let parts: Vec<_> = text.split("Caused by:\n").collect();
        let expected: &[&[&str]] = match name {
            "chain" => &[
                &["chain.ok:18:57", "at Orders.place", "at main"],
                &["chain.ok:12:56", "at Store.save", "at Orders.place"],
                &["chain.ok:7:22", "at Disk.write", "at Store.save"],
            ],
            "rethrow" => &[&["rethrow.ok:5:21", "at Store.load", "at Store.retry", "at main"]],
            "cause" => &[
                &["cause.ok:8:56", "at Orders.place", "at main"],
                &["cause.ok:6:30", "at Orders.save", "at Orders.place"],
            ],
            "cause_callee" => &[
                &["cause_callee.ok:10:23", "at Store.failed", "at Store.save", "at main"],
                &["cause_callee.ok:6:22", "at Disk.write", "at Store.save"],
            ],
            _ => unreachable!(),
        };
        for (part, expected) in parts.iter().zip(expected) {
            for fragment in *expected {
                assert!(part.contains(fragment), "missing {fragment}:\n{text}");
            }
        }
        for cause in parts.iter().skip(1) {
            assert!(cause.lines().all(|line| line.starts_with("  ")), "{text}");
        }
        if name == "rethrow" {
            assert_eq!(text.matches("Broken: Broken.broken").count(), 1, "{text}");
            assert!(!text.contains("rethrow.ok:10:"), "{text}");
        }
        let plain = stderr(&okkama(&["run"], &program(name), false));
        assert_eq!(plain.matches("Caused by:").count(), entries - 1, "{plain}");
        assert!(!plain.contains("Stack trace") && !plain.contains("-->"), "{plain}");
    }
}

#[test]
fn bytecode_cause_stacks_preserve_each_origin() {
    for (name, entries, frames) in [
        ("chain", 3, &["Orders.place", "Store.save", "Disk.write"][..]),
        ("rethrow", 1, &["Store.load", "Store.retry"][..]),
        ("cause", 2, &["Orders.place", "Orders.save"][..]),
        ("cause_callee", 2, &["Store.failed", "Disk.write"][..]),
    ] {
        let output = std::env::temp_dir().join(format!("okkama-cause-traces-{}-{name}.spb", std::process::id()));
        let built = tree::okkama()
            .args(["build", "-o"])
            .arg(&output)
            .arg(program(name))
            .output()
            .unwrap();
        assert!(built.status.success(), "{}", stderr(&built));
        let traced = okkama(&["exec"], &output, true);
        let vm = okkama_traced(&["exec"], &output, "vm");
        let plain = okkama(&["exec"], &output, false);
        let _ = std::fs::remove_file(&output);
        let _ = std::fs::remove_file(map_of(&output));
        assert_eq!(traced.status.code(), Some(1));
        assert_eq!(vm.status.code(), Some(1));
        assert_eq!(plain.status.code(), Some(1));
        let traced = stderr(&traced);
        let vm = stderr(&vm);
        let plain = stderr(&plain);
        assert_eq!(traced, stderr(&okkama(&["run"], &program(name), true)), "exec with the map draws what run draws");
        for (report, header, frame_end) in [
            (&traced, "Stack trace (most recent call first):", " ("),
            (&vm, "Stack trace (Sparrow, most recent call first):", " [f"),
        ] {
            assert_eq!(report.matches("Caused by:").count(), entries - 1, "{report}");
            assert_eq!(report.matches(header).count(), entries, "{report}");
            for frame in frames {
                assert!(report.contains(&format!("at {frame}{frame_end}")), "{report}");
            }
            for cause in report.split("Caused by:\n").skip(1) {
                assert!(cause.lines().all(|line| line.starts_with("  ")), "{report}");
            }
        }
        assert!(!plain.contains("Stack trace"), "{plain}");
        assert_eq!(plain.matches("Caused by:").count(), entries - 1, "{plain}");
        if name == "rethrow" {
            assert_eq!(plain, "Broken: Broken.broken\n");
        }
    }
}

/// #1017: the carets under the place of a failure count terminal cells, as
/// the compiler's diagnostics do: a wide character before the place takes two.
#[test]
fn the_place_is_underlined_by_display_width() {
    let path = std::env::temp_dir().join(format!("okkama-trace-width-{}.ok", std::process::id()));
    let line = "main() is int { let s = \"🙂🙂\"; panic s; }";
    std::fs::write(&path, format!("module app v1.0.0;\n{line}\n")).unwrap();
    let output = okkama(&["run"], &path, true);
    let _ = std::fs::remove_file(&path);
    let text = stderr(&output);
    let shown = format!("2 | {line}\n");
    let at = text.find(&shown).unwrap_or_else(|| panic!("no source line in:\n{text}"));
    let carets = text[at + shown.len()..].lines().next().unwrap();
    let before = &line[..line.find("panic").unwrap()];
    // Two emoji of two cells each, everything else one cell a character.
    let cells = before.chars().count() + 2;
    assert_eq!(carets, format!("  | {}{}", " ".repeat(cells), "^".repeat("panic s".len())), "{text}");
}
