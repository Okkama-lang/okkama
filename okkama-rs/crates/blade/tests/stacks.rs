//! #1403: an uncaught failure under `blade run` reports its place and call stack in the source of the project, across
//! the project's files, from the map `okkama build` writes beside the artifact; Sparrow terms only under
//! `OKKAMA_TRACE=vm`; an artifact without its map, or with a map written for another build, still runs and fails
//! with the function names only; a source edited since the build keeps the places and loses its source line.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("blade-stacks-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = Self(root);
        project.write("blade.toml", "[module]\nname = \"app\"\n");
        project.write(
            "src/shop/orders.ok",
            "module shop/orders;\n\nenum OrderError is Error = (refused(id is int));\n\nobject Orders {\n    Orders();\n    \
             place(id is int) is int {\n        if id > 5 { throw OrderError.refused(id); }\n        return id;\n    }\n}\n",
        );
        project.write("src/main.ok", "module app;\nimport \"shop/orders\" take Orders;\n\nmain() is int {\n    Orders().place(7);\n    return 0;\n}\n");
        project
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.0.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn blade(&self, trace: Option<&str>) -> Output {
        let bin = bin_dir();
        let mut command = Command::new(bin.join(format!("blade{}", std::env::consts::EXE_SUFFIX)));
        command
            .arg("run")
            .current_dir(&self.0)
            .env("BLADE_OKKAMA", bin.join(format!("okkama{}", std::env::consts::EXE_SUFFIX)))
            .env("OKKAMA_STDLIB_DIR", Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std"))
            .env_remove("OKKAMA_TRACE");
        if let Some(trace) = trace {
            command.env("OKKAMA_TRACE", trace);
        }
        command.output().unwrap()
    }

    fn failure(&self, trace: Option<&str>) -> String {
        let output = self.blade(trace);
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert!(stderr.starts_with("OrderError: OrderError.refused(7)\n"), "{stderr}");
        stderr
    }

    fn map(&self) -> PathBuf {
        self.0.join("target/app.spb.map")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const STACK: &str = "Stack trace (most recent call first):\n  at shop.orders::Orders.place (src/shop/orders.ok:8:21)\n  \
                     at main (src/main.ok:5:5)\n";

#[test]
fn blade_run_reports_the_failure_in_the_projects_source() {
    let project = Project::new("source");
    let report = project.failure(None);
    assert_eq!(
        report,
        format!("OrderError: OrderError.refused(7)\n --> src/main.ok:5:5\n  |\n5 |     Orders().place(7);\n  |     ^^^^^^^^^^^^^^^^^\n{STACK}")
    );
    assert!(!report.contains(" [f") && !report.contains("Sparrow"), "no instructions or registers by default: {report}");
    let map = std::fs::read_to_string(project.map()).unwrap();
    assert!(!map.contains(project.0.to_str().unwrap()), "the map names project files relative to the project: {map}");

    // Sparrow terms when asked for.
    let vm = project.failure(Some("vm"));
    assert!(vm.contains("Stack trace (Sparrow, most recent call first):\n  at shop.orders::Orders.place [f"), "{vm}");
    assert!(vm.contains(": throw r"), "{vm}");
    // Off: the failure alone.
    assert_eq!(project.failure(Some("off")), "OrderError: OrderError.refused(7)\n");
}

#[test]
fn an_edited_source_keeps_the_places_and_drops_the_line() {
    let project = Project::new("edited");
    project.failure(None);
    // Edited after the build, without a rebuild: `okkama exec` of the same artifact.
    let artifact = project.0.join("target/app.spb");
    let main = std::fs::read_to_string(project.0.join("src/main.ok")).unwrap();
    project.write("src/main.ok", &format!("{main}// edited\n"));
    let exec = Command::new(bin_dir().join(format!("okkama{}", std::env::consts::EXE_SUFFIX)))
        .arg("exec")
        .arg(&artifact)
        .current_dir(&project.0)
        .env("OKKAMA_STDLIB_DIR", Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std"))
        .env_remove("OKKAMA_TRACE")
        .output()
        .unwrap();
    // main.ok's line is not shown (its text is not the one built); the unchanged orders.ok's is.
    assert_eq!(
        String::from_utf8_lossy(&exec.stderr),
        format!(
            "OrderError: OrderError.refused(7)\n --> src/shop/orders.ok:8:21\n  |\n8 |         if id > 5 {{ throw OrderError.refused(id); }}\n  \
             |                     ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^\n{STACK}"
        )
    );
    // Both edited: the places stay, no line is shown.
    let orders = std::fs::read_to_string(project.0.join("src/shop/orders.ok")).unwrap();
    project.write("src/shop/orders.ok", &format!("{orders}// edited\n"));
    let exec = Command::new(bin_dir().join(format!("okkama{}", std::env::consts::EXE_SUFFIX)))
        .arg("exec")
        .arg(&artifact)
        .current_dir(&project.0)
        .env_remove("OKKAMA_TRACE")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&exec.stderr), format!("OrderError: OrderError.refused(7)\n{STACK}"));
}

#[test]
fn an_artifact_without_its_own_map_still_fails_with_the_names() {
    let project = Project::new("unmapped");
    project.failure(None);
    let names = "OrderError: OrderError.refused(7)\nStack trace (most recent call first):\n  at shop.orders::Orders.place\n  at main\n";
    // A map written for another build of the program is not this artifact's: no places are made up from it.
    let map = std::fs::read_to_string(project.map()).unwrap();
    let artifact = map.lines().nth(1).unwrap().to_string();
    std::fs::write(project.map(), map.replacen(&artifact, "artifact sha256:0000", 1)).unwrap();
    let exec = |project: &Project| {
        let output = Command::new(bin_dir().join(format!("okkama{}", std::env::consts::EXE_SUFFIX)))
            .arg("exec")
            .arg(project.0.join("target/app.spb"))
            .current_dir(&project.0)
            .env_remove("OKKAMA_TRACE")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    assert_eq!(exec(&project), names);
    // No map at all, or a damaged one.
    std::fs::remove_file(project.map()).unwrap();
    assert_eq!(exec(&project), names);
    std::fs::write(project.map(), "okkama-locations 1\nnonsense\n").unwrap();
    assert_eq!(exec(&project), names);
}

/// A `cli/command` app as Bible 23.5 writes it: a wrong argument is one line on the standard error, with the declared
/// spelling it clearly meant when there is one, a hint and status 2, no stack; the app's own failures still get one.
#[test]
fn a_cli_apps_wrong_argument_is_one_line_and_a_hint() {
    let project = Project::new("cli");
    project.write(
        "src/main.ok",
        "module app;\nimport \"cli/command\" take CliCommand, Option, CliFailure;\nimport \"cli/arguments\" take ProcessArguments;\n\
         import \"io/stdout\" take Stdout, Stderr;\n\nenum AppError is Error = (refused(interface is string));\n\n\
         main() is int {\n    let command = CliCommand(name: \"app\", options: [Option(name: \"interface\")]);\n    try {\n        \
         let interface = command.invocation(ProcessArguments().strings()).text(\"interface\") else \"none\";\n        \
         confirm interface != \"down\" else throw AppError.refused(interface);\n        \
         Stdout().writeln(\"interface \" + interface);\n        0;\n    }\n    \
         catch CliFailure.detailed(index, token, message) {\n        \
         Stderr().write(\"app: \" + token + \": \" + message + \"\\nTry 'app --help'.\\n\");\n        2;\n    };\n}\n",
    );
    let run = |arguments: &[&str]| {
        let bin = bin_dir();
        let output = Command::new(bin.join(format!("blade{}", std::env::consts::EXE_SUFFIX)))
            .arg("run")
            .arg("--")
            .args(arguments)
            .current_dir(&project.0)
            .env("BLADE_OKKAMA", bin.join(format!("okkama{}", std::env::consts::EXE_SUFFIX)))
            .env("OKKAMA_STDLIB_DIR", Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std"))
            .env_remove("OKKAMA_TRACE")
            .output()
            .unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        (output.status.code(), text(&output.stdout), text(&output.stderr))
    };
    let usage = |line: &str| (Some(2), String::new(), format!("app: {line}\nTry 'app --help'.\n"));
    assert_eq!(run(&["--interface", "cli"]), (Some(0), "interface cli\n".to_string(), String::new()));
    assert_eq!(run(&["-interface", "cli"]), usage("-interface: unknown short option; did you mean --interface?"));
    // No declared name is near: no suggestion.
    assert_eq!(run(&["--colour", "red"]), usage("--colour: unknown option"));
    // A failure of the app itself is not a usage error: it keeps its source stack.
    let (code, _, stderr) = run(&["--interface", "down"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.starts_with("AppError: AppError.refused(\"down\")\n  --> src/main.ok:12:9\n"), "{stderr}");
    assert!(stderr.contains("Stack trace (most recent call first):\n  at main (src/main.ok:12:9)\n"), "{stderr}");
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
