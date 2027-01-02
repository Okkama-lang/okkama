//! What a debugger asks the compiler about a program built for it ([`super::lower_debug`]): where it stops (#1866).
//!
//! A statement can stand in several functions, one for each type a generic object is made for. A breakpoint on a
//! line is at the first statement that begins there, in all of them.

use crate::ir::{self, BindingRole, FuncId, InstKind, Module};
use crate::source::{SourceFile, Span};
use crate::syntax::ast::{Expr, Item, Program};
use crate::syntax::print::{Node, Value, program_node};
use crate::syntax::{self, ParseOptions};
use okkama_runtime_core::testing::{display_name, variant_name};
use okkama_sparrow::stops::{Place, Stops};
use std::collections::{HashMap, HashSet};

/// A function of the program and an instruction of it.
pub type At = (u32, u32);

/// Where a breakpoint is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Breakpoint {
    /// On `line`, which is below the line asked for when nothing begins there.
    At { line: u32, places: Vec<At> },
    Nowhere(Nowhere),
}

/// Why a breakpoint is nowhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nowhere {
    /// The program does not take the file in.
    File,
    /// No statement begins on the line, nor below it in the same block.
    Statement,
    /// The program never comes to the statement, so it was left out (#1933), or the statement is a test's and the
    /// program runs without its tests.
    Unreached,
}

impl std::fmt::Display for Nowhere {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Nowhere::File => "The program does not use this file.",
            Nowhere::Statement => "There is no statement here to stop at.",
            Nowhere::Unreached => "The program never reaches this line.",
        })
    }
}

/// A name an action sees, and where its value is (#1868).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    /// `self`, `total`, or `^total` for what a successor gives the field `total`.
    pub name: String,
    pub held: Held,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// In this register of the action.
    Register(u32),
    /// The object a constructor makes is not there yet: what it has is what its fields have.
    Making { object: String, fields: Vec<Field> },
}

/// A field of an object in the making.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    /// The register of its value, and the one that says whether it has been bound. `None`: nothing was bound on the way here.
    pub at: Option<(u32, u32)>,
}

/// The places of a program where a debugger stops.
#[derive(Debug)]
pub struct Debugged<'m> {
    module: &'m Module,
    stops: Vec<Stops>,
    lines: HashMap<&'m str, Lines>,
}

/// For each line of a source where a statement begins, the places of the first one.
type Lines = HashMap<u32, Vec<At>>;

impl<'m> Debugged<'m> {
    /// `shown` says which sources a debugger shows; it passes the functions of the others.
    pub fn new(module: &'m Module, shown: impl Fn(&SourceFile) -> bool) -> Self {
        let functions: Vec<_> = (0..module.functions.len())
            .map(|index| {
                let source = module.source_of(FuncId(index)).filter(|source| shown(source));
                source.map(|source| (source, module.functions[index].points()))
            })
            .collect();
        let mut firsts: HashMap<(&str, u32), u32> = HashMap::new();
        for (source, points) in functions.iter().flatten() {
            for point in points {
                let first = firsts.entry((source.name(), source.location(point.span.start).line)).or_insert(u32::MAX);
                *first = point.span.start.min(*first);
            }
        }
        let mut lines: HashMap<&str, Lines> = HashMap::new();
        let stops = functions.iter().enumerate().map(|(index, function)| {
            let Some((source, points)) = function else { return Stops::default() };
            let places: Vec<Place> = points.iter().map(|point| {
                let line = source.location(point.span.start).line;
                let first = firsts[&(source.name(), line)] == point.span.start;
                if first {
                    lines.entry(source.name()).or_default().entry(line).or_default().push((index as u32, point.pc));
                }
                Place { pc: point.pc, line, first, inlined: point.inlined }
            }).collect();
            Stops { places, returns: returns(&module.functions[index], points) }
        }).collect();
        Self { module, stops, lines }
    }

    /// For each function of the program.
    pub fn stops(&self) -> &[Stops] {
        &self.stops
    }

    /// What a stack calls a function: its action without the module, `Counter.new` for each constructor, and a test by its name.
    pub fn name(&self, function: u32) -> String {
        let func = FuncId(function as usize);
        if let Some((name, _)) = self.module.tests.iter().flatten().find(|(_, test)| *test == func) {
            return format!("test \"{name}\"");
        }
        let symbol = &self.module.functions[func.0].symbol;
        let action = symbol.rsplit_once("::").map_or(symbol.as_str(), |(_, action)| action);
        action.split_once('#').map_or(action, |(action, _)| action).to_string()
    }

    /// The names an action sees at `pc`, in the order of their declarations; `self` is first. A name without a value there is left out.
    pub fn variables(&self, function: u32, pc: u32) -> Vec<Seen> {
        let func = FuncId(function as usize);
        let variables = self.module.variables(func, pc);
        let register = |value: ir::ValueId| value.0 as u32;
        let mut seen = Vec::new();
        let makes = self.module.debug.bindings.get(func.0).is_some_and(|all| all.iter().any(|binding| matches!(binding.role, BindingRole::Field { .. })));
        if makes && let ir::ResultType::Value(ir::Type::Object(object)) = &self.module.functions[func.0].result {
            let object = &self.module.objects[object.0];
            let fields = object.fields.iter().filter(|field| !field.once).map(|field| {
                let at = variables.iter().find_map(|variable| match variable.role {
                    BindingRole::Field { bound } if variable.name == field.name => Some((register(variable.value), register(bound))),
                    _ => None,
                });
                Field { name: field.name.clone(), at }
            });
            let held = Held::Making { object: display_name(&object.name), fields: fields.collect() };
            seen.push(Seen { name: "self".to_string(), held });
        }
        for variable in &variables {
            let name = match variable.role {
                BindingRole::Field { .. } => continue,
                BindingRole::Next => format!("^{}", variable.name),
                BindingRole::Receiver | BindingRole::Local => variable.name.to_string(),
            };
            let at = if variable.role == BindingRole::Receiver { 0 } else { seen.len() };
            seen.insert(at, Seen { name, held: Held::Register(register(variable.value)) });
        }
        seen
    }

    /// The line an action of a stopped run is at ([`Debugged::place`]).
    pub fn line(&self, function: u32, pc: u32, innermost: bool) -> Option<u32> {
        self.place(function, pc, innermost).map(|(source, span)| source.location(span.start).line)
    }

    /// Where an action of a stopped run is: the innermost at its statement, one that waits at the call it made.
    pub fn place(&self, function: u32, pc: u32, innermost: bool) -> Option<(&'m SourceFile, Span)> {
        let func = FuncId(function as usize);
        let code = self.module.functions.get(func.0)?;
        let statement = |Stops { places, returns }: &Stops| {
            let returned = || returns.binary_search_by_key(&pc, |(at, _)| *at).ok().map(|found| returns[found].1 as usize);
            let place = places.binary_search_by_key(&pc, |place| place.pc).ok().or_else(returned)?;
            code.span_at(places[place].pc)
        };
        let span = if innermost { self.stops.get(func.0).and_then(statement) } else { code.span_at(pc) };
        Some((self.module.source_of(func)?, span?))
    }

    /// The breakpoint on `line` of the source named `file`.
    pub fn breakpoint(&self, file: &str, line: u32) -> Breakpoint {
        let Some(source) = self.module.debug.sources.iter().flatten().find(|source| source.name() == file) else {
            return Breakpoint::Nowhere(Nowhere::File);
        };
        let lines = self.lines.get(file);
        let at = |line: u32| lines.and_then(|lines| lines.get(&line)).map(|places| Breakpoint::At { line, places: places.clone() });
        if let Some(found) = at(line) {
            return found;
        }
        match statement(source, line) {
            None => Breakpoint::Nowhere(Nowhere::Statement),
            Some(below) => at(below).unwrap_or(Breakpoint::Nowhere(Nowhere::Unreached)),
        }
    }
}

/// What an expression of a debugger can name besides the variables of an action (#1873).
impl<'m> Debugged<'m> {
    /// The source an action is in.
    pub fn source_of(&self, function: u32) -> Option<&'m SourceFile> {
        self.module.source_of(FuncId(function as usize))
    }

    /// The value of the constant that `name` is in `source`, or `namespace.name`, and the source that declares it.
    pub fn constant(&self, source: &'m SourceFile, namespace: Option<&str>, name: &str) -> Option<(&'m SourceFile, Expr)> {
        let program = parsed(source)?;
        if namespace.is_none() && let Some(value) = declared(&program, name) {
            return Some((source, value));
        }
        let module = module_path(&program);
        let sources = || self.module.debug.sources.iter().flatten().map(|source| &**source);
        let from = |path: &str| {
            let file = format!("/{}.ok", path.strip_suffix(".ok").unwrap_or(path));
            sources().filter(move |source| format!("/{}", source.name()).ends_with(&file)).find_map(|source| Some((source, declared(&parsed(source)?, name)?)))
        };
        let import = program.imports.iter().find(|import| match namespace {
            Some(namespace) => import.namespace() == namespace,
            None => import.take.iter().any(|taken| taken.text == name),
        });
        import.and_then(|import| from(&import.path.literal.value)).or_else(|| {
            // Another file of the same module.
            let mut others = sources().filter(|other| namespace.is_none() && other.name() != source.name());
            others.find_map(|other| {
                let program = parsed(other)?;
                (module_path(&program) == module).then(|| declared(&program, name)).flatten().map(|value| (other, value))
            })
        })
    }

    /// Whether the object in `register` of an action has a field `name`.
    pub fn has_field(&self, function: u32, register: u32, name: &str) -> bool {
        let ty = self.module.functions.get(function as usize).and_then(|function| function.value_type(ir::ValueId(register as usize)));
        matches!(ty, Some(ir::Type::Object(object)) if self.module.objects[object.0].fields.iter().any(|field| field.name == name))
    }

    /// Whether `name.case` is a case of an enum, and then whether it carries data.
    pub fn case(&self, name: &str, case: &str) -> Option<bool> {
        let is = |declared: &str| variant_name(declared, case) == format!("{name}.{case}");
        let bare = self.module.enums.iter().any(|declared| is(&declared.name) && declared.cases.iter().any(|known| known == case));
        let variants = self.module.variants.iter().filter(|declared| is(&declared.name));
        let carries = || variants.flat_map(|declared| &declared.cases).find(|(known, _)| known == case).map(|(_, object)| !self.module.objects[object.0].fields.is_empty());
        if bare { Some(false) } else { carries() }
    }

    /// Whether the program has a type that is called `name` in a debugger.
    pub fn has_type(&self, name: &str) -> bool {
        let objects = self.module.objects.iter().map(|object| &object.name);
        let all = objects.chain(self.module.variants.iter().map(|variant| &variant.name)).chain(self.module.enums.iter().map(|declared| &declared.name));
        all.into_iter().any(|declared| display_name(declared) == name)
    }

    /// The first statements of the actions called `name`, as [`Debugged::name`] calls them; for a generic object its name without
    /// the types is enough, `Pair.key`. `None`: there is no such action.
    pub fn action(&self, name: &str) -> Option<Vec<At>> {
        let called = |function: u32| {
            let own = self.name(function);
            own == name || without_types(&own) == name
        };
        let named: Vec<u32> = (0..self.module.functions.len() as u32).filter(|&function| called(function)).collect();
        let first = |&function: &u32| self.stops[function as usize].places.first().map(|place| (function, place.pc));
        (!named.is_empty()).then(|| named.iter().filter_map(first).collect())
    }
}

fn parsed(source: &SourceFile) -> Option<Program> {
    syntax::parse(source, &ParseOptions::default()).ok()
}

fn declared(program: &Program, name: &str) -> Option<Expr> {
    program.items.iter().find_map(|item| match item {
        Item::Const(constant) if constant.name.text == name => Some(constant.value.clone()),
        _ => None,
    })
}

fn module_path(program: &Program) -> Vec<String> {
    program.module.path.iter().map(|part| part.text.clone()).collect()
}

/// `Pair.key` of `Pair<string, int>.key`.
fn without_types(name: &str) -> String {
    let mut depth = 0;
    name.chars().filter(|&c| {
        depth += i32::from(c == '<');
        let inside = depth > 0;
        depth -= i32::from(c == '>');
        !inside
    }).collect()
}

/// The line of the first statement on `line` or below it in the same block.
fn statement(source: &SourceFile, line: u32) -> Option<u32> {
    let program = syntax::parse(source, &ParseOptions::default()).ok()?;
    let program = program_node(&program);
    let line_of = |offset: u32| source.location(offset).line;
    let holds = |span: Span| (line_of(span.start)..=line_of(span.end.saturating_sub(1))).contains(&line);
    // The innermost block around the line, and every statement: each is one of a block.
    let (mut block, mut statements) = (None::<Span>, Vec::new());
    let mut left = vec![&program];
    while let Some(node) = left.pop() {
        if node.kind == "Block" && holds(node.span) && block.is_none_or(|block| node.span.end - node.span.start <= block.end - block.start) {
            block = Some(node.span);
        }
        match node.get("statements") {
            Some(Value::List(list)) => statements.extend(list.iter().filter_map(Value::as_node).map(|node| node.span.start)),
            // A constructor without a body is a statement of its own.
            _ if node.kind == "ShorthandConstructor" && matches!(node.get("body"), Some(Value::Absent)) => statements.push(node.span.start),
            _ => {}
        }
        left.extend(node.fields.iter().flat_map(|(_, value)| nodes(value)));
    }
    let begins = |from: u32| statements.iter().copied().filter(move |&start| line_of(start) >= from);
    if begins(line).any(|start| line_of(start) == line) {
        return Some(line);
    }
    let block = block?;
    begins(line).filter(|start| (block.start..block.end).contains(start)).min().map(line_of)
}

fn nodes(value: &Value) -> Vec<&Node> {
    match value {
        Value::Node(node) => vec![node],
        Value::List(list) => list.iter().flat_map(nodes).collect(),
        _ => Vec::new(),
    }
}

/// [`Stops::returns`] of a function.
fn returns(function: &ir::Function, points: &[ir::Point]) -> Vec<(u32, u32)> {
    let owners = Owners::new(points);
    let starts: Vec<u32> = function.blocks.iter().scan(0, |next, block| {
        let start = *next;
        *next += block.insts.len() as u32 + 1;
        Some(start)
    }).collect();
    let mut found = Vec::new();
    for (block, start) in function.blocks.iter().zip(&starts) {
        for (at, inst) in block.insts.iter().enumerate() {
            if does_something(&inst.kind)
                && let Some(owner) = owners.of(inst.span)
                && goes_on(function, block, at + 1, |span| owners.of(span) == Some(owner))
            {
                found.push((start + at as u32 + 1, owner as u32));
            }
        }
    }
    found
}

/// Which statement an instruction belongs to: the innermost around it.
struct Owners<'p> {
    points: &'p [ir::Point],
    /// The points by where they begin, an outer one before those in it.
    order: Vec<usize>,
    /// For each of `order`, the one around it.
    around: Vec<Option<usize>>,
}

impl<'p> Owners<'p> {
    fn new(points: &'p [ir::Point]) -> Self {
        let mut order: Vec<usize> = (0..points.len()).collect();
        order.sort_by_key(|&index| (points[index].span.start, std::cmp::Reverse(points[index].span.end)));
        let mut around = Vec::with_capacity(order.len());
        let mut open: Vec<usize> = Vec::new();
        for (rank, &index) in order.iter().enumerate() {
            while open.last().is_some_and(|&outer| points[order[outer]].span.end <= points[index].span.start) {
                open.pop();
            }
            around.push(open.last().copied());
            open.push(rank);
        }
        Self { points, order, around }
    }

    fn of(&self, span: Span) -> Option<usize> {
        let mut rank = self.order.partition_point(|&index| self.points[index].span.start <= span.start).checked_sub(1);
        while let Some(at) = rank {
            let index = self.order[at];
            if span.end <= self.points[index].span.end {
                return Some(index);
            }
            rank = self.around[at];
        }
        None
    }
}

/// Whether a statement, `own` its instructions, still does something from instruction `at` of `block` on.
fn goes_on(function: &ir::Function, block: &ir::Block, at: usize, own: impl Fn(Span) -> bool) -> bool {
    let mut seen = HashSet::new();
    let mut left = vec![(block, at)];
    while let Some((block, at)) = left.pop() {
        let mut ended = false;
        for inst in &block.insts[at..] {
            if matches!(inst.kind, InstKind::Point { .. }) {
                ended = true;
                break;
            }
            if does_something(&inst.kind) && own(inst.span) {
                return true;
            }
        }
        if !ended {
            left.extend(block.term.kind.targets().into_iter().filter(|target| seen.insert(target.block)).map(|target| (&function.blocks[target.block.0], 0)));
        }
    }
    false
}

/// Whether the program says this instruction: the others take values apart, rename them and end their lives.
fn does_something(kind: &InstKind) -> bool {
    !matches!(kind,
        InstKind::Const(_) | InstKind::Global(_) | InstKind::Undef | InstKind::EnumCase { .. }
        | InstKind::ObjGet { .. } | InstKind::ObjInit { .. } | InstKind::ObjPending { .. }
        | InstKind::OnceLoad { .. } | InstKind::OnceStore { .. }
        | InstKind::SuccTake(_) | InstKind::FutureHandoff(_) | InstKind::Retag(_)
        | InstKind::RoleWrap(_) | InstKind::AnyBox(_) | InstKind::RoleNarrow { .. }
        | InstKind::VariantTag(_) | InstKind::VariantGet { .. } | InstKind::VariantOf(_)
        | InstKind::Point { .. } | InstKind::Scope(_)
        | InstKind::RegionEnter | InstKind::RegionAdopt { .. } | InstKind::RegionTransfer { .. } | InstKind::RegionTrack { .. }
        | InstKind::RegionLeave { .. } | InstKind::RegionUnwind { .. } | InstKind::RegionSettle { .. } | InstKind::RegionSettleUnwind { .. }
        | InstKind::ResourcePin { .. } | InstKind::ResourceLeave { .. } | InstKind::ResourceUnwind { .. }
        | InstKind::ResourceSettle { .. } | InstKind::ResourceSettleUnwind { .. } | InstKind::FailSecondary { .. })
}
