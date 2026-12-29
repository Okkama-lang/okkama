//! Template calls are checked through the real generated registry and imports.
use std::path::{Path, PathBuf};
use std::process::Command;
use okkama_compiler::{SourceFile, commands, lowering::{LoadedModule, ModuleLoader}};

struct Project(PathBuf);
impl Drop for Project {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}
impl Project {
    fn new(name: &str) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("template2-diagnostic-{}-{name}", std::process::id()));
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/template2-keyed");
        for file in ["blade.toml", "views/auth/login.tok", "views/feedback/thanks.tok", "views/about2.tok", "views/about.tok"] {
            let dest = root.join(file);
            std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
            std::fs::copy(fixture.join(file), dest).unwrap();
        }
        let bin = std::env::var_os("OKKAMA_TEST_BIN_DIR").map(PathBuf::from).unwrap_or_else(|| {
            std::env::current_exe().unwrap().ancestors().find(|p| p.join("blade").is_file()).unwrap().to_path_buf()
        });
        let output = Command::new(bin.join("blade")).arg("generate").current_dir(&root)
            .env("BLADE_OKKAMA", bin.join("okkama"))
            .env("OKKAMA_STDLIB_DIR", Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std"))
            .output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        Self(root)
    }
}
struct Loader { root: PathBuf, tests: bool }
impl Loader {
    fn file(&self, path: &str) -> Option<PathBuf> {
        [self.root.clone(), self.root.join("target/generated"), Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std")]
            .into_iter().map(|p| p.join(format!("{path}.ok"))).find(|p| p.is_file())
    }
}
impl ModuleLoader for Loader {
    fn load(&mut self, path: &str, _: &str) -> Result<Option<LoadedModule>, String> {
        self.file(path).map(|file| {
            let name = file.to_string_lossy().into_owned();
            commands::module(name.clone(), name, std::fs::read_to_string(file).unwrap(), self.tests)
        }).transpose()
    }
    fn resolve(&mut self, path: &str, _: &str) -> Result<Option<String>, String> {
        Ok(self.file(path).map(|p| p.to_string_lossy().into_owned()))
    }
}
fn refusal(name: &str, call: &str, marked: &str, message: &str) {
    let project = Project::new(name);
    let prefix = "module main;\nimport \"template2\" take Template2;\nobject Request { Request(); path() is string { \"auth/login\"; } }\nmain() is int { let t = Template2(); let email = \"e\"; let password = \"secret\"; let title = \"t\"; let page = \"about\"; let request = Request();\n    ";
    let text = format!("{prefix}{call};\n    0;\n}}\n");
    let source = SourceFile::new("main.ok", text).unwrap();
    let report = commands::check(&[source], false, &mut |tests| Loader { root: project.0.clone(), tests });
    let found = report.findings.iter().find(|f| f.message.contains(message)).unwrap_or_else(|| panic!("{report:?}"));
    if name == "missing_both" {
        for parameter in ["email", "password"] {
            assert!(report.findings.iter().any(|f| f.message.contains(&format!("Missing required argument \"{parameter}\""))), "{report:?}");
        }
    }
    if call.contains("feedback/thanks") {
        assert!(report.findings.iter().all(|f| !f.message.contains("about2")), "{report:?}");
    }
    let start = prefix.len() + call.rfind(marked).unwrap();
    assert_eq!(found.span, Some(okkama_compiler::source::Span::new(start as u32, (start + marked.len()) as u32)), "{report:?}");
}

#[test]
fn unknown_key() { refusal("unknown_key", r#"t.render(=> "auth/logn", :email, :password)"#, r#""auth/logn""#, r#"Template2.render has no key "auth/logn". Did you mean "auth/login"?"#); }

#[test]
fn missing_both() { refusal("missing_both", r#"t.render(=> "auth/login")"#, r#"render"#, r#"password"#); }

#[test]
fn missing_password() { refusal("missing_password", r#"t.render(=> "auth/login", :email)"#, r#"render"#, r#"password"#); }

#[test]
fn extra_argument() { refusal("extra_argument", r#"t.render(=> "about", :title)"#, r#"title"#, r#"title"#); }

#[test]
fn wrong_name_no_fallback() { refusal("wrong_name_no_fallback", r#"t.render(=> "feedback/thanks", :title)"#, r#"title"#, r#"Unknown argument"#); }

#[test]
fn wrong_type() { refusal("wrong_type", r#"t.render(=> "feedback/thanks", name: 42)"#, r#"42"#, r#"int"#); }

#[test]
fn duplicate_name() { refusal("duplicate_name", r#"t.render(=> "auth/login", :email, :email)"#, r#"email"#, r#"Duplicate argument"#); }

#[test]
fn positional_after_named() {
    refusal("positional_after_named", r#"t.render(=> "auth/login", :email, password)"#, "password", "Positional argument after a named argument");
}

#[test]
fn missing_arrow() { refusal("missing_arrow", r#"t.render("auth/login", :email, :password)"#, r#"render"#, r#"add `=>`"#); }

#[test]
fn variable_key() { refusal("variable_key", r#"t.render(=> page)"#, r#"page"#, r#"literal"#); }

#[test]
fn call_key() { refusal("call_key", r#"t.render(=> request.path())"#, r#"request.path()"#, r#"literal"#); }

#[test]
fn wrong_key_type() { refusal("wrong_key_type", r#"t.render(=> 42)"#, r#"42"#, r#"key"#); }

#[test]
fn empty_key() { refusal("empty_key", r#"t.render(=>)"#, r#")"#, r#"Expect expression."#); }

#[test]
fn late_arrow() { refusal("late_arrow", r#"t.render(:email, => "about")"#, r#"=>"#, r#"Expect expression."#); }

#[test]
fn repeated_arrow() { refusal("repeated_arrow", r#"t.render(=> "about", => "about")"#, r#"=>"#, r#"Expect expression."#); }
