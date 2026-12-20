//! template2 (#1622) end to end: the generator, generated modules the compiler checks, source maps and the Blade
//! example project, run by tools/std/test_template2.py with the built `okkama` and `blade`.
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin_dir() -> PathBuf {
    let exe = |dir: &Path, name: &str| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if let Some(dir) = std::env::var_os("OKKAMA_TEST_BIN_DIR") {
        return PathBuf::from(dir);
    }
    let me = std::env::current_exe().unwrap();
    me.ancestors().skip(1).find(|dir| exe(dir, "blade").is_file() && exe(dir, "okkama").is_file())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| panic!("no built blade and okkama above {}: build blade-cli and okkama-cli first", me.display()))
}

#[test]
fn template2_generator_and_blog_example() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap();
    assert!(std::fs::read_dir(repo.join("examples/blog-template2/views")).unwrap()
        .flatten().all(|entry| entry.path().extension().is_none_or(|ext| ext != "ok")));
    let okkama = bin_dir().join(format!("okkama{}", std::env::consts::EXE_SUFFIX));
    let output = Command::new("python3")
        .arg(repo.join("tools/std/test_template2.py"))
        .env("OKKAMA", &okkama)
        .env("TEMPLATE2_REQUIRED", "1")
        .current_dir(&repo)
        .output()
        .expect("python3");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

// Network servers run in Linux CI/Docker, never implicitly on the owner's macOS host.
#[cfg(target_os = "linux")]
#[test]
fn feedback_service_form_validation_database_redirect_and_assets() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap();
    let binaries = bin_dir();
    let output = Command::new("python3")
        .arg(repo.join("examples/feedback-service/check.py"))
        .env("OKKAMA", binaries.join("okkama"))
        .env("BLADE", binaries.join("blade"))
        .current_dir(&repo)
        .output()
        .expect("python3");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
