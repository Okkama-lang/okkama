//! #1481: a `CancellationToken` constructed directly is a token nothing can
//! request, not a runtime failure. `requested()` is false, `check()` does
//! nothing, and `wait()` waits until its Future is cancelled.
#[path = "sparrow_support/mod.rs"]
mod support;
use okkama_compiler::{SourceFile, ir, lowering, syntax};
use std::path::PathBuf;

struct Stdlib(PathBuf);
impl lowering::ModuleLoader for Stdlib {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<lowering::LoadedModule>, String> {
        let file = self.0.join(format!("{path}.ok"));
        if !file.is_file() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&file).map_err(|error| error.to_string())?;
        let id = file.to_string_lossy().into_owned();
        let source = SourceFile::new(id.clone(), text).unwrap();
        let program = syntax::parse(&source, &syntax::ParseOptions::default()).unwrap();
        Ok(Some(lowering::LoadedModule { id, source, program: syntax::prune::strip_test_items(program) }))
    }
}

fn run(body: &str) -> support::Ending {
    let text = format!(
        r#"
        module app v1.0.0;
        import "async/cancellation" take Cancellation, CancellationToken, Cancelling;
        async main() is int {{
            {body}
        }}
    "#
    );
    let source = SourceFile::new("cancellation-token.ok", text).unwrap();
    let program = syntax::parse(&source, &syntax::ParseOptions::default()).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../std");
    let module = lowering::lower_linked(&program, source.name(), &mut Stdlib(root)).unwrap();
    ir::verify(&module).unwrap();
    support::sparrow(&module)
}

#[test]
fn a_direct_token_is_never_requested() {
    let ending = run(r#"
        let token = CancellationToken();
        token.check();
        let other = Cancellation();
        other.cancel();
        token.check();
        if token.requested() { 1; } else { 0; }
    "#);
    assert_eq!(ending, support::Ending::Value(0));
}

#[test]
fn a_direct_token_through_the_role_is_never_requested() {
    let ending = run(r#"
        let view is Cancelling = CancellationToken();
        view.check();
        if view.requested() { 1; } else { 0; }
    "#);
    assert_eq!(ending, support::Ending::Value(0));
}

#[test]
fn a_direct_token_waits_until_its_wait_is_cancelled() {
    let ending = run(r#"
        let token = CancellationToken();
        let wait is async () is Cancelling = token.wait;
        let waiting = spawn wait();
        waiting.cancel();
        try { await waiting; 1; } catch e is Cancelled { if token.requested() { 2; } else { 0; } };
    "#);
    assert_eq!(ending, support::Ending::Value(0));
}
