//! #1514: a read of a cap made in the same function is the direct call of its projection, so a program that shows an
//! object through a cap keeps the inlining and the scalar replacement its accessors would get.
use okkama_compiler::SourceFile;
use okkama_compiler::ir::{Function, InstKind, Module, Type};
use okkama_compiler::lowering::{lower_program, with_passes};
use okkama_compiler::syntax::{self, ParseOptions};

const POINTERS: &str = "object Pointers {
    has left, right is int;
    Pointers(:left, :right);
    advanced() is ^Pointers { ^left = left + 1; }
    left() is int { left; }
    right() is int { right; }
    crossed() is bool { left >= right; }
    shows Pairs {
        left is int { left }
        right is int { right }
        crossed is bool { left >= right }
        part is int { left % right }
    }
}
";

fn lower(body: &str, passes: &str) -> Module {
    let source = SourceFile::new("test.ok", format!("module app v1.0.0;\n{POINTERS}{body}")).unwrap();
    let ast = syntax::parse(&source, &ParseOptions::default()).unwrap();
    let module = with_passes(passes, || lower_program(&ast)).unwrap();
    okkama_compiler::ir::verify(&module).unwrap();
    module
}

fn function<'a>(module: &'a Module, symbol: &str) -> &'a Function {
    module.functions.iter().find(|function| function.symbol == symbol).unwrap_or_else(|| panic!("no @{symbol}"))
}

/// What `symbol` does with objects and caps, calls by the callee's symbol.
fn uses(module: &Module, symbol: &str) -> Vec<String> {
    function(module, symbol).blocks.iter().flat_map(|block| &block.insts).filter_map(|inst| match &inst.kind {
        InstKind::Call { func, .. } => Some(format!("call {}", module.function(*func).unwrap().symbol)),
        InstKind::CallCap { .. } => Some("call.cap".into()),
        InstKind::CapMake(_) => Some("cap.make".into()),
        InstKind::ObjNew { .. } => Some("obj.new".into()),
        InstKind::ObjNext { .. } => Some("obj.next".into()),
        InstKind::ObjGet { .. } => Some("obj.get".into()),
        _ => None,
    }).collect()
}

const BEFORE: &str = "statics,regions,tail-calls";
const CAPS: &str = "statics,regions,tail-calls,caps";

/// Direct and computed projections, read from the cap expression and through a named binding.
#[test]
fn a_read_of_a_local_cap_is_a_direct_call_of_its_projection() {
    let body = "object Reader { Reader(); read(p is Pointers) is bool { let pairs = p::Pairs; \
                pairs::crossed || pairs::left == p::Pairs::right; } }\nmain() is int { 0; }\n";
    let before = uses(&lower(body, BEFORE), "Reader.read");
    assert_eq!(before.iter().filter(|one| *one == "call.cap").count(), 3, "{before:?}");
    let after = uses(&lower(body, CAPS), "Reader.read");
    assert_eq!(after.len(), 3, "only the three calls are left: {after:?}");
    assert!(after.iter().all(|one| one.starts_with("call Pointers")), "{after:?}");
    let all = uses(&lower(body, "all"), "Reader.read");
    assert!(all.iter().all(|one| one == "obj.get"), "every projection is inlined: {all:?}");
}

/// The issue's loop: the cap form leaves what the accessor form leaves, two ints carried by the loop.
#[test]
fn a_loop_carried_object_read_through_a_cap_becomes_its_fields() {
    let loops = |bind: &str, crossed: &str, left: &str, right: &str| format!(
        "main() is int {{ let p = Pointers(left: 0, right: 9); loop {{ {bind} last {left} * {right} if {crossed}; p = p.advanced(); }}; }}\n");
    let cap = lower(&loops("let pairs = p::Pairs;", "pairs::crossed", "pairs::left", "pairs::right"), "all");
    let accessors = lower(&loops("", "p.crossed()", "p.left()", "p.right()"), "all");
    assert_eq!(uses(&cap, "main"), Vec::<String>::new());
    let shape = |module: &Module| function(module, "main").blocks.iter()
        .map(|block| (block.params.len(), block.insts.iter().map(|inst| std::mem::discriminant(&inst.kind)).collect::<Vec<_>>()))
        .collect::<Vec<_>>();
    assert_eq!(shape(&cap), shape(&accessors));
    let main = function(&cap, "main");
    assert!(main.blocks.iter().flat_map(|block| &block.params).all(|param| main.values[param.0] == Type::Int));
}

/// A cap bound before its object is rebound reads the original: the call takes the value the cap was made from.
#[test]
fn a_cap_bound_before_a_successor_reads_the_original() {
    let body = "object Reader { Reader(); read(p is Pointers) is int { let before = p::Pairs; let q = p; q = q.advanced(); \
                before::left - q::Pairs::left; } }\nmain() is int { 0; }\n";
    let module = lower(body, CAPS);
    let read = function(&module, "Reader.read");
    let insts: Vec<_> = read.blocks.iter().flat_map(|block| &block.insts).collect();
    let owners: Vec<_> = insts.iter().filter_map(|inst| match &inst.kind {
        InstKind::Call { func, args } if module.function(*func).unwrap().symbol.contains("Pairs") => Some(args[0]),
        _ => None,
    }).collect();
    assert_eq!(owners.len(), 2, "{module}");
    assert!(read.params.contains(&owners[0]), "`before` reads the parameter: {module}");
    assert!(!read.params.contains(&owners[1]), "`q` reads the successor: {module}");
}

/// A cap that leaves the function is made as before, and its reads here are direct all the same.
#[test]
fn a_cap_that_escapes_is_still_made() {
    let body = "object Reader { Reader(); show(p is Pointers) is Pointers::Pairs { let pairs = p::Pairs; \
                confirm pairs::left > 0 else panic \"left\"; pairs; } \
                take(pairs is Pointers::Pairs) is int { pairs::left; } }\nmain() is int { 0; }\n";
    let module = lower(body, CAPS);
    let show = uses(&module, "Reader.show");
    assert!(show.contains(&"cap.make".into()) && !show.contains(&"call.cap".into()), "{show:?}");
    // A cap from elsewhere names no owner here: the engines call its projection directly.
    assert_eq!(uses(&module, "Reader.take"), ["call.cap"]);
}

/// A projection that can fail is called, not inlined: its activation stays in a failure's trace.
#[test]
fn a_projection_that_can_fail_stays_a_call() {
    let body = "object Reader { Reader(); read(p is Pointers) is int { p::Pairs::part; } }\nmain() is int { 0; }\n";
    let read = uses(&lower(body, "all"), "Reader.read");
    assert!(read.len() == 1 && read[0].starts_with("call Pointers"), "{read:?}");
}
