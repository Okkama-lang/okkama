//! ABI-1 libraries built with the system C compiler, without host linker symbols.
#![cfg(unix)]
mod tree;

use std::{path::{Path, PathBuf}, process::{Command, Output}, sync::OnceLock};

fn sample(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/extensions/c").join(name)
}

fn libraries() -> Option<&'static (PathBuf, PathBuf)> {
    static BUILT: OnceLock<Option<(PathBuf, PathBuf)>> = OnceLock::new();
    BUILT.get_or_init(|| {
        match Command::new("cc").arg("--version").output() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // #1205: CI always has a C compiler, so there a missing one is a failure, never a silent pass.
                assert!(std::env::var_os("CI").is_none(), "no cc on PATH in CI: the native extension tests cannot run");
                eprintln!("no cc on PATH: native extension integration tests skipped");
                return None;
            }
            Err(e) => panic!("cannot run cc: {e}"),
            Ok(output) => assert!(output.status.success(), "cc --version failed"),
        }
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("extensions-c-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let build = |name: &str, abi: &str| {
            let path = dir.join(format!("{name}.{}", std::env::consts::DLL_EXTENSION));
            let output = Command::new("cc").args(["-shared", "-fPIC", "-std=c11", "-Wall", "-Wextra", "-Werror"])
                .arg(format!("-DSAMPLE_ABI={abi}"))
                .arg("-I").arg(tree::root().join("okkama-rs/crates/okkama-ext-abi/include"))
                .arg(sample("sample.c")).arg("-o").arg(&path).output().unwrap();
            assert!(output.status.success(), "C sample: {}", String::from_utf8_lossy(&output.stderr));
            path
        };
        Some((build("sample", "1"), build("wrong-abi", "999")))
    }).as_ref()
}

fn error(output: Output) -> String {
    assert!(!output.status.success(), "unexpected success: {}", String::from_utf8_lossy(&output.stdout));
    String::from_utf8(output.stderr).unwrap()
}

fn run(library: &Path, extra: &[&str]) -> Output {
    tree::okkama().args(["run", "--ext"]).arg(library).args(extra).arg(sample("prog.ok")).output().unwrap()
}

/// #1321: the C sample with `okkama_extension_attach` (attach.c), built like the ABI-1 sample, which has none.
fn attach_library() -> Option<&'static PathBuf> {
    static BUILT: OnceLock<Option<PathBuf>> = OnceLock::new();
    BUILT.get_or_init(|| {
        let (built, _) = libraries()?;
        let path = built.with_file_name(format!("attach.{}", std::env::consts::DLL_EXTENSION));
        let output = Command::new("cc").args(["-shared", "-fPIC", "-std=c11", "-Wall", "-Wextra", "-Werror"])
            .arg("-I").arg(tree::root().join("okkama-rs/crates/okkama-ext-abi/include"))
            .arg(sample("attach.c")).arg("-o").arg(&path).output().unwrap();
        assert!(output.status.success(), "C attach sample: {}", String::from_utf8_lossy(&output.stderr));
        Some(path)
    }).as_ref()
}

/// #1321: a library that exports `okkama_extension_attach` is attached once per loaded library, before its
/// natives are bound, with this host's extras (revision {EXTRAS_REVISION}: the header and its entries), on both engines; also
/// when it is named twice and through a symlink. The ABI-1 sample, which has no attach, runs unchanged next to it
/// (and alone in `c_scalars_views_state_and_async_cross_the_shared_library_boundary`).
#[test]
fn a_library_with_attach_receives_the_extras_once() {
    let Some(library) = attach_library() else { return };
    let (sample_library, _) = libraries().unwrap();
    let symlink = library.with_file_name("attach-symlink.so");
    let _ = std::fs::remove_file(&symlink);
    std::os::unix::fs::symlink(library, &symlink).unwrap();
    for interpret in ["0", "1"] {
        for names in [vec![library], vec![library, library, &symlink]] {
            let mut command = tree::okkama();
            command.arg("run").env("SPARROW_CORE_INTERPRET", interpret);
            for name in &names { command.arg("--ext").arg(name); }
            let output = command.arg(sample("attached.ok")).output().unwrap();
            assert!(output.status.success(), "{names:?}: {}", String::from_utf8_lossy(&output.stderr));
            assert_eq!(String::from_utf8(output.stdout).unwrap(), format!("attach calls 1 size {EXTRAS_SIZE} revision {EXTRAS_REVISION}\n"), "{names:?}");
        }
        let output = tree::okkama().args(["run", "--ext"]).arg(sample_library).arg("--ext").arg(library)
            .arg(sample("prog.ok")).env("SPARROW_CORE_INTERPRET", interpret).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8(output.stdout).unwrap(), "46\ntrue\nhello 🐦\n42\nASYNC BIRD\n");
    }
}

/// #1321: a hard link is another canonical path to the same loaded library (the loader opens it twice and gets
/// one handle): the library is still attached once. The devtrace event `extension attach` counts the calls.
/// #1443: and it is one extension, so the run binds it once and succeeds.
#[test]
fn a_hard_link_to_an_attached_library_is_not_attached_again() {
    let Some(library) = attach_library() else { return };
    let hard = library.with_file_name("attach-hard.so");
    let _ = std::fs::remove_file(&hard);
    std::fs::hard_link(library, &hard).unwrap();
    let out = library.with_file_name(format!("attach-dev-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let output = tree::okkama().args(["run", "--ext"]).arg(&hard).arg("--ext").arg(library).arg(sample("attached.ok"))
        .env("OKKAMA_DEV", "runtime").env("OKKAMA_DEV_OUT", &out).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8(output.stdout).unwrap(), format!("attach calls 1 size {EXTRAS_SIZE} revision {EXTRAS_REVISION}\n"));
    let events = std::fs::read_to_string(out.join("events.jsonl")).unwrap();
    assert_eq!(events.matches("\"extension attach\"").count(), 1, "{events}");
    assert!(events.contains(&format!("\"revision\":\"{EXTRAS_REVISION}\"")) && events.contains("attach-hard.so"), "{events}");
}

/// The host's extras table: the 8-byte header and the entries of revisions 1 (#1289, two) and 2 (#1300, five).
const EXTRAS_SIZE: usize = 8 + 7 * size_of::<usize>();
const EXTRAS_REVISION: u32 = 2;

#[test]
fn a_missing_provider_keeps_the_unregistered_native_text() {
    let message = error(tree::okkama().arg("run").arg(sample("prog.ok")).output().unwrap());
    assert!(message.contains("Native symbol \"sample@0::add/2\" is not registered"), "{message}");
}

#[test]
fn c_scalars_views_state_and_async_cross_the_shared_library_boundary() {
    let Some((library, _)) = libraries() else { return };
    for check in ["0", "1", "OFF", "yes"] {
        let output = tree::okkama().args(["run", "--ext"]).arg(library).arg(sample("prog.ok"))
            .env("OKKAMA_EXT_CHECK", check).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8(output.stdout).unwrap(), "46\ntrue\nhello 🐦\n42\nASYNC BIRD\n");
        assert_eq!(String::from_utf8(output.stderr).unwrap(), "sample state dropped\n");
    }
}

#[test]
fn loading_refuses_wrong_abi_and_missing_paths() {
    let Some((_, wrong)) = libraries() else { return };
    let message = error(run(wrong, &[]));
    assert!(message.contains("wrong-abi") && message.contains("ABI"), "{message}");
    let message = error(run(&wrong.with_file_name("missing-extension.so"), &[]));
    assert!(message.contains("missing-extension.so") && message.contains("native extension"), "{message}");
}

#[test]
fn no_native_suppresses_loading_in_either_option_order() {
    let Some((_, wrong)) = libraries() else { return };
    for output in [run(wrong, &["--no-native"]),
        tree::okkama().args(["run", "--no-native", "--ext"]).arg(wrong).arg(sample("prog.ok")).output().unwrap()] {
        let message = error(output);
        assert!(message.contains("Native symbol \"sample@0::add/2\" is not registered"), "{message}");
        assert!(!message.contains("ABI") && !message.contains("constructor ran"), "{message}");
    }
}

#[test]
fn extensions_are_available_to_inline_tests() {
    let Some((library, _)) = libraries() else { return };
    let output = tree::okkama().args(["run", "-t"]).arg("--ext").arg(library).arg(sample("prog.ok")).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("C extension"));
}

#[test]
fn binding_refuses_both_signatures_before_any_callback() {
    let Some((library, _)) = libraries() else { return };
    let source = "module sample; native add(a is int, b is float) is int; main() is int { add(a: 1, b: 2.0); }";
    let path = library.with_file_name("mismatch.ok");
    std::fs::write(&path, source).unwrap();
    let message = error(tree::okkama().args(["run", "--ext"]).arg(library).arg(&path).output().unwrap());
    assert!(message.contains("signature mismatch") && message.contains("(int, float) -> int")
        && message.contains("(int, int) -> int"), "{message}");
    assert!(!message.contains("sample state dropped"));
}

/// A repeated path, a symlink and (#1443) a hard link all reach one library: one extension, bound once, its state
/// dropped once, on both engines. A copy is another library: its symbols clash, and the error names the symbol.
#[test]
fn repeated_and_canonical_paths_share_one_descriptor() {
    let Some((library, _)) = libraries() else { return };
    let alias = library.with_file_name("sample-alias.so");
    let _ = std::fs::remove_file(&alias);
    std::os::unix::fs::symlink(library, &alias).unwrap();
    let hard = library.with_file_name("sample-hard.so");
    let _ = std::fs::remove_file(&hard);
    std::fs::hard_link(library, &hard).unwrap();
    let copy = library.with_file_name("sample-copy.so");
    std::fs::copy(library, &copy).unwrap();
    for interpret in ["0", "1"] {
        for names in [vec![library, library], vec![library, &alias], vec![library, &hard], vec![&hard, &alias, library]] {
            let mut command = tree::okkama();
            command.arg("run").env("SPARROW_CORE_INTERPRET", interpret);
            for name in &names { command.arg("--ext").arg(name); }
            let output = command.arg(sample("prog.ok")).output().unwrap();
            assert!(output.status.success(), "{names:?}: {}", String::from_utf8_lossy(&output.stderr));
            assert_eq!(String::from_utf8(output.stdout).unwrap(), "46\ntrue\nhello 🐦\n42\nASYNC BIRD\n", "{names:?}");
            assert_eq!(String::from_utf8_lossy(&output.stderr).matches("sample state dropped").count(), 1, "{names:?}");
        }
        let message = error(tree::okkama().arg("run").env("SPARROW_CORE_INTERPRET", interpret)
            .arg("--ext").arg(library).arg("--ext").arg(&copy).arg(sample("prog.ok")).output().unwrap());
        assert!(message.contains("duplicate extension symbol sample@0::add/2 in two extensions"), "{message}");
    }
}

#[test]
fn exec_binds_extensions_and_honours_no_native() {
    let Some((library, wrong)) = libraries() else { return };
    let bytecode = library.with_file_name("exec.spb");
    let build = tree::okkama().arg("build").arg(sample("prog.ok")).arg("-o").arg(&bytecode).output().unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let output = tree::okkama().args(["exec", "--ext"]).arg(library).arg(&bytecode).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "46\ntrue\nhello 🐦\n42\nASYNC BIRD\n");
    let message = error(tree::okkama().args(["exec", "--ext"]).arg(wrong).arg("--no-native").arg(&bytecode).output().unwrap());
    assert!(message.contains("is not registered"), "{message}");
}

#[test]
fn repl_keeps_extensions_across_cells_and_reset() {
    use std::io::Write;
    let Some((library, _)) = libraries() else { return };
    let mut child = tree::okkama().args(["repl", "--ext"]).arg(library).current_dir(sample(""))
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped())
        .spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"import \"sample\" take add;\nadd(a: 17, b: 29)\n:reset\nimport \"sample\" take add;\nadd(a: 1, b: 2)\n").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(output.stderr.is_empty(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "46 (int)\n3 (int)\n");
}

#[test]
fn worker_processes_receive_extensions_including_pooled_items_and_tests() {
    let Some((library, _)) = libraries() else { return };
    let path = library.with_file_name("workers.ok");
    std::fs::write(&path, r#"module sample;
        import "parallel/map" take ParallelMapped;
        native add(a is int, b is int) is int;
        object Worker { Worker(); run(value is int) is int { add(a: value, b: 10); } }
        async main() is int {
            let values = await ParallelMapped(origins: [1, 2, 3], action: Worker().run, workers: 1).results();
            confirm values.item(0) == 11 && values.item(1) == 12 && values.item(2) == 13;
            0;
        }
        test "native in test worker" { confirm add(a: 1, b: 2) == 3; }
    "#).unwrap();
    let checked = tree::okkama().arg("check").arg(&path).output().unwrap();
    assert!(checked.status.success(), "{}", String::from_utf8_lossy(&checked.stderr));
    let bytecode = path.with_extension("spb");
    let built = tree::okkama().arg("build").arg(&path).arg("-o").arg(&bytecode).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let embedding = sparrow_core::Embedding {
        limits: sparrow_core::budget::Limits { extension_paths: vec![library.clone()], ..Default::default() },
        ..Default::default()
    };
    let result = sparrow_core::run_embedded(std::fs::read(&bytecode).unwrap(), embedding).unwrap();
    assert_eq!(result.result, Ok(0));
    if !sparrow_core::env_switch::enabled("CI") {
        eprintln!("process worker extension tests run on CI runners only; emulated workers passed");
        return;
    }
    for options in [vec!["run"], vec!["run", "-t", "--workers", "1"]] {
        let output = tree::okkama().args(options).arg("--ext").arg(library).arg(&path).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }
    let message = error(tree::okkama().args(["run", "--no-native", "--ext"]).arg(library).arg(&path).output().unwrap());
    assert!(message.contains("is not registered"), "{message}");
}

#[test]
fn malformed_libraries_report_the_file_and_reason_without_callbacks() {
    let Some((library, _)) = libraries() else { return };
    for (name, tables, descriptor, reason) in [
        ("size", "", "{1, 0, \"bad\", NULL, 0, NULL, 0}", "size"),
        ("null-name", "", "{1, sizeof(okk_extension), NULL, NULL, 0, NULL, 0}", "null string"),
        ("utf8", "", "{1, sizeof(okk_extension), \"\\xff\", NULL, 0, NULL, 0}", "UTF-8"),
        ("symbol", "static const okk_export e[] = {{\"bad\", \"() -> int\", \"\", callback, NULL}};",
            "{1, sizeof(okk_extension), \"bad\", e, 1, NULL, 0}", "invalid extension symbol"),
        ("signature", "static const okk_export e[] = {{\"bad@0::f/0\", \"bad signature\", \"\", callback, NULL}};",
            "{1, sizeof(okk_extension), \"bad\", e, 1, NULL, 0}", "signature"),
        ("async-mismatch", "static const okk_export e[] = {{\"bad@0::f/0\", \"async () -> int\", \"\", callback, NULL}};",
            "{1, sizeof(okk_extension), \"bad\", e, 1, NULL, 0}", "async callback"),
        ("null-async", "static const okk_async a = {NULL, NULL, NULL, NULL}; static const okk_export e[] = {{\"bad@0::f/0\", \"async () -> int\", \"\", NULL, &a}};",
            "{1, sizeof(okk_extension), \"bad\", e, 1, NULL, 0}", "null async callback"),
        ("duplicate", "static const okk_export e[] = {{\"bad@0::f/0\", \"() -> int\", \"\", callback, NULL}, {\"bad@0::f/0\", \"() -> int\", \"\", callback, NULL}};",
            "{1, sizeof(okk_extension), \"bad\", e, 2, NULL, 0}", "duplicate extension symbol"),
        ("state-drop", "static const okk_state_type t[] = {{\"State\", NULL}};",
            "{1, sizeof(okk_extension), \"bad\", NULL, 0, t, 1}", "null state drop"),
        ("state-duplicate", "static const okk_state_type t[] = {{\"State\", drop}, {\"State\", drop}};",
            "{1, sizeof(okk_extension), \"bad\", NULL, 0, t, 2}", "duplicate extension state"),
    ] {
        let source = format!(r#"#include "okkama_ext.h"
#include <stdlib.h>
static uint32_t callback(okk_call *c, const okk_slot *a, okk_slot *out) {{ abort(); }}
static void drop(void *p) {{ abort(); }}
// #1321: a refused descriptor is never attached.
uint32_t okkama_extension_attach(const okk_extras *e) {{ abort(); }}
{tables}
const okk_extension okkama_extension = {descriptor};
"#);
        let file = library.with_file_name(format!("bad-{name}.c"));
        let path = file.with_extension(std::env::consts::DLL_EXTENSION);
        std::fs::write(&file, source).unwrap();
        let output = Command::new("cc").args(["-shared", "-fPIC", "-std=c11"])
            .arg("-I").arg(tree::root().join("okkama-rs/crates/okkama-ext-abi/include"))
            .arg(&file).arg("-o").arg(&path).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let message = error(run(&path, &[]));
        assert!(message.contains(&format!("bad-{name}")) && message.contains(reason), "{name}: {message}");
    }
    // #1321: a valid library whose attach does not return OK is refused, named, before any binding.
    let source = library.with_file_name("attach-refuses.c");
    let path = source.with_extension(std::env::consts::DLL_EXTENSION);
    std::fs::write(&source, r#"#include "okkama_ext.h"
#include <stdlib.h>
static uint32_t callback(okk_call *c, const okk_slot *a, okk_slot *out) { (void)c; (void)a; (void)out; abort(); }
static const okk_export e[] = {{"sample@0::add/2", "(int, int) -> int", "a,b", callback, NULL}};
const okk_extension okkama_extension = {1, sizeof(okk_extension), "refuses", e, 1, NULL, 0};
uint32_t okkama_extension_attach(const okk_extras *extras) { (void)extras; return OKK_UNSUPPORTED; }
"#).unwrap();
    let output = Command::new("cc").args(["-shared", "-fPIC", "-std=c11"])
        .arg("-I").arg(tree::root().join("okkama-rs/crates/okkama-ext-abi/include"))
        .arg(&source).arg("-o").arg(&path).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let message = error(run(&path, &[]));
    assert!(message.contains("attach-refuses") && message.contains("okkama_extension_attach refused the host (status 9)"),
        "{message}");
    let source = library.with_file_name("no-descriptor.c");
    let path = source.with_extension(std::env::consts::DLL_EXTENSION);
    std::fs::write(&source, "const int unrelated = 1;").unwrap();
    let output = Command::new("cc").args(["-shared", "-fPIC"]).arg(&source).arg("-o").arg(&path).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let message = error(run(&path, &[]));
    assert!(message.contains("no-descriptor") && message.contains("okkama_extension"), "{message}");
    let path = library.with_file_name("not-a-library.so");
    std::fs::write(&path, "not a shared library").unwrap();
    let message = error(run(&path, &[]));
    assert!(message.contains("not-a-library.so") && !message.contains("cannot resolve path"), "{message}");
}

#[test]
fn declarations_from_c_compile_as_a_module() {
    let Some((library, _)) = libraries() else { return };
    check_declarations(library, "sample", "native async uppercase(value is string) is string;");
}

fn check_declarations(library: &Path, module: &str, declaration: &str) {
    let output = tree::okkama().args(["ext", "declare"]).arg(library).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let source = String::from_utf8(output.stdout).unwrap();
    assert!(source.starts_with(&format!("module {module};\n")), "{source}");
    assert!(source.contains(declaration), "{source}");
    let file = library.with_file_name(format!("{module}-declarations.ok"));
    std::fs::write(&file, source).unwrap();
    let checked = tree::okkama().arg("check").arg(&file).output().unwrap();
    assert!(checked.status.success(), "{}", String::from_utf8_lossy(&checked.stderr));
    // #1205: the declared module is already formatted.
    let formatted = tree::okkama().args(["fmt", "--check"]).arg(&file).output().unwrap();
    assert!(formatted.status.success(), "not fmt-clean: {}", String::from_utf8_lossy(&formatted.stdout));
}

fn rust_library() -> &'static PathBuf {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let target = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("extensions-rust");
        let manifest = sample("../rust/Cargo.toml");
        // The isolated sample lock must remain a subset of the workspace resolution.
        let identities = |lock: String| lock.split("[[package]]").skip(1)
            .map(|p| p.split("dependencies =").next().unwrap().trim().to_owned())
            .collect::<std::collections::HashSet<_>>();
        let workspace = identities(std::fs::read_to_string(tree::root().join("okkama-rs/Cargo.lock")).unwrap());
        let sample_lock = identities(std::fs::read_to_string(manifest.with_file_name("Cargo.lock")).unwrap());
        for package in sample_lock {
            assert!(package.starts_with("name = \"okkama-ext-sample\"") || workspace.contains(&package),
                "sample dependency is not pinned by the workspace lock: {package}");
        }
        let output = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .args(["build", "--offline", "--locked", "-j", "4", "--manifest-path"])
            .arg(manifest).arg("--target-dir").arg(&target).output().unwrap();
        assert!(output.status.success(), "Rust sample: {}", String::from_utf8_lossy(&output.stderr));
        target.join("debug").join(format!("{}okkama_ext_sample.{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_EXTENSION))
    })
}

/// #1205: a type alias in a native's signature (`type Bytes = Vec<u8>`) fails the extension's build at the type,
/// naming the problem, instead of compiling into a "signature mismatch" at binding. The sample crate is copied with
/// its lock and one aliased native added; the dependencies are the sample's, so the build stays offline.
#[test]
fn a_type_alias_in_a_native_signature_fails_the_build() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("extensions-alias-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let sample_dir = sample("../rust");
    let crates = std::fs::canonicalize(sample_dir.join("../../../..")).unwrap();
    let manifest = std::fs::read_to_string(sample_dir.join("Cargo.toml")).unwrap()
        .replace("../../../../okkama-ext", &crates.join("okkama-ext").display().to_string())
        .replace("../../../../../vendor", &crates.join("../vendor").display().to_string());
    std::fs::write(dir.join("Cargo.toml"), manifest).unwrap();
    std::fs::copy(sample_dir.join("Cargo.lock"), dir.join("Cargo.lock")).unwrap();
    let library = std::fs::read_to_string(sample_dir.join("src/lib.rs")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), format!("{library}\npub type Bytes = Vec<u8>;\n#[native] fn aliased(value: Bytes) -> i64 {{ value.len() as i64 }}\n")).unwrap();
    let output = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args(["check", "--offline", "--locked", "-j", "4", "--manifest-path"])
        .arg(dir.join("Cargo.toml")).arg("--target-dir").arg(PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("extensions-rust"))
        .output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "an aliased native compiled");
    assert!(stderr.contains("`Vec<u8>` is neither an ABI value type nor a state of this extension"), "{stderr}");
    assert!(stderr.contains("a type alias is not resolved"), "{stderr}");
}

#[test]
fn declarations_from_rust_compile_as_a_module() {
    check_declarations(rust_library(), "rust_sample", "native async shared(image is Image, suffix is @byte) is string;");
}

fn rust_program(name: &str, body: &str) -> PathBuf {
    let library = rust_library();
    let declarations = tree::okkama().args(["ext", "declare"]).arg(library).output().unwrap();
    assert!(declarations.status.success(), "{}", String::from_utf8_lossy(&declarations.stderr));
    let file = library.with_file_name(format!("{name}.ok"));
    let declarations = String::from_utf8(declarations.stdout).unwrap()
        .replacen("module rust_sample;", "module rust_sample;\nimport \"io/stdout\" take Stdout;\nimport \"async/scope\" take FutureGroup;", 1);
    let source = format!("{declarations}\n{body}");
    std::fs::write(&file, source).unwrap();
    file
}

#[test]
fn rust_values_states_failure_and_blocking_jobs_roundtrip() {
    let path = rust_program("roundtrip", r#"
async main() is int {
    Stdout().writeln(add(a: 17, b: 29));
    confirm negate(value: false);
    confirm floating(value: 1.25) == 2.5;
    confirm byte_copy(value: byte(255)) == byte(255);
    confirm character(value: '🐦') == '🐦';
    Stdout().writeln(text_copy(value: "hello 🐦"));
    confirm bytes_copy(value: [byte(0), byte(128), byte(255)]) == [byte(0), byte(128), byte(255)];
    confirm bytes_owned(value: [byte(255)]) == [byte(255)];
    confirm integers(value: [1, -2, 9223372036854775807]) == [1, -2, 9223372036854775807];
    confirm integers(value: []) == [];
    confirm dictionary(value: ["b": 2, "a": 1]) == ["a": 1, "b": 2];
    confirm maybe(value: Maybe.some("bird")) == Maybe.some("bird");
    confirm maybe(value: Maybe<string>.none) == Maybe<string>.none;
    confirm big(value: 9223372036854775808) == 9223372036854775809;
    confirm big(value: -18446744073709551616) == -18446744073709551615;
    confirm big(value: -1) == 0;
    confirm text_copy(value: "") == "";
    confirm bytes_copy(value: []) == [];
    confirm dictionary(value: [:]) == [:];
    confirm nested(value: [["k": Maybe.some(42)], ["n": Maybe<int>.none]]) == [["k": Maybe.some(42)], ["n": Maybe<int>.none]];
    let caught = try { failure(); 0; } catch e is NativeFailure {
        confirm e.code() == "sample_failure";
        confirm e.domain() == "rust_sample";
        confirm e.operation() == "rust_sample@0::failure/0";
        confirm e.message() == "Rust failure";
        1;
    };
    confirm caught == 1;
    let counter = create(value: 41);
    confirm read(counter: counter) == 41;
    confirm increment(counter: counter) == 42;
    release(counter: counter);
    Stdout().writeln(drops());
    confirm await borrowed(value: "borrowed text") == "borrowed text";
    Stdout().writeln(await uppercase(value: "async bird"));
    Stdout().writeln(await shared(image: image(value: "shared bird"), suffix: [byte(0), byte(255)]));
    0;
}
"#);
    for checked in ["0", "1"] {
        let output = tree::okkama().args(["run", "--ext"]).arg(rust_library()).arg(&path)
            .env("OKKAMA_EXT_CHECK", checked).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8_lossy(&output.stdout), "46\nhello 🐦\n1\nASYNC BIRD\nSHARED BIRD:2\n");
    }
}

/// #1936: a map the callback builds of `NONE` alone has the type its declared result gives it, whatever other `Maybe`
/// the program passed to an extension before.
#[test]
fn a_collection_of_nothing_has_the_type_of_the_result() {
    let maybe = "confirm maybe(value: Maybe.some(\"bird\")) == Maybe.some(\"bird\");";
    let nested = "confirm nested(value: [[\"k\": Maybe.some(42)], [\"n\": Maybe<int>.none]]) == [[\"k\": Maybe.some(42)], [\"n\": Maybe<int>.none]];";
    for (name, first, second) in [("nothing-after", maybe, nested), ("nothing-before", nested, maybe)] {
        let path = rust_program(name, &format!("main() is int {{\n{first}\n{second}\n0;\n}}\n"));
        for checked in ["0", "1"] {
            let output = tree::okkama().args(["run", "--ext"]).arg(rust_library()).arg(&path)
                .env("OKKAMA_EXT_CHECK", checked).output().unwrap();
            assert!(output.status.success(), "{name}: {}", String::from_utf8_lossy(&output.stderr));
        }
    }
}

/// #1321: an extension built with the SDK sees this host's extras (revision 2) in a sync call
/// and in a blocking job, on both engines, plain and checked.
#[test]
fn rust_extensions_see_the_hosts_extras() {
    let path = rust_program("extras", r#"
async main() is int {
    Stdout().writeln(host_extras());
    Stdout().writeln(await host_extras_blocking());
    0;
}
"#);
    for (interpret, checked) in [("0", "0"), ("0", "1"), ("1", "0")] {
        let output = tree::okkama().args(["run", "--ext"]).arg(rust_library()).arg(&path)
            .env("SPARROW_CORE_INTERPRET", interpret).env("OKKAMA_EXT_CHECK", checked).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8_lossy(&output.stdout), format!("extras revision {EXTRAS_REVISION} size {EXTRAS_SIZE}\n").repeat(2));
    }
}

/// #1289, the memcached case: a blocking call frozen in a socket read is released by `future.cancel()` and by
/// `Within(300 ms)`. On this host the host tells the call and the extension starts no watcher thread; with the
/// notification off (`OKKAMA_EXT_CANCEL_WATCH=0`, the host table without it, as on an older host) the SDK's one
/// watcher thread does. Both engines. Thread and registration counts are the proof; the wall time is a sanity bound.
#[test]
fn rust_a_frozen_call_is_released_by_cancel_and_within_with_or_without_the_hosts_notification() {
    let declarations = tree::okkama().args(["ext", "declare"]).arg(rust_library()).output().unwrap();
    assert!(declarations.status.success(), "{}", String::from_utf8_lossy(&declarations.stderr));
    let path = rust_library().with_file_name("frozen.ok");
    std::fs::write(&path, String::from_utf8(declarations.stdout).unwrap().replacen("module rust_sample;", r#"module rust_sample;
import "io/stdout" take Stdout;
import "time/clock" take SystemClock;
import "time/duration" take Duration;
import "async/timeout" take Within, TimedOut;"#, 1) + r#"
object Frozen { Frozen(); async read() is int { await frozen(); } }
async main() is int {
    let pending = spawn Frozen().read();
    await SystemClock().wait(Duration(seconds: rat(1, 10)));
    pending.cancel();
    let cancelled = try { await pending; "answered"; } catch e is Cancelled { "cancelled"; };
    Stdout().writeln(cancelled);
    let bounded = try {
        await Within(origin: frozen(), limit: Duration(seconds: rat(3, 10)), clock: SystemClock()).outcome();
        "answered";
    } catch e is TimedOut { "timed out"; };
    Stdout().writeln(bounded);
    Stdout().writeln(watcher_threads());
    Stdout().writeln(host_watches());
    0;
}
"#).unwrap();
    for interpret in ["0", "1"] {
        for (notify, expected) in [("1", "cancelled\ntimed out\n0\n2\n"), ("0", "cancelled\ntimed out\n1\n0\n")] {
            let start = std::time::Instant::now();
            let output = tree::okkama().args(["run", "--ext"]).arg(rust_library()).arg(&path)
                .env("SPARROW_CORE_INTERPRET", interpret).env("OKKAMA_EXT_CANCEL_WATCH", notify).output().unwrap();
            let elapsed = start.elapsed();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "interpret {interpret}, notify {notify}");
            assert!(elapsed < std::time::Duration::from_secs(10), "{elapsed:?}");
        }
    }
}

/// #1289: a run interrupted by `--timeout` while a call is frozen ends only when the call is told: the host's
/// ticker tells it (one ticker thread, devtrace `extension cancel ticker`), or, with the notification off, the SDK's
/// watcher (no ticker). Both engines.
#[test]
fn rust_a_frozen_call_is_released_by_a_run_timeout() {
    let path = rust_program("frozen-timeout", "async main() is int { await frozen(); }");
    for interpret in ["0", "1"] {
        for (notify, tickers) in [("1", 1), ("0", 0)] {
            let out = rust_library().with_file_name(format!("frozen-timeout-dev-{interpret}{notify}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&out);
            let start = std::time::Instant::now();
            let output = tree::okkama().args(["run", "--timeout", "0.3", "--ext"]).arg(rust_library()).arg(&path)
                .env("SPARROW_CORE_INTERPRET", interpret).env("OKKAMA_EXT_CANCEL_WATCH", notify)
                .env("OKKAMA_DEV", "runtime").env("OKKAMA_DEV_OUT", &out).output().unwrap();
            let elapsed = start.elapsed();
            assert!(!output.status.success(), "the run is interrupted");
            assert!(elapsed < std::time::Duration::from_secs(10), "{elapsed:?}");
            let events = std::fs::read_to_string(out.join("events.jsonl")).unwrap_or_default();
            assert_eq!(events.matches("\"extension cancel ticker\"").count(), tickers, "interpret {interpret}, notify {notify}: {events}");
        }
    }
}

/// #1300, okkama-image style, both engines: a 68 MiB result and the same value as an argument. With the new types
/// (`HostBytes`, `HeldBytes`) nothing is copied on the VM thread (devtrace counters `extension byte copies on the VM
/// thread` and `extension bytes copied on the VM thread`: absent); with the old ones (`Vec<u8>`, `&[u8]`) both cross
/// by copy, 68 MiB each. With `OKKAMA_EXT_BYTES_VIEW=0` (as on an older
/// host) and in checked mode the new types copy and still give the same values.
#[test]
fn rust_large_bytes_cross_without_a_copy_with_the_new_types() {
    const LEN: u64 = 68 << 20;
    let new = rust_program("bytes-new", &format!(r#"
async main() is int {{
    let picture = await pixels_block(len: {LEN});
    confirm pixels_check(value: picture);
    Stdout().writeln(await probe_view(value: picture));
    0;
}}
"#));
    let old = rust_program("bytes-old", &format!(r#"
async main() is int {{
    let picture = await pixels_vec(len: {LEN});
    confirm pixels_check(value: picture);
    Stdout().writeln(await probe_copy(value: picture));
    0;
}}
"#));
    let copied = |path: &Path, env: &[(&str, &str)]| -> (String, u64, u64) {
        let out = rust_library().with_file_name(format!("bytes-dev-{}-{}", std::process::id(),
            path.file_stem().unwrap().to_string_lossy().into_owned() + &env.iter().map(|(k, v)| format!("-{k}{v}")).collect::<String>()));
        let _ = std::fs::remove_dir_all(&out);
        let mut command = tree::okkama();
        command.args(["run", "--ext"]).arg(rust_library()).arg(path).env("OKKAMA_DEV", "runtime").env("OKKAMA_DEV_OUT", &out);
        for (key, value) in env { command.env(key, value); }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{env:?}: {}", String::from_utf8_lossy(&output.stderr));
        let counters = std::fs::read_to_string(out.join("counters.json")).unwrap();
        let counter = |name: &str| counters.split(&format!("\"runtime.{name}\":")).nth(1)
            .map(|rest| rest.split([',', '}']).next().unwrap().trim().parse::<u64>().unwrap()).unwrap_or(0);
        let counter = (counter("extension byte copies on the VM thread"), counter("extension bytes copied on the VM thread"));
        (String::from_utf8(output.stdout).unwrap(), counter.0, counter.1)
    };
    for interpret in ["0", "1"] {
        let engine = [("SPARROW_CORE_INTERPRET", interpret)];
        assert_eq!(copied(&new, &engine), ("1000\n".into(), 0, 0), "new types, interpret {interpret}");
        assert_eq!(copied(&old, &engine), ("0\n".into(), 2, 2 * LEN), "old types, interpret {interpret}");
        let off = [("SPARROW_CORE_INTERPRET", interpret), ("OKKAMA_EXT_BYTES_VIEW", "0")];
        assert_eq!(copied(&new, &off), ("0\n".into(), 2, 2 * LEN), "new types, entries off, interpret {interpret}");
        let checked = [("SPARROW_CORE_INTERPRET", interpret), ("OKKAMA_EXT_CHECK", "1")];
        // Checked mode copies every view: the sync check's, and the argument twice (the host's checked copy, then
        // the job's). The result block is adopted as usual.
        assert_eq!(copied(&new, &checked), ("0\n".into(), 3, 3 * LEN), "new types, checked, interpret {interpret}");
    }
}

#[test]
fn rust_faults_and_failures_do_not_cross_the_abi() {
    for (name, expression, expected) in [
        ("failure", "failure()", "sample_failure"),
        ("fail_async", "await fail_async()", "async_failure"),
        ("panic_sync", "panic_sync()", "status 2"),
        ("panic_async", "await panic_async()", "status 2"),
        ("not_finite", "not_finite()", "not_finite"),
        ("range", "add(a: 9223372036854775808, b: 1)", "out_of_range"),
        ("closed", "let c = create(value: 1); release(counter: c); read(counter: c)", "already_closed"),
        ("alias", "let c = create(value: 1); alias(a: c, b: c)", "state_borrowed"),
    ] {
        let path = rust_program(name, &format!("async main() is int {{ {expression}; 0; }}"));
        let message = error(tree::okkama().args(["run", "--ext"]).arg(rust_library()).arg(path).output().unwrap());
        assert!(message.contains(expected), "{name}: {message}");
    }
}

#[test]
fn extension_command_help_and_usage_errors() {
    for args in [vec!["help", "ext"], vec!["ext", "--help"], vec!["ext", "declare", "--help"]] {
        let output = tree::okkama().args(args).output().unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("okkama ext declare LIB"));
    }
    for args in [vec!["ext"], vec!["ext", "declare"], vec!["ext", "unknown"], vec!["ext", "declare", "a", "b"]] {
        assert!(error(tree::okkama().args(args).output().unwrap()).contains("expected `okkama ext declare LIB`"));
    }
}

#[test]
fn rust_shared_release_drops_once_after_the_blocking_job() {
    let path = rust_program("shared-release", r#"
object ImageOwner {
    has state is Image;
    ImageOwner(:state);
    destroy { close(image: state); }
}
async main() is int {
    let state = image(value: "still alive");
    let job = held_image(image: state);
    let group is FutureGroup<string> = FutureGroup();
    group.start(job);
    { let owner = ImageOwner(state: state); }
    confirm image_drops() == 0;
    finish_job();
    confirm await job == "still alive";
    await group.wait();
    confirm image_drops() == 1;
    let closed = try { close(image: state); false; } catch e is NativeFailure {
        confirm e.code() == "already_closed";
        true;
    };
    confirm closed;
    confirm image_drops() == 1;
    0;
}
"#);
    for checked in ["0", "1"] {
        let output = tree::okkama().args(["run", "--ext"]).arg(rust_library()).arg(&path)
            .env("OKKAMA_EXT_CHECK", checked).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }
}
