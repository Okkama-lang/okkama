//! Backend generation verifies IR and emits deterministic SPB bytes.

use okkama_compiler::codegen::{self, Backend, CodegenError, Options};
use okkama_compiler::ir::{self, InstKind, TermKind, ValueId};
use okkama_compiler::lowering::lower_program;
use okkama_compiler::syntax::{self, ParseOptions};
use okkama_compiler::SourceFile;

fn module(source: &str) -> ir::Module {
    let source = SourceFile::new("test.ok", source).unwrap();
    let ast = syntax::parse(&source, &ParseOptions::default()).unwrap();
    lower_program(&ast).unwrap()
}

fn generate(module: &ir::Module) -> Result<Vec<u8>, CodegenError> {
    codegen::generate(
        module,
        Backend::Sparrow,
        &Options {
            artifact_name: "Arithmetic".to_string(),
        },
    )
    .map(|artifact| artifact.main().to_vec())
}

/// `1 + 1` as lowered, before the passes fold it (the tests edit its instructions).
fn addition() -> ir::Module {
    okkama_compiler::lowering::with_passes("none", || module("module app v1.0.0; main() is int { 1 + 1; }"))
}

#[test]
fn generates_deterministic_sparrow_bytecode() {
    let module = addition();
    let bytes = generate(&module).unwrap();
    okkama_sparrow::decode(&bytes).expect("valid SPB");
    assert_eq!(bytes, generate(&module).unwrap());
}

/// Locals of several types next to an action whose nested actions use two of
/// them, the later declared first, one through a third level (#1077).
const NESTED_CAPTURES: &str = "module app v1.0.0;
main() is int {
    let text = \"a\";
    let flag = true;
    let count = 2;
    let rate = 1.5;
    let nested = (a is int) is int {
        let inner = (b is int) is int {
            let deepest = () is int { count + a; };
            deepest() + b + text.length();
        };
        inner(1);
    };
    if flag && rate > 1.0 { nested(2); } else { 0; }
}";

#[test]
fn nested_anonymous_actions_generate_the_same_bytes_every_build() {
    let first = generate(&module(NESTED_CAPTURES)).unwrap();
    for _ in 0..8 {
        assert!(first == generate(&module(NESTED_CAPTURES)).unwrap(), "two builds of one source differ");
    }
}

#[test]
fn an_anonymous_action_captures_only_what_it_uses_in_the_order_of_first_use() {
    let module = module(NESTED_CAPTURES);
    let main = module.functions.iter().find(|function| function.symbol == "main").expect("main is lowered");
    let captured: Vec<Vec<ir::Type>> = main
        .blocks
        .iter()
        .flat_map(|block| &block.insts)
        .filter_map(|inst| match &inst.kind {
            InstKind::FnClosure { captures, .. } => {
                Some(captures.iter().map(|value| main.values[value.0].clone()).collect())
            }
            _ => None,
        })
        .collect();
    // `nested` names neither `flag` nor `rate`; it captures `count` (for
    // `deepest`) and `text` (for `inner`), in the order of first use.
    assert_eq!(captured, vec![vec![ir::Type::Int, ir::Type::Str]]);
}

#[test]
fn invalid_ir_is_rejected_before_serialization() {
    let mut module = addition();
    let block = &mut module.functions[0].blocks[0];
    block.insts[2].kind = InstKind::IntBinary {
        op: ir::IntBinaryOp::Add,
        left: ValueId(0),
        right: ValueId(2),
    };
    let error = generate(&module).unwrap_err().to_string();
    assert!(error.contains("invalid IR"), "{error}");
    assert!(error.contains("%2 is used in ^b0"), "{error}");

    let mut module = addition();
    module.functions[0].blocks[0].term.kind = TermKind::Ret(Some(ValueId(99)));
    let error = generate(&module).unwrap_err().to_string();
    assert!(
        error.contains("%99 is not a value of this function"),
        "{error}"
    );
}

#[test]
fn unresolved_imports_are_rejected_before_serialization() {
    let imported = module("module app v1.0.0; import \"missing\"; main() is int { 1; }");
    assert!(generate(&imported).unwrap_err().to_string().contains("imports must be resolved"));
}

/// Modules from memory by import path, named `/lib/PATH.ok`.
struct Memory(Vec<(&'static str, &'static str)>);

impl okkama_compiler::lowering::ModuleLoader for Memory {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<okkama_compiler::lowering::LoadedModule>, String> {
        let Some((_, text)) = self.0.iter().find(|(name, _)| *name == path) else {
            return Ok(None);
        };
        let source = SourceFile::new(format!("/lib/{path}.ok"), *text).unwrap();
        let program = syntax::parse(&source, &ParseOptions::default()).map_err(|_| format!("syntax error in {path}"))?;
        Ok(Some(okkama_compiler::lowering::LoadedModule { id: source.name().to_string(), program, source }))
    }

    fn resolve(&mut self, path: &str, _importer: &str) -> Result<Option<String>, String> {
        Ok(self.0.iter().any(|(name, _)| *name == path).then(|| format!("/lib/{path}.ok")))
    }
}

/// #1402: the SPB names every `...` site of the program, the imported module's first, though lowering keeps no
/// code of an action nothing calls, imported or not (#1933); a kept stub is a panic with the site's text.
#[test]
fn every_stub_site_survives_into_the_artifact() {
    let shop = "module shop v1.0.0;\nobject Shop {\n    Shop();\n    book() is void {\n        ...\n    }\n    \
                price(known is bool) is int {\n        if known {\n            return 10;\n        }\n        ...;\n    }\n}\n";
    let root = "module app v1.0.0;\nimport \"shop\" take Shop;\nobject Unused {\n    Unused();\n    never() is string {\n        \
                ...\n    }\n}\nmain() is int {\n    Shop().price(true);\n}\n";
    let source = SourceFile::new("/app/main.ok", root).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
    let files = [okkama_compiler::lowering::RootFile { program: &program, source: &source }];
    let (module, _) = okkama_compiler::lowering::lower_linked_files(&files, &mut Memory(vec![("shop", shop)])).unwrap();
    let spb = okkama_sparrow::decode(&generate(&module).unwrap()).unwrap();
    let site = |file: &str, line| okkama_sparrow::Unimplemented { file: file.to_string(), line };
    assert_eq!(spb.unimplemented, [site("/lib/shop.ok", 5), site("/lib/shop.ok", 11), site("/app/main.ok", 6)]);
    let symbols: Vec<&str> = spb.functions.iter().map(|function| function.symbol.as_str()).collect();
    // `book` and `never` are not called: no function of them is left, only their sites.
    assert!(!symbols.iter().any(|symbol| symbol.contains("book") || symbol.contains("never")), "{symbols:?}");
    let mut panics: Vec<String> = spb
        .functions
        .iter()
        .flat_map(|function| &function.code)
        .filter_map(|instruction| match instruction {
            okkama_sparrow::Instruction::Const { value: okkama_sparrow::Constant::Str(text), .. }
                if text.starts_with("unimplemented") => Some(text.clone()),
            _ => None,
        })
        .collect();
    panics.sort();
    assert_eq!(panics, ["unimplemented at \"/lib/shop.ok\" line 11"]);
}

// #1571: exercise the backend without running an Okkama binary.
#[test]
fn reduce_postfix_sparrow_codegen() {
    for expr in ["[+] [1, 2, 3] else 0", "[*] (1..6) else 1", "if [<] [1, 3, 2] { 1; } else { 0; }"] {
        let ir = module(&format!("module app v1.0.0; main() is int {{ {expr}; }}"));
        let bytes = generate(&ir).unwrap();
        okkama_sparrow::decode(&bytes).expect("valid SPB");
    }
}
