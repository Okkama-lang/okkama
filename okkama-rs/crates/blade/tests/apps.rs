//! #1406: one project, several named apps, through the real `blade`: each app is built and run on its own from its
//! own entry and what it imports; `--all` builds each and runs them together under supervision; legacy `[build]`
//! projects keep working.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

struct Project(PathBuf);

const SHOP: &str = r#"[module]
name = "shop"

[apps."cmd/web"]
args = ["--port", "8080"]

[apps."cmd/cli"]

[apps."tools/web"]

[apps."app/v01/bin/web"]
"#;

impl Project {
    fn new(name: &str) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("blade-apps-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Self(root)
    }

    fn shop(name: &str) -> Self {
        let project = Self::new(name);
        project.write("blade.toml", SHOP);
        project.write("src/shop/model.ok", "module shop/model;\n\nobject Price {\n    has cents is int;\n    Price(:cents);\n    text() is string { return \"$\" + (cents / 100).string(); }\n}\n");
        project.write("src/web/router.ok", "module web/router;\n\nobject Router {\n    Router();\n    route(path is string) is string { return \"route \" + path; }\n}\n");
        project.write("src/cli/commands.ok", "module cli/commands;\n\nobject Commands {\n    Commands();\n    command(name is string) is string { return \"command \" + name; }\n}\n");
        project.program("cmd/web", "src/web/router", "Router", "route", "\"/\"");
        project.program("cmd/cli", "src/cli/commands", "Commands", "command", "\"list\"");
        project.program("tools/web", "src/web/router", "Router", "route", "\"/tools\"");
        project.program("app/v01/bin/web", "src/web/router", "Router", "route", "\"/v01\"");
        project
    }

    /// `src/NAME.ok`: prints its name, a shared price, one of its own module's results and its arguments.
    fn program(&self, name: &str, own: &str, object: &str, action: &str, argument: &str) {
        self.write(
            &format!("src/{name}.ok"),
            &format!(
                "module {name};\nimport \"src/shop/model\" take Price;\nimport \"{own}\" take {object};\n\
                 import \"cli/arguments\" take ProcessArguments;\nimport \"io/stdout\" take Stdout;\n\n\
                 main() is int {{\n    Stdout().writeln(\"{name} \" + Price(cents: 1200).text() + \" \" + {object}().{action}({argument}) + \" [\" + \
                 ProcessArguments().strings().join(\" \") + \"]\");\n    return 0;\n}}\n"
            ),
        );
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.0.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn command(&self, args: &[&str]) -> Command {
        let bin = bin_dir();
        let mut command = Command::new(bin.join(format!("blade{}", std::env::consts::EXE_SUFFIX)));
        command
            .args(args)
            .current_dir(&self.0)
            .env("BLADE_OKKAMA", bin.join(format!("okkama{}", std::env::consts::EXE_SUFFIX)))
            .env("OKKAMA_STDLIB_DIR", Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std"));
        command
    }

    fn blade(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn stamp(&self, app: &str) -> String {
        std::fs::read_to_string(self.0.join(format!("target/{app}.spb.blade-stamp"))).unwrap_or_default()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn err(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn ok(output: Output) -> String {
    assert!(output.status.success(), "{}{}", out(&output), err(&output));
    out(&output)
}

#[test]
fn each_app_builds_and_runs_on_its_own() {
    let shop = Project::shop("own");
    // Several apps and none named: no guess.
    let unnamed = shop.blade(&["build"]);
    assert_eq!(unnamed.status.code(), Some(2));
    assert!(err(&unnamed).contains("4 apps") && err(&unnamed).contains("--all"), "{}", err(&unnamed));

    ok(shop.blade(&["build", "cmd/cli"]));
    assert!(shop.0.join("target/cmd/cli.spb").is_file() && !shop.0.join("target/cmd/web.spb").exists());
    // The CLI's artifact holds the CLI and what it imports, nothing of the web app.
    let map = std::fs::read_to_string(shop.0.join("target/cmd/cli.spb.map")).unwrap();
    assert!(map.contains(" project src/cmd/cli.ok\n") && map.contains(" project src/shop/model.ok\n"), "{map}");
    assert!(!map.contains("src/cmd/web.ok") && !map.contains("src/web/router.ok"), "{map}");

    assert_eq!(ok(shop.blade(&["run", "cmd/cli", "--", "-x", "two words"])), "cmd/cli $12 command list [-x two words]\n");
    assert_eq!(ok(shop.blade(&["run", "cmd/web"])), "cmd/web $12 route / [--port 8080]\n", "its [apps] args");
    // Same leaf, other paths: other apps with other outputs.
    assert_eq!(ok(shop.blade(&["run", "tools/web"])), "tools/web $12 route /tools []\n");
    assert_eq!(ok(shop.blade(&["run", "app/v01/bin/web"])), "app/v01/bin/web $12 route /v01 []\n");
    for output in ["target/cmd/web.spb", "target/tools/web.spb", "target/app/v01/bin/web.spb"] {
        assert!(shop.0.join(output).is_file(), "{output}");
    }
    // Only declared names, exactly.
    for name in ["web", "cmd", "src/cmd/web.ok", "../cmd/web", "cmd/../cmd/web", "/etc"] {
        for command in ["build", "run"] {
            let refused = shop.blade(&[command, name]);
            assert_eq!(refused.status.code(), Some(2), "{command} {name}");
            assert!(err(&refused).contains(&format!("no app \"{name}\"")), "{command} {name}: {}", err(&refused));
        }
    }
    // Arguments after -- go to one app.
    let broadcast = shop.blade(&["run", "--all", "--", "x"]);
    assert_eq!(broadcast.status.code(), Some(2));
    assert!(err(&broadcast).contains("go to one app"), "{}", err(&broadcast));
}

#[test]
fn a_change_rebuilds_the_apps_that_read_it_and_a_broken_app_stops_only_itself() {
    let shop = Project::shop("changes");
    assert_eq!(ok(shop.blade(&["build", "--all"])).lines().count(), 4);
    let stamps = |shop: &Project| ["cmd/web", "cmd/cli", "tools/web", "app/v01/bin/web"].map(|app| shop.stamp(app));
    let before = stamps(&shop);
    // Running builds nothing that is up to date.
    ok(shop.blade(&["run", "cmd/web"]));
    ok(shop.blade(&["run", "cmd/cli"]));
    assert_eq!(stamps(&shop), before);

    // An edit only the CLI reads rebuilds only the CLI.
    shop.write("src/cli/commands.ok", "module cli/commands;\n\nobject Commands {\n    Commands();\n    command(name is string) is string { return \"cmd \" + name; }\n}\n");
    assert_eq!(ok(shop.blade(&["run", "cmd/cli"])), "cmd/cli $12 cmd list []\n");
    ok(shop.blade(&["run", "cmd/web"]));
    let after_cli = stamps(&shop);
    assert_ne!(after_cli[1], before[1], "the CLI");
    assert_eq!(after_cli[0], before[0], "the web app read nothing that changed");

    // An edit of the shared module rebuilds every app that imports it.
    shop.write("src/shop/model.ok", "module shop/model;\n\nobject Price {\n    has cents is int;\n    Price(:cents);\n    text() is string { return \"USD \" + (cents / 100).string(); }\n}\n");
    assert_eq!(ok(shop.blade(&["run", "cmd/web"])), "cmd/web USD 12 route / [--port 8080]\n");
    assert_eq!(ok(shop.blade(&["run", "cmd/cli"])), "cmd/cli USD 12 cmd list []\n");
    let after_shared = stamps(&shop);
    assert_ne!(after_shared[0], after_cli[0]);
    assert_ne!(after_shared[1], after_cli[1]);

    // A broken web-only file: the CLI builds and runs; the web apps do not; --all builds what it can and fails.
    shop.write("src/web/router.ok", "module web/router;\n\nobject Router {\n    Router();\n    route(path is string) is string { return 1; }\n}\n");
    ok(shop.blade(&["build", "cmd/cli"]));
    assert_eq!(ok(shop.blade(&["run", "cmd/cli"])), "cmd/cli USD 12 cmd list []\n");
    let web = shop.blade(&["build", "cmd/web"]);
    assert_eq!(web.status.code(), Some(2));
    assert!(err(&web).contains("src/web/router.ok") && err(&web).contains("blade: app cmd/web:"), "{}", err(&web));
    let all = shop.blade(&["build", "--all"]);
    assert_eq!(all.status.code(), Some(2));
    assert_eq!(out(&all), "built target/cmd/cli.spb\n", "the CLI is built, the others fail: {}", err(&all));
    for app in ["cmd/web", "tools/web", "app/v01/bin/web"] {
        assert!(err(&all).contains(&format!("blade: app {app}: build failed")), "{app}: {}", err(&all));
    }
    // run --all starts nothing when any app does not build.
    let none = shop.blade(&["run", "--all"]);
    assert_eq!(none.status.code(), Some(2));
    assert!(err(&none).contains("no app started") && out(&none).is_empty(), "{}{}", out(&none), err(&none));
}

const SUPERVISED: &str = r#"[apps."cmd/long"]
[apps."cmd/quick"]
"#;

fn supervised(name: &str, with_failing: bool) -> Project {
    let project = Project::new(name);
    project.write("blade.toml", &format!("{SUPERVISED}{}", if with_failing { "[apps.\"cmd/fail\"]\n" } else { "" }));
    let wait = |seconds: &str| {
        format!(
            "import \"time/clock\" take SystemClock;\nimport \"time/duration\" take Duration;\nimport \"io/stdout\" take Stdout;\n\n\
             async main() is int {{\n    await SystemClock().wait(Duration(seconds: rat({seconds})));\n"
        )
    };
    project.write("src/cmd/long.ok", &format!("module cmd/long;\n{}    return 0;\n}}\n", wait("60, 1")));
    project.write(
        "src/cmd/fail.ok",
        &format!("module cmd/fail;\n{}    Stdout().writeln(\"fail ends with 3\");\n    return 3;\n}}\n", wait("1, 2")),
    );
    project.write(
        "src/cmd/quick.ok",
        "module cmd/quick;\nimport \"io/stdout\" take Stdout;\n\nmain() is int {\n    Stdout().writeln(\"quick done\");\n    return 0;\n}\n",
    );
    ok(project.blade(&["build", "--all"]));
    project
}

/// No process of the project's `long` app is left.
fn long_ended(project: &Project) -> bool {
    let artifact = project.0.join("target/cmd/long.spb").display().to_string();
    let listed = Command::new("ps").args(["-A", "-o", "args="]).output().unwrap();
    !String::from_utf8_lossy(&listed.stdout).lines().any(|line| line.contains(&artifact))
}

#[test]
fn run_all_keeps_a_finished_app_and_stops_everything_when_one_fails() {
    let project = supervised("fails", true);
    let started = Instant::now();
    let run = project.blade(&["run", "--all"]);
    assert_eq!(run.status.code(), Some(3), "the failing app's status: {}", err(&run));
    assert!(started.elapsed() < Duration::from_secs(30), "the long app was stopped, not waited for");
    let (stdout, stderr) = (out(&run), err(&run));
    assert!(stdout.contains("[cmd/quick] quick done\n") && stdout.contains("[cmd/fail] fail ends with 3\n"), "{stdout}");
    assert!(stderr.contains("blade: app cmd/quick ended (exit status: 0)"), "{stderr}");
    assert!(stderr.contains("blade: app cmd/fail ended (exit status: 3)"), "{stderr}");
    assert!(stderr.contains("blade: app cmd/long stopped"), "{stderr}");
    // The quick app ended first and the others went on until the failure.
    assert!(stderr.find("cmd/quick ended") < stderr.find("cmd/fail ended"), "{stderr}");
    assert!(long_ended(&project));
}

#[test]
fn an_interrupt_stops_and_reaps_every_app() {
    let project = supervised("interrupt", false);
    let child = project.command(&["run", "--all"]).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    // Wait until the long app runs (the quick one has ended by then or soon after).
    let deadline = Instant::now() + Duration::from_secs(30);
    while long_ended(&project) {
        assert!(Instant::now() < deadline, "the long app never started");
        std::thread::sleep(Duration::from_millis(50));
    }
    let killed = Command::new("kill").arg("-INT").arg(child.id().to_string()).status().unwrap();
    assert!(killed.success());
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(130), "{}", err(&output));
    assert!(err(&output).contains("blade: app cmd/long stopped"), "{}", err(&output));
    assert!(long_ended(&project), "no app is left behind");
}

#[test]
fn a_project_without_apps_builds_and_runs_as_before() {
    let project = Project::new("legacy");
    project.write("blade.toml", "[module]\nname = \"acme/tool\"\n[run]\nargs = [\"configured\"]\n");
    project.write(
        "src/main.ok",
        "module app;\nimport \"cli/arguments\" take ProcessArguments;\nimport \"io/stdout\" take Stdout;\n\n\
         main() is int {\n    Stdout().writeln(ProcessArguments().strings().join(\" \"));\n    return 0;\n}\n",
    );
    assert_eq!(ok(project.blade(&["build"])), "built target/tool.spb\n");
    assert_eq!(ok(project.blade(&["run", "--", "more"])), "configured more\n");
    #[cfg(unix)]
    {
        // The program gets the bytes, and it is the program that refuses to read them as text (#1692).
        use std::os::unix::ffi::OsStrExt;
        let raw = project.command(&["run", "--"]).arg(std::ffi::OsStr::from_bytes(b"\xff")).output().unwrap();
        assert_eq!(raw.status.code(), Some(1), "{}", err(&raw));
        assert!(err(&raw).contains("ArgumentFailure.encoding"), "{}", err(&raw));
    }
    let named = project.blade(&["run", "cmd/web"]);
    assert_eq!(named.status.code(), Some(2));
    assert!(err(&named).contains("names no apps"), "{}", err(&named));
}

/// #1683: every command works on the project `blade new` has just made, and its source needs no formatting or lint.
#[test]
fn a_new_project_passes_its_own_test() {
    let place = Project::new("fresh");
    place.write("README.md", "The directory the project is made in.\n");
    ok(place.blade(&["new", "acme/hello"]));
    let new = |args: &[&str]| place.command(args).current_dir(place.0.join("acme/hello")).output().unwrap();
    ok(new(&["check"]));
    let tested = new(&["test"]);
    assert!(tested.status.success() && out(&tested).contains("--- PASS: a greeting"), "{}{}", out(&tested), err(&tested));
    assert_eq!(ok(new(&["run"])), "hello from okkama\n");
    let okkama = bin_dir().join(format!("okkama{}", std::env::consts::EXE_SUFFIX));
    for args in [&["fmt", "--check"][..], &["lint"]] {
        let output = Command::new(&okkama).args(args).arg("src/main.ok").current_dir(place.0.join("acme/hello"))
            .env("OKKAMA_STDLIB_DIR", Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std")).output().unwrap();
        assert!(output.status.success(), "{args:?}: {}{}", out(&output), err(&output));
    }
}

/// The directory with the built `blade` and `okkama`: OKKAMA_TEST_BIN_DIR, or the nearest ancestor of this test
/// binary that holds both (cargo test puts it in target/<profile>/deps; other runners may nest it deeper).
fn bin_dir() -> PathBuf {
    let exe = |dir: &Path, name: &str| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if let Some(dir) = std::env::var_os("OKKAMA_TEST_BIN_DIR") {
        let dir = PathBuf::from(dir);
        assert!(exe(&dir, "blade").is_file() && exe(&dir, "okkama").is_file(), "OKKAMA_TEST_BIN_DIR {}", dir.display());
        return dir;
    }
    let me = std::env::current_exe().unwrap();
    let found = me.ancestors().skip(1).find(|dir| exe(dir, "blade").is_file() && exe(dir, "okkama").is_file());
    found.map(Path::to_path_buf).unwrap_or_else(|| {
        panic!("no built blade and okkama above {}: build blade-cli and okkama-cli first, or set OKKAMA_TEST_BIN_DIR", me.display())
    })
}
