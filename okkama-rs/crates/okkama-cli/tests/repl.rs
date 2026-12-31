//! #588: `okkama repl` on Sparrow, driven by stdin scripts (no terminal: no prompt, no line editor), and one
//! pseudo-terminal test for the line editor's history.
mod tree;
use std::io::Write;
use std::process::{Command, Stdio};

/// Run `okkama repl` on `lines`; (stdout, stderr).
fn repl(lines: &[&str]) -> (String, String) {
    repl_in(std::path::Path::new("."), lines)
}

fn repl_in(dir: &std::path::Path, lines: &[&str]) -> (String, String) {
    // #1396: every memo hit of a cell's end is checked by its full walk (on in a debug build only).
    let mut child = tree::okkama()
        .arg("repl")
        .current_dir(dir)
        .env("SPARROW_CORE_CHECK_END", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut script = lines.join("\n");
    script.push('\n');
    child.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    (String::from_utf8_lossy(&output.stdout).into_owned(), String::from_utf8_lossy(&output.stderr).into_owned())
}

const RES: &str = "object Res { has name is string; Res(:name); label() is string { name; } \
                   destroy { Stdout().writeln(\"destroy \" + name); } }";

#[test]
fn values_declarations_and_commands() {
    let (out, err) = repl(&[
        "let x = 40",
        "x + 2",
        "object Point { has x, y is int; Point(:x, :y); sum() is int { x + y; } }",
        "let p = Point(x: 1, y: 2)",
        "p.sum() + x",
        ":vars",
        "let x = \"text\"",
        "x",
        "let f = (n is int) is int { n * 2; }",
        ":vars",
        ":decls",
        ":nope",
    ]);
    assert_eq!(
        out,
        "42 (int)\n43 (int)\nx: int\np: Point\n\"text\" (string, 4 chars)\np: Point\nx: string\n\
         object Point { has x, y is int; Point(:x, :y); sum() is int { x + y; } }\n"
    );
    assert!(err.contains("note: `f` ((int) is int) is not kept between inputs"), "{err}");
    assert!(err.contains("unknown command `:nope`"), "{err}");
}

#[test]
fn errors_leave_the_session_usable() {
    let (out, err) = repl(&["let a = 1", "let b = a +", ";", "let c = [1][5]", "a + 1", "nope()", "a"]);
    assert_eq!(out, "2 (int)\n1 (int)\n");
    assert!(err.contains("Array index out of bounds: index 5, length 1"), "{err}");
    assert!(err.contains("error"), "{err}");
}

/// The destroy-trace oracle: every resource is destroyed once, in reverse creation order where a scope closes.
#[test]
fn resources_live_as_long_as_their_variables() {
    let (out, err) = repl(&[
        "import \"io/stdout\" take Stdout;",
        RES,
        "let a = Res(name: \"A\")",
        "let b = Res(name: \"B\")",
        "let alias = b",
        "Stdout().writeln(\"kept \" + a.label() + b.label() + alias.label())",
        "let a = Res(name: \"A2\")",
        "Stdout().writeln(\"after rebinding\")",
        "let failing = Res(name: \"F\"); [1][5]",
        "Stdout().writeln(\"after failure\")",
        ":reset",
        "Stdout().writeln(\"fresh\")",
    ]);
    assert_eq!(
        out,
        "kept ABB\ndestroy A\nafter rebinding\ndestroy F\nafter failure\ndestroy A2\ndestroy B\n",
        "{err}"
    );
    assert!(err.contains("Stdout"), "after :reset the import is gone: {err}");
}

#[test]
fn async_cells_keep_resources_and_exit_destroys_them() {
    let (out, err) = repl(&[
        "import \"io/stdout\" take Stdout;",
        RES,
        "object Work { Work(); async twice(n is int) is int { n * 2; } async make(name is string) is Res { Res(name: name); } }",
        "let r = Res(name: \"R\")",
        "let v = await Work().twice(21)",
        "let m = await Work().make(\"M\")",
        "v + 0",
        "r.label() + m.label()",
    ]);
    assert_eq!(out, "42 (int)\n\"RM\" (string, 2 chars)\ndestroy M\ndestroy R\n", "{err}");
}

#[test]
fn a_declaration_that_changes_earlier_ownership_is_rejected() {
    let (out, err) = repl(&[
        "role Shape { area() is int; }",
        "object Square does Shape { Square(); area() is int { 4; } }",
        "object Box { has shape is Shape; Box(:shape); }",
        "let b = Box(shape: Square())",
        "object Owning does Shape { Owning(); area() is int { 1; } destroy { } }",
        "b.shape.area()",
    ]);
    assert!(err.contains(":reset starts a fresh session"), "{err}");
    assert_eq!(out, "", "{err}");
}

/// On a terminal the line editor recalls the previous input with the up arrow.
#[test]
fn the_up_arrow_recalls_the_previous_input() {
    if Command::new("python3").arg("--version").output().is_err() {
        return;
    }
    let script = r#"
import os, pty, sys, time, select
pid, fd = pty.fork()
if pid == 0:
    os.environ["HOME"] = sys.argv[2]
    os.execv(sys.argv[1], [sys.argv[1], "repl"])
def read_until(text, limit=20):
    out, end = b"", time.time() + limit
    while time.time() < end and text not in out:
        ready, _, _ = select.select([fd], [], [], 0.2)
        if ready:
            try:
                out += os.read(fd, 4096)
            except OSError:
                break
    return out
read_until(b"okkama> ")
os.write(fd, b"20 + 1\r")
first = read_until(b"21 (int)")
os.write(fd, b"\x1b[A\r")
second = read_until(b"21 (int)")
os.write(fd, b":quit\r")
time.sleep(0.5)
print("ok" if b"21 (int)" in first and b"21 (int)" in second else "fail", repr(first + second))
"#;
    let home = std::env::temp_dir().join(format!("okkama-repl-home-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let output = Command::new("python3")
        .args(["-c", script, tree::OKKAMA, home.to_str().unwrap()])
        .env("OKKAMA_STDLIB_DIR", tree::std_dir())
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(report.starts_with("ok"), "{report}");
}

/// #1009: a cell's deep recursion fails with the VM's "Stack overflow" and the
/// session goes on; on the 8 MiB main thread it killed the process.
#[test]
fn a_deep_recursion_fails_and_the_session_continues() {
    let (out, err) = repl(&[
        "object D { D(); go(n is int) is int { if n == 0 { 0; } else { 1 + self.go(n - 1); } } }",
        "D().go(100000000)",
        "1 + 1",
    ]);
    assert!(err.contains("Stack overflow"), "{err}");
    assert!(out.contains("2 (int)"), "{out}");
}

/// #1017: a variable whose type comes from a module imported `as` (or as a
/// namespace) carries into the next inputs; they failed with `Type "Stdout"
/// is not declared` until `:reset`.
#[test]
fn variables_of_imported_types_carry_over() {
    let (out, err) = repl(&[
        "import \"io/stdout\" as out;",
        "import \"time/duration\";",
        "let s = out.Stdout();",
        "let d = [\"x\": duration.Duration(seconds: 1.rat())];",
        "1 + 1",
        "s.writeln(\"still here\")",
        "d.size()",
        ":vars",
    ]);
    assert_eq!(out, "2 (int)\nstill here\n1 (int)\ns: Stdout\nd: %string:Duration\n", "{err}");
    assert!(err.is_empty(), "{err}");
}

/// #1779: the cases of an error enum with data are several objects of one name; what a later cell adds
/// before them does not move them.
#[test]
fn enums_with_data_carry_over() {
    let (out, err) = repl(&[
        "enum Shape = (round(r is int), wide(a is int, name is string), flat);",
        "let s is Shape = Shape.wide(2, \"x\");",
        "import \"json\" take JsonError, ParsedJson;",
        "let doc = ParsedJson(\"{\\\"a\\\":1}\").root();",
        "enum Early = (one(n is int), two(n is int, m is int));",
        "let e is Early = Early.two(1, 2);",
        "doc.int(\"a\")",
        "(match s { case Shape.wide(a, name): name + a.string(); case _: \"other\"; })",
        "(try { doc.int(\"b\"); } catch JsonError.missing(pointer) { pointer.length(); })",
        "(match e { case Early.two(n, m): n + m; case _: 0; })",
    ]);
    assert_eq!(out, "1 (int)\n\"x2\" (string, 2 chars)\n2 (int)\n3 (int)\n", "{err}");
    assert!(err.is_empty(), "{err}");
}

/// #1017: a bracket inside a fenced raw string or a block comment does not
/// leave the input open; an open raw string or comment does.
#[test]
fn raw_strings_and_block_comments_do_not_open_brackets() {
    let (out, err) = repl(&[
        "let q = ```(```;",
        "q",
        "/* ( */ 1 + 1",
        "let r = ```a",
        "b```;",
        "r.length()",
    ]);
    assert_eq!(out, "\"(\" (string, 1 chars)\n2 (int)\n3 (int)\n", "{err}");
    assert!(err.is_empty(), "{err}");
}

/// #1017: `const` and `hidden` declarations are declarations, tests and fakes
/// get a clear answer, and an input that ends on an operator goes on.
#[test]
fn constants_hidden_declarations_and_continued_operators() {
    let (out, err) = repl(&[
        "const LIMIT = 40;",
        "hidden object Secret { Secret(); value() is int { 2; } }",
        "LIMIT + Secret().value()",
        "let xs = [1, 2, 3];",
        "let total = xs.size() +",
        "  10;",
        "total",
        "test \"x\" { test.ok(true); }",
    ]);
    assert_eq!(out, "42 (int)\n13 (int)\n", "{err}");
    assert_eq!(err, "okkama: test declarations belong to test mode (`okkama run -t`); the REPL runs none\n");
}

/// #1395: a cell's end awaits an async destroy and gives up a task a plain destroy started meanwhile (Bible 20.13): that
/// task is never resumed, in a later cell either (before, the next cell's scheduler woke it on its timer, after the
/// cell's values were closed). A task a cell spawns without such an end still runs on in the next cell, as before.
#[test]
fn a_task_a_cells_end_gave_up_never_wakes_in_a_later_cell() {
    const IMPORTS: [&str; 4] = [
        "import \"io/stdout\" take Stdout;",
        "import \"async/event\" take Event;",
        "import \"time/clock\" take SystemClock;",
        "import \"time/duration\" take Duration;",
    ];
    const WAITER: &str = "object Waiter { Waiter(); async sleeps() is int { \
        await SystemClock().wait(Duration(seconds: rat(1, 20))); Stdout().writeln(\"sleeper woke\"); 1; } }";
    let mut lines: Vec<&str> = IMPORTS.to_vec();
    lines.extend([
        "let e = Event()",
        "let d = SystemClock()",
        "let z = Duration(seconds: rat(1, 5))",
        WAITER,
        "object Quick { has name is string; Quick(:name); label() is string { name; } \
         destroy { Stdout().writeln(\"closing \" + name); let left = spawn Waiter().sleeps(); } }",
        "object Slow { has name is string; Slow(:name); label() is string { name; } async destroy { \
         Stdout().writeln(\"closing \" + name); await SystemClock().wait(Duration(seconds: rat(1, 1000))); \
         Stdout().writeln(\"off: \" + name); } }",
        "object Reader { Reader(); async quiet(slow is Slow, quick is Quick, never is Event) is int { \
         await never.wait(); slow.label().length() + quick.label().length(); } }",
        "object Desk { Desk(); async lend(never is Event) is void { let slow = Slow(name: \"slow\"); \
         let quick = Quick(name: \"quick\"); let child = spawn Reader().quiet(slow, quick, never); \
         Stdout().writeln(\"lend ends\"); } }",
        "await Desk().lend(e)",
        "Stdout().writeln(\"cell 1 done\")",
        "await d.wait(z)",
        "Stdout().writeln(\"cell 2 done\")",
    ]);
    let (out, err) = repl(&lines);
    assert_eq!(out, "lend ends\nclosing quick\nclosing slow\noff: slow\ncell 1 done\ncell 2 done\n", "{err}");
    // Nor is it waited for: the given-up task sleeps 10 s, and a later cell that can never progress reports its stall at
    // once (before, it waited for that timer, then woke the task).
    let long = lines.iter().map(|line| line.replace("rat(1, 20)", "rat(10, 1)")).collect::<Vec<_>>();
    let mut lines: Vec<&str> = long.iter().map(String::as_str).filter(|line| !line.starts_with("await d.wait")).collect();
    let at = lines.iter().position(|line| line.starts_with("Stdout().writeln(\"cell 2")).unwrap();
    lines.insert(at, "await e.wait()");
    let started = std::time::Instant::now();
    let (out, err) = repl(&lines);
    assert_eq!(out, "lend ends\nclosing quick\nclosing slow\noff: slow\ncell 1 done\ncell 2 done\n", "{err}");
    assert!(err.contains("async main cannot complete: no task can make progress"), "{err}");
    assert!(started.elapsed() < std::time::Duration::from_secs(6), "waited for a given-up task's timer: {:?}", started.elapsed());
    let mut lines: Vec<&str> = IMPORTS.to_vec();
    lines.extend([
        "let d = SystemClock()",
        "let z = Duration(seconds: rat(1, 5))",
        WAITER,
        "let t = spawn Waiter().sleeps()",
        "Stdout().writeln(\"cell 1 done\")",
        "await d.wait(z)",
        "Stdout().writeln(\"cell 2 done\")",
    ]);
    let (out, err) = repl(&lines);
    assert_eq!(out, "cell 1 done\nsleeper woke\ncell 2 done\n", "{err}");
}

/// #1459: an appended declaration warns before its stub can run, once per site, on either engine.
#[test]
fn a_new_cells_stub_warns_and_panics_at_the_same_site() {
    for interpret in ["0", "1"] {
        let mut child = tree::okkama().arg("repl").env("SPARROW_CORE_INTERPRET", interpret)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(
            b"1+1\nobject L { L(); p() is int { ...; } }\nL().p()\n1+2\n"
        ).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let out = String::from_utf8(output.stdout).unwrap();
        let err = String::from_utf8(output.stderr).unwrap();
        assert_eq!(out, "2 (int)\n3 (int)\n", "{err}");
        let site = "unimplemented at \"<repl>\" line 4";
        assert!(err.starts_with(&format!("{site}\n")), "{err}");
        assert!(err.contains(&format!("Panic: {site}\n")), "{err}");
        assert_eq!(err.matches(site).count(), 2, "one warning and one panic: {err}");
    }
}

#[test]
fn every_stub_on_a_line_and_in_a_new_input_warns() {
    let (out, err) = repl(&[
        "object L { L(); p() is int { ...; ...; } }",
        "...;",
        "...;",
        "1+2",
    ]);
    assert_eq!(out, "3 (int)\n", "{err}");
    assert_eq!(err.matches("unimplemented at \"<repl>\" line 4").count(), 2, "{err}");
    // Each input warns and then panics, even when its source location equals the preceding input's.
    assert_eq!(err.matches("unimplemented at \"<input>\"").count(), 4, "{err}");
}

/// #1485: a stub in an input is named at the line the user typed, as the input's diagnostics are
/// (`<input>:1:…`), in the warning and in the panic, on either engine.
#[test]
fn an_inputs_stub_is_named_at_the_line_the_user_typed() {
    for interpret in ["0", "1"] {
        let mut child = tree::okkama().arg("repl").env("SPARROW_CORE_INTERPRET", interpret)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(b"...;\n").unwrap();
        let output = child.wait_with_output().unwrap();
        let err = String::from_utf8(output.stderr).unwrap();
        let site = "unimplemented at \"<input>\" line 1";
        assert!(err.starts_with(&format!("{site}\n")), "{err}");
        assert!(err.contains(&format!("Panic: {site}\n")), "{err}");
        assert!(!err.contains("line 2"), "{err}");
    }
}

/// #1538: in a Blade project the module of a cell carries no version, as no file there does; the project's own
/// files are imported, also as a folder (#1534).
#[test]
fn a_session_in_a_blade_project_imports_its_files() {
    let dir = std::env::temp_dir().join(format!("okkama-repl-project-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("shop")).unwrap();
    std::fs::write(dir.join("blade.toml"), "[module]\nname = \"app\"\nversion = \"1.0.0\"\n").unwrap();
    std::fs::write(dir.join("shop/item.ok"), "module app/shop/item;\nobject Item { Item(); n() is int { 41; } }\n").unwrap();
    let (out, err) = repl_in(&dir, &["import \"shop/*\";", "let item = shop.Item()", "item.n() + 1", "import \"io/*\" take Stdout;", "Stdout().writeln(\"x\")"]);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!((out.as_str(), err.as_str()), ("42 (int)\nx\n", ""));
}

#[test]
fn cap_bindings_keep_only_the_local_names_between_cells() {
    let (out, err) = repl(&[
        "object Card { Card(); shows Public { id is int { 3; } name is string { \"Ada\"; } } }",
        "let (:id as key, :name) = Card()::Public",
        "key + name.length()",
        ":vars",
    ]);
    assert_eq!(out, "6 (int)\nkey: int\nname: string\n", "{err}");
}

#[test]
fn capability_keywords_are_contextual_in_repl_cells() {
    let (out, err) = repl(&[
        "let shows = 7",
        "shows + 1",
        "let cap = 8",
        "cap + 1",
        "object Point { has x is int; Point(:x); shows Local { n is int { x; } } }",
        "shows Point::Remote { n is int { Point::x; } }",
        "let p = Point(x: 5)",
        "p::Local::n + p::Remote::n",
    ]);
    assert_eq!(err, "");
    assert_eq!(out, "8 (int)\n9 (int)\n10 (int)\n");

    let (_, err) = repl(&["cap Point::Remote {}"]);
    assert!(err.contains("Replace 'cap' with 'shows'"), "{err}");
}

/// #1813: a backtick string goes on until its closing backtick, and what its text holds is not code. A regex may
/// hold a bracket and end with an operator's character.
#[test]
fn backtick_strings_and_regexes_do_not_open_brackets() {
    let (out, err) = repl(&[
        "let n = 7;",
        "`a ( {n}`",
        "`{{ [ \\` {n:03}`",
        "let text = `one {n +",
        "1} two (",
        "three`;",
        "text",
        "\"a(\" =~ m/[(]/",
        "2 + 2",
    ]);
    assert_eq!(out, "\"a ( 7\" (string, 5 chars)\n\"{ [ ` 007\" (string, 9 chars)\n\"one 8 two (\\nthree\" (string, 17 chars)\ntrue (bool)\n4 (int)\n", "{err}");
    assert!(err.is_empty(), "{err}");
}
