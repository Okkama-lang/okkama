//! The build for a debugger (#1863): where it can stop, and what else it keeps.
mod tree;

use okkama_compiler::codegen::sparrow;
use okkama_compiler::ir::{self, InstKind};
use okkama_compiler::lowering::{LoadedModule, ModuleLoader};
use okkama_compiler::{SourceFile, commands};
use std::collections::BTreeMap;
use std::path::Path;

struct Stdlib {
    tests: bool,
}

impl ModuleLoader for Stdlib {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<LoadedModule>, String> {
        let file = tree::std_dir().join(format!("{path}.ok"));
        let Ok(text) = std::fs::read_to_string(&file) else { return Ok(None) };
        let name = file.to_string_lossy().into_owned();
        commands::module(name.clone(), name, text, self.tests).map(Some)
    }
}

fn source(name: &str) -> SourceFile {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/debugger").join(name);
    SourceFile::new(name, std::fs::read_to_string(path).unwrap()).unwrap()
}

fn module(name: &str, tests: bool) -> ir::Module {
    let sources = [source(name)];
    let (module, _) = commands::lower_debug(&sources, tests, &mut |tests| Stdlib { tests }).unwrap_or_else(|report| panic!("{}", report.text));
    module
}

/// The points of the program's own file by line: how many collection actions each is inside. A point of a generic
/// object is counted once, however many types it is made for.
fn points(module: &ir::Module) -> BTreeMap<u32, Vec<u32>> {
    let mut found = BTreeMap::new();
    for (index, function) in module.functions.iter().enumerate() {
        let func = ir::FuncId(index);
        if !module.in_root(func) {
            continue;
        }
        for point in function.points() {
            let at = module.source_of(func).unwrap().location(point.span.start);
            found.insert((at.line, at.column), point.inlined);
        }
    }
    let mut lines: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for ((line, _), inlined) in found {
        lines.entry(line).or_default().push(inlined);
    }
    lines
}

#[test]
fn a_debugger_can_stop_at_each_statement_and_nowhere_else() {
    let mut expected = BTreeMap::new();
    for (index, line) in source("points.ok").text().lines().enumerate() {
        if let Some((code, mark)) = line.rsplit_once(" // .")
            && !code.starts_with("//")
        {
            let places = mark.split('.').map(|inlined| if inlined.is_empty() { 0 } else { inlined.parse().unwrap() }).collect::<Vec<u32>>();
            expected.insert(index as u32 + 1, places);
        }
    }
    let found = points(&module("points.ok", false));
    let text = source("points.ok").text().to_string();
    let lines: Vec<&str> = text.lines().collect();
    let differ: Vec<String> = (1..=lines.len() as u32).filter(|line| found.get(line) != expected.get(line))
        .map(|line| format!("{line}: {} -> {:?}", lines[line as usize - 1], found.get(&line)))
        .collect();
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// An instruction for each point, and a register for each value: a variable stays after its last use.
#[test]
fn the_code_has_an_instruction_for_each_point_and_a_register_for_each_value() {
    for name in ["points.ok", "flow.ok", "calls.ok"] {
        let module = module(name, false);
        let program = sparrow::generate(&module).unwrap();
        for (function, code) in module.functions.iter().zip(&program.functions) {
            if function.blocks.is_empty() {
                continue;
            }
            assert_eq!(code.registers.len(), function.values.len() + 1, "{}", function.symbol);
            let mut pcs = Vec::new();
            for point in function.points() {
                assert_eq!(function.span_at(point.pc), Some(point.span), "{}", function.symbol);
                assert!(matches!(&code.code[point.pc as usize], okkama_sparrow::Instruction::Const { dst, .. } if dst.0.0 as usize == function.values.len()),
                    "{}: {:?}", function.symbol, code.code[point.pc as usize]);
                pcs.push(point.pc);
            }
            assert!(pcs.is_sorted_by(|a, b| a < b), "{}: {pcs:?}", function.symbol);
        }
    }
}

/// The statements of a test are statements too; those of an ordinary build have no points.
#[test]
fn a_test_has_points_and_an_ordinary_build_has_none() {
    assert!(points(&module("tests.ok", true)).len() > points(&module("tests.ok", false)).len());
    let sources = [source("points.ok")];
    let (module, _) = commands::lower(&sources, false, &mut |tests| Stdlib { tests }).unwrap();
    assert!(!module.debug.debugger);
    assert!(module.functions.iter().flat_map(|function| &function.blocks).flat_map(|block| &block.insts)
        .all(|inst| !matches!(inst.kind, InstKind::Point { .. })));
}
