//! Lowering: проверенная программа (THIR анализа, `lower_analyzed`) → модуль OIR-2.
//!
//! Lowering не разрешает имена и не выводит типы: это сделал анализ. Он строит
//! функции OIR (специализации generic-объявлений, адаптеры ролей, замыкания,
//! async-тела), явный поток управления и владение (регионы, ресурсы), затем
//! прогоняет проходы (`PASSES`, `OKKAMA_IR_PASSES`) и верификатор. Нарушение
//! правил языка, которое анализ не видит, — [`LoweringError::Invalid`];
//! конструкция без поддержки — [`LoweringError::Unsupported`].

mod body;
mod builder;
mod ctx;
mod folders;
mod futures;
pub(crate) mod intrinsics;
mod modules;
mod natives;
mod sort_keys;
pub mod std_paths;

pub use folders::{NameKind, Names, folder_names};
pub use modules::{LoadedModule, MODULE_COUNT, ModuleLoader};

use std::fmt;

use crate::ir;
use crate::source::{SourceFile, Span};
use crate::syntax::ast;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoweringError {
    /// Корректная конструкция Okkama, которую IR пока не поддерживает.
    Unsupported { span: Span, message: String },
    /// Программа нарушает правило языка: имена, типы, управление потоком.
    Invalid { span: Span, message: String },
    /// A compiler invariant failed, rather than an error in the input program. The message is the bare text: the
    /// kind, "internal compiler error", comes from the variant, as the other kinds' names do (#1093).
    Internal { span: Span, message: String },
}

impl LoweringError {
    pub(crate) fn unsupported(span: Span, message: impl Into<String>) -> Self {
        Self::Unsupported {
            span,
            message: message.into(),
        }
    }

    pub(crate) fn invalid(span: Span, message: impl Into<String>) -> Self {
        Self::Invalid {
            span,
            message: message.into(),
        }
    }

    pub(crate) fn internal(span: Span, message: impl Into<String>) -> Self {
        Self::Internal { span, message: message.into() }
    }

    pub fn span(&self) -> Span {
        match self {
            Self::Unsupported { span, .. } | Self::Invalid { span, .. } | Self::Internal { span, .. } => *span,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Unsupported { message, .. } | Self::Invalid { message, .. } | Self::Internal { message, .. } => message,
        }
    }
}

impl fmt::Display for LoweringError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Internal { message, .. } => write!(f, "internal compiler error: {message}"),
            _ => f.write_str(self.message()),
        }
    }
}

impl std::error::Error for LoweringError {}

pub(crate) type Result<T> = std::result::Result<T, LoweringError>;

/// Ошибка связывания программы с импортами.
#[derive(Clone, Debug)]
pub enum LinkError {
    /// Ошибка lowering; `source` — файл импортированного модуля, `None` — корень.
    Lowering {
        source: Option<SourceFile>,
        error: LoweringError,
    },
    /// Загрузчик не нашёл или не разобрал модуль: текст готов к выводу.
    Load(String),
}

/// Преобразует весь модуль: ни одна декларация или инструкция не пропускается.
/// Импорты не разрешаются и остаются в IR как неразрешённые (§2.1).
///
/// Тестовые объявления должны быть удалены заранее
/// ([`crate::syntax::prune::strip_test_items`]): production-модуль OIR их не содержит.
/// Region closes of async bodies await async destroys only where one may be
/// owned (#328). Each body recorded the types its regions took; with every
/// body lowered, every specialisation a value can be of exists, so a body
/// none of whose types may reach an object with an `async destroy` closes
/// with `region.leave` and `region.unwind`, on every path. A value hidden
/// in `any`, a function value or a capability counts only if some value
/// that may reach one is boxed, captured or made a capability's owner
/// anywhere in the program (a fixed point: closures capture closures).
fn settle_where_needed(ctx: &mut ctx::Ctx<'_, '_>, functions: &mut [ir::Function]) {
    if !ctx.settles {
        return;
    }
    let mut hidden: Vec<ir::Type> = Vec::new();
    for function in functions.iter() {
        for inst in function.blocks.iter().flat_map(|block| &block.insts) {
            let operands: &[ir::ValueId] = match &inst.kind {
                ir::InstKind::AnyBox(value) | ir::InstKind::CapMake(value) => std::slice::from_ref(value),
                ir::InstKind::FnClosure { captures, .. } => captures,
                _ => &[],
            };
            for value in operands {
                let ty = &function.values[value.0];
                if !hidden.contains(ty) {
                    hidden.push(ty.clone());
                }
            }
        }
    }
    ctx.dynamic_async = false;
    loop {
        ctx.compute_async();
        let dynamic = hidden.iter().any(|ty| ctx.may_async_destroy(ty));
        if dynamic == ctx.dynamic_async {
            break;
        }
        ctx.dynamic_async = dynamic;
    }
    for (index, function) in functions.iter_mut().enumerate() {
        let Some(Some(types)) = ctx.settle_types.get(index) else { continue };
        if types.iter().any(|ty| ctx.may_async_destroy(ty)) {
            continue;
        }
        for inst in function.blocks.iter_mut().flat_map(|block| block.insts.iter_mut()) {
            match inst.kind {
                ir::InstKind::RegionSettle { region, keep } => inst.kind = ir::InstKind::RegionLeave { region, keep },
                ir::InstKind::RegionSettleUnwind { region, failure } => {
                    inst.kind = ir::InstKind::RegionUnwind { region, failure }
                }
                _ => {}
            }
        }
    }
}

/// The `once let` slots left for the whole program (#520): their value type
/// may reach a resource only through a function value or a role, and that is
/// decided now, from every closure's captures and every specialization.
fn check_once_lets(ctx: &ctx::Ctx<'_, '_>, functions: &[&ir::Function]) -> std::result::Result<(), (usize, LoweringError)> {
    if ctx.once_checks.is_empty() {
        return Ok(());
    }
    let mut closures: Vec<(ir::FnSig, Vec<ir::Type>)> = Vec::new();
    for function in functions {
        for inst in function.blocks.iter().flat_map(|block| &block.insts) {
            if let (ir::InstKind::FnClosure { captures, .. }, Some(result)) = (&inst.kind, inst.result)
                && let ir::Type::Fn(sig) = &function.values[result.0]
            {
                let captured = captures.iter().map(|value| function.values[value.0].clone()).collect();
                closures.push(((**sig).clone(), captured));
            }
        }
    }
    let settled = ctx.settled_plain_types(&closures);
    for (ty, site, span, module) in &ctx.once_checks {
        if !settled.is_plain(ty) {
            return Err((
                *module,
                LoweringError::invalid(
                    *span,
                    format!(
                        "once let cannot keep a resource: its value would outlive the scope that releases it ({site} keeps {}, which reaches one through a function value or a role)",
                        source_type(ctx, ty)
                    ),
                ),
            ));
        }
    }
    Ok(())
}

/// A lowered type in source notation for a diagnostic: `@Named`, not
/// `array<role#0>`.
fn source_type(ctx: &ctx::Ctx<'_, '_>, ty: &ir::Type) -> String {
    match ty {
        ir::Type::Object(object) | ir::Type::Successor(object) => ctx.objects[object.0].name.clone(),
        ir::Type::Role(role) => ctx.roles[role.0].name.clone(),
        ir::Type::Array(element) => format!("@{}", source_type(ctx, element)),
        ir::Type::Map(key, value) => format!("%{}:{}", source_type(ctx, key), source_type(ctx, value)),
        ir::Type::Fn(sig) => {
            let params: Vec<String> = sig.params.iter().map(|param| source_type(ctx, param)).collect();
            let result = match &sig.result {
                ir::ResultType::Value(value) => source_type(ctx, value),
                ir::ResultType::Void => "void".to_string(),
            };
            format!("({}) is {}", params.join(", "), result)
        }
        ir::Type::Int => "int".to_string(),
        ir::Type::Str => "string".to_string(),
        ir::Type::Bool => "bool".to_string(),
        other => other.to_string(),
    }
}

pub fn lower_program(program: &ast::Program) -> Result<ir::Module> {
    let modules = vec![crate::analysis::SourceModule {
        path: modules::module_path(program),
        program,
        imports: Vec::new(),
        source: None,
        replaces_std: false,
    }];
    let unresolved = program
        .imports
        .iter()
        .map(|import| ir::Import {
            path: import.path.literal.value.clone(),
            alias: import.alias.as_ref().map(|alias| alias.text.clone()),
            take: import.take.iter().map(|name| name.text.clone()).collect(),
            span: import.span,
        })
        .collect();
    lower_modules(modules, 1, program, unresolved, false, Extent::Whole)
        .map(|(module, _)| module)
        .map_err(|(_, error)| error)
}

/// Связывает программу с её импортами (загружает их через `loader`) и
/// преобразует всё в один модуль OIR. `root_name` — имя файла корня: от него
/// загрузчик ищет относительные импорты.
pub fn lower_linked(
    program: &ast::Program,
    root_name: &str,
    loader: &mut dyn ModuleLoader,
) -> std::result::Result<ir::Module, LinkError> {
    lower_linked_with_warnings(program, root_name, loader).map(|(module, _)| module)
}

/// [`lower_linked`] и предупреждения анализа корневого модуля.
pub fn lower_linked_with_warnings(
    program: &ast::Program,
    root_name: &str,
    loader: &mut dyn ModuleLoader,
) -> std::result::Result<(ir::Module, Vec<CheckError>), LinkError> {
    lower_roots(&[(program, root_name, None)], loader, false, Extent::Program)
}

/// Файл многофайлового корневого модуля (§5.1): программа и её исходник.
#[derive(Clone, Copy, Debug)]
pub struct RootFile<'a> {
    pub program: &'a ast::Program,
    pub source: &'a SourceFile,
}

fn roots<'a>(files: &[RootFile<'a>]) -> Vec<modules::Root<'a>> {
    files
        .iter()
        .map(|file| (file.program, file.source.name(), Some(file.source)))
        .collect()
}

/// [`lower_linked_with_warnings`] для корня из нескольких файлов: они —
/// одно пространство объявлений, импорты у каждого свои. Ошибки и
/// предупреждения файлов корня несут их исходник.
pub fn lower_linked_files(
    files: &[RootFile<'_>],
    loader: &mut dyn ModuleLoader,
) -> std::result::Result<(ir::Module, Vec<CheckError>), LinkError> {
    lower_roots(&roots(files), loader, false, Extent::Program)
}

/// [`lower_linked_files`] with every declaration of the root files, those `main` does not reach included: the REPL
/// starts an action of a cell's object, and a later cell uses what an earlier one declared.
pub fn lower_linked_whole(
    files: &[RootFile<'_>],
    loader: &mut dyn ModuleLoader,
) -> std::result::Result<(ir::Module, Vec<CheckError>), LinkError> {
    lower_roots(&roots(files), loader, false, Extent::Whole)
}

/// [`lower_linked_files`] в тестовом режиме (§14): программы разобраны с
/// тестами (`prune::desugar_test_items`), модуль OIR перечисляет тесты корня.
pub fn lower_linked_tests(
    files: &[RootFile<'_>],
    loader: &mut dyn ModuleLoader,
) -> std::result::Result<(ir::Module, Vec<CheckError>), LinkError> {
    lower_roots(&roots(files), loader, true, Extent::Whole)
}

/// [`lower_linked_files`] for a debugger (#1863), or [`lower_linked_tests`] with `tests`: a [`ir::InstKind::Point`] before
/// each statement, without the OIR passes, and code that keeps each value in a register of its own. The checks are
/// those of every build.
pub fn lower_linked_debug(
    files: &[RootFile<'_>],
    loader: &mut dyn ModuleLoader,
    tests: bool,
) -> std::result::Result<(ir::Module, Vec<CheckError>), LinkError> {
    let extent = if tests { Extent::Whole } else { Extent::Program };
    lower_roots(&roots(files), loader, tests, Goal { extent, debugger: true })
}

/// Исходник модуля `module` связанной программы (`None` — его рендерит вызывающий).
fn source_of(
    graph: &modules::Graph,
    roots: &[modules::Root<'_>],
    module: usize,
) -> Option<SourceFile> {
    match graph.loaded.get(module) {
        Some(loaded) => Some(loaded.source.clone()),
        None => roots
            .get(module - graph.loaded.len())
            .and_then(|(.., source)| source.cloned()),
    }
}

/// Программы корня с путями `std.…`, переписанными в скрытые импорты
/// (копии: исходный AST остаётся для форматтера и печати).
fn desugared(roots: &[modules::Root<'_>]) -> std::result::Result<Vec<ast::Program>, LinkError> {
    let mut programs = Vec::with_capacity(roots.len());
    for (program, _, source) in roots {
        let mut program = (*program).clone();
        std_paths::desugar(&mut program).map_err(|error| LinkError::Lowering {
            source: source.cloned(),
            error,
        })?;
        programs.push(program);
    }
    Ok(programs)
}

fn lower_roots(
    roots: &[modules::Root<'_>],
    loader: &mut dyn ModuleLoader,
    test_mode: bool,
    goal: impl Into<Goal>,
) -> std::result::Result<(ir::Module, Vec<CheckError>), LinkError> {
    let programs = desugared(roots)?;
    let roots: Vec<modules::Root<'_>> = programs
        .iter()
        .zip(roots)
        .map(|(program, (_, name, source))| (program, *name, *source))
        .collect();
    let roots = roots.as_slice();
    let graph = modules::load_graph(roots, loader)?;
    let sources = modules::source_modules(&graph, roots);
    let first_root = graph.loaded.len();
    lower_modules(sources, roots.len(), roots[0].0, Vec::new(), test_mode, goal)
        .map(|(mut module, warnings)| {
            module.debug.first_root = first_root;
            module.debug.sources = (0..first_root + roots.len())
                .map(|index| source_of(&graph, roots, index).map(std::sync::Arc::new))
                .collect();
            let warnings = warnings
                .into_iter()
                .filter(|warning| warning.module >= first_root)
                .map(|error| CheckError {
                    source: source_of(&graph, roots, error.module),
                    error,
                })
                .collect();
            (module, warnings)
        })
        .map_err(|(module, error)| LinkError::Lowering {
            source: source_of(&graph, roots, module),
            error,
        })
}

/// Ошибка анализа с файлом, в котором она найдена (`None` — корень).
#[derive(Clone, Debug)]
pub struct CheckError {
    pub source: Option<SourceFile>,
    pub error: crate::analysis::SemanticError,
}

type CheckResult =
    std::result::Result<Vec<CheckError>, std::result::Result<Vec<CheckError>, String>>;

/// Загружает импорты и проверяет программу целиком: все ошибки анализа, а
/// если их нет — ошибку lowering, если она есть (`okkama check`, #317). `Ok` — предупреждения корневого модуля;
/// `Err` с пустым списком не бывает.
pub fn check_linked(
    program: &ast::Program,
    root_name: &str,
    loader: &mut dyn ModuleLoader,
) -> CheckResult {
    check_roots(&[(program, root_name, None)], loader, false, None)
}

/// [`check_linked`] для корня из нескольких файлов (§5.1).
pub fn check_linked_files(files: &[RootFile<'_>], loader: &mut dyn ModuleLoader) -> CheckResult {
    check_roots(&roots(files), loader, false, None)
}

/// [`check_linked_files`] в тестовом режиме (§14).
pub fn check_linked_tests(files: &[RootFile<'_>], loader: &mut dyn ModuleLoader) -> CheckResult {
    check_roots(&roots(files), loader, true, None)
}

/// What `okkama check` adds to a clean analysis (#1221): from the analysis, the index of the first root module,
/// each module's source and the loader, more warnings of the checked files.
pub type Inspect<'i> = dyn FnMut(
        &crate::analysis::Analysis<'_>,
        usize,
        &dyn Fn(usize) -> Option<SourceFile>,
        &mut dyn ModuleLoader,
    ) -> Vec<crate::analysis::SemanticError>
    + 'i;

/// [`check_linked_files`] (`test_mode`: [`check_linked_tests`]) whose analysis `inspect` reads too, once the
/// program has no error: `okkama check` validates literal Regex patterns so (`commands::regex`).
pub fn check_linked_inspected(
    files: &[RootFile<'_>],
    loader: &mut dyn ModuleLoader,
    test_mode: bool,
    inspect: &mut Inspect<'_>,
) -> CheckResult {
    check_roots(&roots(files), loader, test_mode, Some(inspect))
}

/// A lowering error as `okkama check` reports it. An internal error keeps the kind `okkama build` gives it,
/// "internal compiler error", and its bare text (#1143).
pub(crate) fn checked_lowering_error(module: usize, error: &LoweringError) -> crate::analysis::SemanticError {
    use crate::analysis::SemanticError;
    match error {
        LoweringError::Unsupported { .. } => SemanticError::unsupported(module, error.span(), error.message()),
        LoweringError::Invalid { .. } => SemanticError::invalid(module, error.span(), error.message()),
        LoweringError::Internal { .. } => SemanticError::internal(module, error.span(), error.message()),
    }
}

fn check_roots(
    roots: &[modules::Root<'_>],
    loader: &mut dyn ModuleLoader,
    test_mode: bool,
    inspect: Option<&mut Inspect<'_>>,
) -> CheckResult {
    let link_error = |error| match error {
        LinkError::Load(text) => Err(text),
        LinkError::Lowering { source, error } => Ok(vec![CheckError {
            source,
            error: crate::analysis::SemanticError::invalid(0, error.span(), error.message()),
        }]),
    };
    let programs = desugared(roots).map_err(link_error)?;
    let roots: Vec<modules::Root<'_>> = programs
        .iter()
        .zip(roots)
        .map(|(program, (_, name, source))| (program, *name, *source))
        .collect();
    let roots = roots.as_slice();
    let graph = modules::load_graph(roots, loader).map_err(link_error)?;
    let sources = modules::source_modules(&graph, roots);
    let first_root = graph.loaded.len();
    let analysis = crate::analysis::analyze_mode(sources, roots.len(), test_mode).map_err(|errors| {
        Ok(errors
            .into_iter()
            .map(|error| CheckError {
                source: source_of(&graph, roots, error.module),
                error,
            })
            .collect())
    })?;
    // A program that `okkama run` rejects at compile time is rejected here
    // too: lowering finds the specialization limit, infinite recursion and
    // what IR lowering does not support yet (#317).
    if let Err((module, error)) = lower_analyzed(&analysis, roots[0].0, Vec::new(), test_mode, Extent::Checked) {
        let error = checked_lowering_error(module, &error);
        return Err(Ok(vec![CheckError {
            source: source_of(&graph, roots, module),
            error,
        }]));
    }
    let inspected = match inspect {
        Some(inspect) => inspect(&analysis, first_root, &|module| source_of(&graph, roots, module), loader),
        None => Vec::new(),
    };
    Ok(analysis
        .warnings
        .into_iter()
        .chain(inspected)
        .filter(|warning| warning.module >= first_root)
        .map(|error| CheckError {
            source: source_of(&graph, roots, error.module),
            error,
        })
        .collect())
}

/// Анализ, затем lowering проверенной программы. Первой сообщается ошибка
/// программы, а не ограничение реализации (`Unsupported` — только если других нет).
fn lower_modules(
    modules: Vec<crate::analysis::SourceModule<'_>>,
    roots: usize,
    program: &ast::Program,
    imports: Vec<ir::Import>,
    test_mode: bool,
    goal: impl Into<Goal>,
) -> std::result::Result<(ir::Module, Vec<crate::analysis::SemanticError>), (usize, LoweringError)>
{
    let analysis = crate::analysis::analyze_mode(modules, roots, test_mode).map_err(|errors| {
        let first = errors
            .iter()
            .find(|error| !error.unsupported)
            .unwrap_or(&errors[0]);
        let error = if first.unsupported {
            LoweringError::unsupported(first.span, first.message.clone())
        } else {
            LoweringError::invalid(first.span, first.message.clone())
        };
        (first.module, error)
    })?;
    lower_analyzed(&analysis, program, imports, test_mode, goal)
}

/// #1475, when every body is lowered: each `okkama.closure.ready` gets the bound actions whose receiver it checks.
/// A check that cannot meet an unfinished object is removed: a role's, when no specialized object with `$pending`
/// does that role; an action value's, when no bound action of one was made. A program whose specialized objects
/// never hand out `self` keeps none.
fn settle_ready_checks(ctx: &ctx::Ctx<'_, '_>, functions: &mut [ir::Function]) {
    if !ctx.pending_receivers {
        return;
    }
    let pending_roles: std::collections::HashSet<_> = ctx
        .objects
        .iter()
        .filter(|object| object.pending.is_some())
        .flat_map(|object| ctx.reg.objects[object.decl.0].does.iter().map(|(role, _)| *role))
        .collect();
    // Per function: Some(keep) for a ready check, None otherwise.
    let checks: Vec<Option<bool>> = functions
        .iter()
        .map(|function| match function.intrinsic() {
            Some((name, _)) if name == ctx::CLOSURE_READY => Some(!ctx.ready_closures.is_empty()),
            Some((name, _)) if name == ctx::OBJECT_READY => Some(match function.values.first() {
                Some(ir::Type::Role(role)) => pending_roles.contains(&ctx.roles[role.0].decl),
                _ => true,
            }),
            _ => None,
        })
        .collect();
    for function in functions.iter_mut() {
        for attr in &mut function.attrs {
            if let ir::Attr::Intrinsic { name, helpers, .. } = attr
                && name == ctx::CLOSURE_READY
            {
                helpers.clone_from(&ctx.ready_closures);
            }
        }
        for block in &mut function.blocks {
            block.insts.retain(|inst| match &inst.kind {
                ir::InstKind::Call { func, .. } => checks[func.0] != Some(false),
                _ => true,
            });
        }
    }
}

/// What of the root files a module has.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Extent {
    /// Every declaration, with the OIR passes off: `okkama check` reads the errors only (#317).
    Checked,
    /// Every declaration: one program without its imports, and a build with tests.
    Whole,
    /// What `main` reaches, as of an imported module (#1933); every declaration when there is no `main`.
    Program,
}

/// What a module is made for.
#[derive(Clone, Copy)]
struct Goal {
    extent: Extent,
    /// For a debugger (#1863): a point before each statement, no OIR passes whatever the environment says, and a register
    /// for each value.
    debugger: bool,
}

impl From<Extent> for Goal {
    fn from(extent: Extent) -> Self {
        Self { extent, debugger: false }
    }
}

/// Lowers the tasks from `first` on, until bodies ask for no more.
fn lower_tasks(ctx: &mut ctx::Ctx<'_, '_>, first: usize) -> std::result::Result<Vec<ir::Function>, (usize, LoweringError)> {
    // Очередь растёт, пока тела запрашивают специализации и shorthand-формы.
    let mut functions = Vec::new();
    let mut next = first;
    while next < ctx.tasks.len() {
        let module = ctx.task_module(next);
        ctx.current = Some(next);
        let function = body::lower_task(ctx, ir::FuncId(next)).map_err(|error| (module, error))?;
        if let Some(message) = ctx.overflow.take() {
            return Err((module, LoweringError::invalid(function.span, message)));
        }
        functions.push(function);
        next += 1;
    }
    ctx.current = None;
    Ok(functions)
}

/// Вызов, который не может завершиться ничем, кроме рекурсии, — ошибка.
fn check_recursion(ctx: &ctx::Ctx<'_, '_>, functions: &[&ir::Function]) -> std::result::Result<(), (usize, LoweringError)> {
    let infinite = ir::recursion::infinite(functions);
    let Some(func) = infinite.first() else { return Ok(()) };
    let name = |id: &ir::FuncId| {
        // Without an overload number; a keyed variant as declared (#1643).
        format!("\"{}\"", okkama_runtime_core::failure::frame_name(&functions[id.0].symbol))
    };
    let others: Vec<String> = infinite.iter().filter(|other| *other != func).map(name).collect();
    let message = if others.is_empty() {
        format!("Infinite recursion: {} cannot complete without calling itself", name(func))
    } else {
        format!(
            "Infinite recursion: {} cannot complete without recursive calls through {}",
            name(func),
            others.join(", ")
        )
    };
    Err((ctx.task_module(func.0), LoweringError::invalid(functions[func.0].span, message)))
}

/// Lowering of an analysed program and the checks that only lowering can
/// make: the specialization limit, infinite recursion, an invalid IR.
fn lower_analyzed(
    analysis: &crate::analysis::Analysis<'_>,
    program: &ast::Program,
    imports: Vec<ir::Import>,
    test_mode: bool,
    goal: impl Into<Goal>,
) -> std::result::Result<(ir::Module, Vec<crate::analysis::SemanticError>), (usize, LoweringError)>
{
    let root = analysis.registry.entry_module;
    let Goal { extent, debugger } = goal.into();
    let optimize = extent != Extent::Checked;
    let debugger = debugger || optimize && Passes::spec().0.trim() == DEBUGGER;
    let mut ctx = ctx::Ctx::new(&analysis.registry, &analysis.bodies);
    ctx.points = debugger;
    let reached = extent == Extent::Program && !test_mode && ctx.collect_entry();
    if !reached {
        ctx.collect().map_err(|error| (root, error))?;
    }
    if test_mode {
        ctx.collect_tests();
    }
    let mut functions = lower_tasks(&mut ctx, 0)?;
    settle_ready_checks(&ctx, &mut functions);
    check_once_lets(&ctx, &functions.iter().collect::<Vec<_>>())?;
    futures::take_unique(&mut ctx, &mut functions);
    futures::own_awaited_temporaries(&mut functions);
    settle_where_needed(&mut ctx, &mut functions);
    let owners: Vec<usize> = (0..functions.len()).map(|index| ctx.task_module(index)).collect();
    let mut module = ctx.module(program, imports, functions);
    module.debug.function_modules = owners;
    module.debug.debugger = debugger;
    module.debug.bindings = std::mem::take(&mut ctx.bindings);
    check_recursion(&ctx, &module.functions.iter().collect::<Vec<_>>())?;
    if reached {
        // What `main` does not reach is no part of the module, but its errors are the program's.
        ctx.collect().map_err(|error| (root, error))?;
        let unused = lower_tasks(&mut ctx, module.functions.len())?;
        if !unused.is_empty() {
            let all: Vec<&ir::Function> = module.functions.iter().chain(&unused).collect();
            check_once_lets(&ctx, &all)?;
            check_recursion(&ctx, &all)?;
        }
    }
    // One census serves the untracking below and the statics pass: neither reads the region operations it changes.
    // `okkama check` builds no code, and a track of a borrowed result changes nothing, so it skips both.
    let mut census = None;
    if optimize {
        untrack_borrowed_results(&mut module, &mut census);
    }
    let passes = if optimize && !debugger { Passes::from_env() } else { Passes { enabled: Some(Vec::new()), sabotage: false, param_adopts: false } };
    dev_ir("ir lowered", &module);
    let param_adopts_removed = passes.elide_param_adopts(&mut module);
    // Resources that live and die in one scope are destroyed directly, without regions (#909 2b); the pass removes
    // the regions it empties itself (#1093).
    if passes.on("statics") {
        let _span = okkama_devtrace::span!("lower", "pass statics");
        ir::statics::make_static(&mut module, census.take());
    }
    // Регионы, которые ничем не владеют, не открываются и не закрываются.
    // Раньше хвостовых вызовов: в программе с `destroy` пустой `region.leave`
    // после вызова иначе оставляет его вызовом (#285).
    if passes.on("regions") {
        let _span = okkama_devtrace::span!("lower", "pass regions");
        ir::regions::elide_unused_regions(&mut module);
    }
    // Хвостовая рекурсия исполняется циклом на всех движках.
    if passes.on("tail-calls") {
        let _span = okkama_devtrace::span!("lower", "pass tail-calls");
        ir::recursion::eliminate_tail_calls(&mut module);
    }
    // #1514: a cap's projections are direct calls of the owner, which `inline` then sees as accessors.
    if passes.on("caps") {
        let _span = okkama_devtrace::span!("lower", "pass caps");
        ir::caps::resolve_caps(&mut module);
    }
    // #1112: small leaf callees that cannot fail are inlined, so that constructors, successors and accessors meet
    // in one function (after tail-calls: self-recursion is a loop already, and regions are elided).
    if passes.on("inline") {
        let _span = okkama_devtrace::span!("lower", "pass inline");
        ir::inline::inline_leaves(&mut module);
    }
    // #1112: plain objects that never leave the function are their fields: no allocation.
    if passes.on("scalars") {
        let _span = okkama_devtrace::span!("lower", "pass scalars");
        ir::scalars::replace_scalars(&mut module);
    }
    // Constant arithmetic is computed once, exactly, at build time; a quotient only truncated is a whole division.
    if passes.on("fold") {
        ir::quotients::whole_quotients(&mut module);
        ir::fold::fold_constants(&mut module);
    }
    // Константы циклов вычисляются один раз, в ближайшем внешнем доминаторе
    // цикла, а не во входном блоке функции (#239).
    if passes.on("hoist") {
        ir::hoist::hoist_loop_constants(&mut module);
    }
    // `undef`, которые никто не читает (от убранных регионов и блоков), — тоже.
    // Затем пропускаются пустые блоки-трамплины: блок, где остался лишь такой
    // `undef` убранного `region.enter`, пуст только после этого (#292).
    // Удалённые блоки могли быть единственными читателями других `undef`.
    for function in &mut module.functions {
        // Constants nobody reads any more: the operands of folded arithmetic.
        if passes.on("dce") {
            ir::cfg::drop_dead_constants(function);
        }
        if passes.on("undef") {
            ir::cfg::drop_unread_undef(function);
        }
        if passes.on("jumps") {
            let threaded = ir::cfg::thread_jumps(function);
            let merged = ir::cfg::merge_blocks(function);
            if (threaded || merged) && passes.on("undef") {
                ir::cfg::drop_unread_undef(function);
            }
        }
    }
    if passes.sabotage {
        sabotage_int_add(&mut module, analysis.registry.root_start);
    }
    dev_ir("ir after passes", &module);
    verify_lowered(&module, program.span, verify_ownership()).map_err(|error| (root, error))?;
    crate::host::dev_output("OKKAMA_OWNERSHIP_REPORT", || {
        let mut report = ir::ownership::analyze(&module);
        report.record_param_adopts(&param_adopts_removed);
        report.to_json()
    });
    Ok((module, analysis.warnings.clone()))
}

/// Редактор (`okkama lsp`): разбор корня, загрузка импортов и мягкий анализ.
/// Диагностики — все ошибки и предупреждения корня (ошибки импортированных
/// модулей — в их файлах), символы и структура — для корня. `test_mode` —
/// корень с тестами: тела тестов тоже проверяются (§14).
pub fn inspect(
    source: &SourceFile,
    loader: &mut dyn ModuleLoader,
    test_mode: bool,
) -> crate::ide::Inspection {
    inspect_parsed(source, None, loader, test_mode)
}

/// Documentation uses the import graph and declaration registry, without
/// checking bodies or generating code (#513).
pub(crate) fn document(
    source: &SourceFile,
    loader: &mut dyn ModuleLoader,
) -> std::result::Result<crate::doc::Documentation, String> {
    let options = crate::syntax::ParseOptions {
        mode: crate::syntax::ParseMode::Production,
        ..crate::syntax::ParseOptions::default()
    };
    let mut program = crate::syntax::parse(source, &options).map_err(|errors| {
        format!("{}: does not parse: {}", source.name(), errors.first().map(|error| error.message.as_str()).unwrap_or_default())
    })?;
    std_paths::desugar(&mut program).map_err(|error| error.message().to_string())?;
    let roots = [(&program, source.name(), Some(source))];
    let graph = modules::load_graph(&roots, loader).map_err(|error| match error {
        LinkError::Load(message) => message,
        LinkError::Lowering { error, .. } => error.message().to_string(),
    })?;
    let files: Vec<_> = graph.loaded.iter().map(|loaded| loaded.source.clone())
        .chain(std::iter::once(source.clone())).collect();
    let registry = crate::analysis::registry::Registry::build(modules::source_modules(&graph, &roots));
    Ok(crate::doc::Documentation::new(&registry, &files, loader))
}

/// [`inspect`] of a file the caller has already parsed (#472): `parsed` must
/// be the parse `test_mode` asks for -- the full grammar when testing, the
/// production one otherwise. A full parse of a file without `test` or `fake`
/// items is also its production parse, since only their bodies differ.
pub fn inspect_parsed(
    source: &SourceFile,
    parsed: Option<crate::syntax::ast::Program>,
    loader: &mut dyn ModuleLoader,
    test_mode: bool,
) -> crate::ide::Inspection {
    inspect_stages(std::slice::from_ref(source), 0, vec![parsed], loader, test_mode, None)
}

/// [`inspect_parsed`] for `okkama lint` (#1337): when the analysis has no error, the stages `okkama check` runs
/// after it run on the same analysis, as in [`check_linked_inspected`]: lowering (the specialization limit,
/// infinite recursion, what lowering does not support) and `late` (check's literal Regex patterns). Their error
/// or the root's warnings join the diagnostics; no second parse or analysis. The files are those of a module, as in
/// [`inspect_module`] (#1640).
pub fn inspect_checked(
    sources: &[SourceFile],
    checked: usize,
    parsed: Vec<Option<crate::syntax::ast::Program>>,
    loader: &mut dyn ModuleLoader,
    test_mode: bool,
    late: &mut Inspect<'_>,
) -> crate::ide::Inspection {
    inspect_stages(sources, checked, parsed, loader, test_mode, Some(late))
}

/// [`inspect_parsed`] of file `checked` of a module that spans the files `sources` (§5.1, #1399), as `okkama
/// check` takes them: one declaration space, each file with its own imports. `parsed` has one entry per file
/// (`None`: parse it here). Symbols, outline and lint are the checked file's; diagnostics are every file's, each
/// in its file. A module with a file that does not parse is not analysed for symbols: the file's syntax errors are
/// in it, and the checked file keeps the lint findings of its declarations that parsed (#1641).
pub fn inspect_module(
    sources: &[SourceFile],
    checked: usize,
    parsed: Vec<Option<crate::syntax::ast::Program>>,
    loader: &mut dyn ModuleLoader,
    test_mode: bool,
) -> crate::ide::Inspection {
    inspect_stages(sources, checked, parsed, loader, test_mode, None)
}

/// The programs as the mode compiles them: with their tests as code, or without them.
fn pruned(programs: Vec<crate::syntax::ast::Program>, test_mode: bool) -> Vec<crate::syntax::ast::Program> {
    use crate::syntax::prune;
    let prune = if test_mode { prune::desugar_test_items } else { prune::strip_test_items };
    programs.into_iter().map(prune).collect()
}

/// The lint findings of `sources[checked]` in a module with syntax errors (#1641): `programs` holds each file's
/// declarations that parsed. The analysis's own errors are not reported, since what they miss may be in the damaged
/// text, and neither is an import that does not load: once the text parses, both are said as ever.
fn intact_findings(
    sources: &[SourceFile],
    checked: usize,
    programs: Vec<crate::syntax::ast::Program>,
    loader: &mut dyn ModuleLoader,
    test_mode: bool,
) -> Vec<crate::ide::Diagnostic> {
    let mut programs = pruned(programs, test_mode);
    if programs.iter_mut().any(|program| std_paths::desugar(program).is_err()) {
        return Vec::new();
    }
    let roots: Vec<modules::Root<'_>> =
        programs.iter().zip(sources).map(|(program, file)| (program, file.name(), Some(file))).collect();
    let Ok(graph) = modules::load_graph(&roots, loader) else {
        return Vec::new();
    };
    let files: Vec<SourceFile> =
        graph.loaded.iter().map(|loaded| loaded.source.clone()).chain(sources.iter().cloned()).collect();
    let root = graph.loaded.len() + checked;
    let modules = modules::source_modules(&graph, &roots);
    let (registry, bodies) = crate::analysis::analyze_lenient(modules, sources.len(), test_mode);
    crate::ide::lint_intact(&registry, &bodies, &files, root, loader)
}

fn inspect_stages(
    sources: &[SourceFile],
    checked: usize,
    mut parsed: Vec<Option<crate::syntax::ast::Program>>,
    loader: &mut dyn ModuleLoader,
    test_mode: bool,
    late: Option<&mut Inspect<'_>>,
) -> crate::ide::Inspection {
    use crate::ide::{Diagnostic, Edit, Inspection, LineIndex, Severity};
    use crate::syntax::{self, ParseMode, ParseOptions};

    let source = &sources[checked];
    parsed.resize_with(sources.len(), || None);
    let lines = LineIndex::new(source.text());
    let options = ParseOptions {
        mode: if test_mode {
            ParseMode::Full
        } else {
            ParseMode::Production
        },
        ..ParseOptions::default()
    };
    // Every syntax error at once (#47): the file's own, as diagnostics in it.
    let syntax_errors = |file: &SourceFile, recovered: &crate::syntax::parser::Recovered| -> Vec<Diagnostic> {
        let lines = LineIndex::new(file.text());
        recovered
            .diagnostics
            .iter()
            .map(|found| Diagnostic {
                path: file.name().to_string(),
                range: lines.range(found.span),
                severity: Severity::Error,
                message: found.message.clone(),
                code: Some(found.kind.as_str().to_string()),
                unnecessary: false,
                fix: Edit::of(found.fix.as_ref(), &lines),
            })
            .collect()
    };
    let mut inspection = Inspection::default();
    let parsed_checked = match parsed[checked].take().map_or_else(|| syntax::parse(source, &options).ok(), Some) {
        Some(program) => {
            inspection.parsed = true;
            program
        }
        None => {
            // Every syntax error at once, and the outline of the declarations that parsed (#47); only those go on
            // to analysis, for their lint findings (#1641).
            let recovered = syntax::parse_recovering(source, &options);
            inspection.diagnostics = syntax_errors(source, &recovered);
            let Some(program) = recovered.program else {
                return inspection;
            };
            program
        }
    };
    inspection.outline = crate::ide::outline(&parsed_checked, &lines);
    // The module's other files (#1399): one that does not parse adds its errors, and its declarations that parsed.
    let mut damaged = !inspection.parsed;
    let mut parsed_checked = Some(parsed_checked);
    let mut programs = Vec::with_capacity(sources.len());
    for (index, file) in sources.iter().enumerate() {
        let program = if index == checked {
            parsed_checked.take()
        } else {
            parsed[index].take().map_or_else(|| syntax::parse(file, &options).ok(), Some)
        };
        match program {
            Some(program) => programs.push(program),
            None => {
                let recovered = syntax::parse_recovering(file, &options);
                inspection.diagnostics.extend(syntax_errors(file, &recovered));
                damaged = true;
                programs.extend(recovered.program);
            }
        }
    }
    if programs.len() < sources.len() {
        return inspection;
    }
    if damaged {
        inspection.diagnostics.extend(intact_findings(sources, checked, programs, loader, test_mode));
        return inspection;
    }
    programs = pruned(programs, test_mode);
    for (program, file) in programs.iter_mut().zip(sources) {
        if let Err(error) = std_paths::desugar(program) {
            inspection.diagnostics.push(Diagnostic {
                path: file.name().to_string(),
                range: LineIndex::new(file.text()).range(error.span()),
                severity: Severity::Error,
                message: error.message().to_string(),
                code: None,
                unnecessary: false,
                fix: None,
            });
        }
    }
    if !inspection.diagnostics.is_empty() {
        return inspection;
    }
    let program = &programs[checked];
    let roots: Vec<modules::Root<'_>> = programs
        .iter()
        .zip(sources)
        .map(|(program, file)| (program, file.name(), Some(file)))
        .collect();
    let graph = match modules::load_graph(&roots, loader) {
        Ok(graph) => graph,
        Err(LinkError::Load(text)) => {
            let span = program
                .imports
                .first()
                .map_or(Span::empty(0), |import| import.span);
            inspection.diagnostics.push(Diagnostic {
                path: source.name().to_string(),
                range: lines.range(span),
                severity: Severity::Error,
                message: text.trim_end().to_string(),
                code: None,
                unnecessary: false,
                fix: None,
            });
            return inspection;
        }
        Err(LinkError::Lowering {
            source: file,
            error,
        }) => {
            let file = file.unwrap_or_else(|| source.clone());
            inspection.diagnostics.push(Diagnostic {
                path: file.name().to_string(),
                range: LineIndex::new(file.text()).range(error.span()),
                severity: Severity::Error,
                message: error.message().to_string(),
                code: None,
                unnecessary: false,
                fix: None,
            });
            return inspection;
        }
    };
    let files: Vec<SourceFile> = graph
        .loaded
        .iter()
        .map(|loaded| loaded.source.clone())
        .chain(sources.iter().cloned())
        .collect();
    // The module's files come last, in the order given; warnings are theirs.
    let first_root = graph.loaded.len();
    let root = first_root + checked;
    let modules = modules::source_modules(&graph, &roots);
    let (registry, bodies) = crate::analysis::analyze_lenient(modules, sources.len(), test_mode);
    let mut indexes: std::collections::HashMap<usize, LineIndex<'_>> =
        std::collections::HashMap::new();
    let mut report = |error: &crate::analysis::SemanticError, severity: Severity| {
        let Some(file) = files.get(error.module) else {
            return;
        };
        let lines = indexes
            .entry(error.module)
            .or_insert_with(|| LineIndex::new(file.text()));
        let (range, fix) = (lines.range(error.span), Edit::of(error.fix.as_ref(), lines));
        let message = if error.unsupported {
            format!("analysis limitation: {}", error.message)
        } else {
            error.message.clone()
        };
        inspection.diagnostics.push(Diagnostic {
            path: file.name().to_string(),
            range,
            severity,
            message,
            code: None,
            unnecessary: false,
            fix,
        });
    };
    for error in &registry.errors {
        report(error, Severity::Error);
    }
    for warning in registry
        .warnings
        .iter()
        .filter(|warning| warning.module >= first_root)
    {
        report(warning, Severity::Warning);
    }
    // #1337: check's later stages on this analysis, only without an error, as check runs them.
    let (registry, bodies) = match late {
        Some(late) if registry.errors.is_empty() => {
            let analysis = crate::analysis::Analysis { registry, bodies, warnings: Vec::new() };
            match lower_analyzed(&analysis, program, Vec::new(), test_mode, Extent::Checked) {
                Err((module, error)) => report(&checked_lowering_error(module, &error), Severity::Error),
                Ok(_) => {
                    let found = late(&analysis, first_root, &|module| files.get(module).cloned(), loader);
                    for warning in found.iter().filter(|warning| warning.module >= first_root) {
                        report(warning, Severity::Warning);
                    }
                }
            }
            (analysis.registry, analysis.bodies)
        }
        _ => (registry, bodies),
    };
    inspection
        .diagnostics
        .extend(crate::ide::lint(&registry, &bodies, source, root));
    let index = crate::ide::build(&registry, &bodies, &files, root, loader);
    inspection.diagnostics.extend(index.diagnostics);
    inspection.symbols = index.symbols;
    inspection.selector_aliases = index.selector_aliases;
    inspection.key_actions = index.key_actions;
    inspection.members = index.members;
    inspection.scopes = index.scopes;
    inspection.globals = index.globals;
    inspection.analysed = true;
    inspection
}

/// A closure or cap-field call's result is tracked in its scope like any call's (#1099), but only a new identity
/// needs it: the ownership census (`ir::ownership`, the same answer the linearity check uses) says which results
/// are. A track right after a `call.fn` or `call.cap` whose result the census reports as no creation (a cap field
/// reading its owner, a closure returning its argument or a capture) goes: that identity has its owner already.
/// The census runs only when such a track exists; it is left in `census` for the statics pass.
fn untrack_borrowed_results(module: &mut ir::Module, census: &mut Option<ir::ownership::Report>) {
    let tracked_after = |block: &ir::Block, at: usize| match (&block.insts[at], block.insts.get(at + 1)) {
        (
            ir::Inst { result: Some(value), kind: ir::InstKind::CallFn { .. } | ir::InstKind::CallCap { .. }, .. },
            Some(ir::Inst { kind: ir::InstKind::RegionTrack { value: tracked, .. }, .. }),
        ) if tracked == value => Some(*value),
        _ => None,
    };
    let any = module.functions.iter().flat_map(|function| &function.blocks)
        .any(|block| (0..block.insts.len()).any(|at| tracked_after(block, at).is_some()));
    if !any {
        return;
    }
    let report = census.get_or_insert_with(|| ir::ownership::analyze(module));
    let made: Vec<std::collections::HashSet<usize>> = report.functions.iter()
        .map(|found| found.creations.iter().map(|creation| creation.value).collect())
        .collect();
    let mut untracked = 0u64;
    for (function, made) in module.functions.iter_mut().zip(&made) {
        for block in &mut function.blocks {
            let mut at = 0;
            while at < block.insts.len() {
                if let Some(value) = tracked_after(block, at)
                    && !made.contains(&value.0)
                {
                    block.insts.remove(at + 1);
                    untracked += 1;
                }
                at += 1;
            }
        }
    }
    okkama_devtrace::count!("lower", "borrowed closure and cap results untracked", untracked);
}

fn verify_lowered(module: &ir::Module, span: Span, ownership: bool) -> Result<()> {
    // Invalid output is a compiler failure, never a rejected fuzz input.
    if let Err(error) = ir::verify(module) {
        // Preserve rejected IR for diagnostics.
        crate::host::dev_output("OKKAMA_DUMP_INVALID_IR", || module.to_string());
        return Err(LoweringError::internal(
            span,
            format!("lowering produced invalid IR: {error}"),
        ));
    }
    // #910: the ownership linearity check, in debug builds and, in an optimized build too, with
    // OKKAMA_VERIFY_OWNERSHIP=1; packaged releases (`--cfg okkama_release`) compile it out (#1073).
    if ownership {
        let _span = okkama_devtrace::span!("lower", "linearity check");
        if let Err(error) = ir::linearity::check(module) {
            crate::host::dev_output("OKKAMA_DUMP_INVALID_IR", || module.to_string());
            return Err(LoweringError::internal(span, error));
        }
    }
    Ok(())
}

/// Whether the ownership linearity check runs (#910): debug builds (tests, CI) and `OKKAMA_VERIFY_OWNERSHIP=1`
/// in any build but a packaged release (`--cfg okkama_release`).
fn verify_ownership() -> bool {
    if cfg!(okkama_release) {
        return false;
    }
    cfg!(debug_assertions) || crate::env_switch::enabled("OKKAMA_VERIFY_OWNERSHIP")
}

/// The environment that changes what a build produces (#1087): `okkama env` names each one that is set, and
/// Blade's build stamp records it, so changing one builds again. A variable the compiler reads only to check,
/// report, profile or dump (`OKKAMA_VERIFY_OWNERSHIP`, `OKKAMA_CHECK_REGISTERS`, `OKKAMA_PROFILE_REGISTERS`,
/// `OKKAMA_OWNERSHIP_REPORT`, `OKKAMA_DUMP_INVALID_IR`) leaves the output as it is and is not here;
/// `build_environment_tests` keeps every variable the compiler reads in one of the two lists.
pub const BUILD_ENVIRONMENT: [&str; 2] = ["OKKAMA_IR_PASSES", "OKKAMA_OWNERSHIP_PROTOTYPE"];

/// The IR passes of a build (H-09): `OKKAMA_IR_PASSES` is `all` (the
/// default), `none` or a comma list of the names in [`PASSES`] (`statics`, `regions`, `tail-calls`, `inline`,
/// `scalars`, `fold`, `hoist`, `dce`, `undef`, `jumps`). Every engine runs the passed OIR, so only a run with the
/// passes off shows whether a pass changed meaning; the release gate runs the
/// IR conformance suite both ways. `sabotage-int-add` turns the first `int.add` of a runnable
/// function into `int.sub` (a dead body only as a fallback, #1207) — a self-test that the check
/// catches a wrong pass, never for real builds.
struct Passes {
    enabled: Option<Vec<String>>,
    sabotage: bool,
    param_adopts: bool,
}

/// The IR passes in pipeline order.
pub const PASSES: [&str; 11] = ["statics", "regions", "tail-calls", "caps", "inline", "scalars", "fold", "hoist", "dce", "undef", "jumps"];

/// The pass list that builds as for a debugger ([`lower_linked_debug`], #1863): the tests run the whole corpus so.
const DEBUGGER: &str = "debugger";

static SELECTED: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

thread_local! {
    /// The passes of lowerings on this thread only (`with_passes`), ahead of `select_passes` and the environment.
    static THREAD_PASSES: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Run `f` with the IR passes `spec` (as `OKKAMA_IR_PASSES`) for lowerings on this thread only: a test that looks
/// at one stage's output without changing the passes of tests running beside it.
pub fn with_passes<T>(spec: &str, f: impl FnOnce() -> T) -> T {
    let previous = THREAD_PASSES.with(|passes| passes.replace(Some(spec.to_string())));
    let result = f();
    THREAD_PASSES.with(|passes| *passes.borrow_mut() = previous);
    result
}

/// Select the IR passes of later lowerings in this process, as
/// `OKKAMA_IR_PASSES` does (`okkama ir --passes`, `--after`).
pub fn select_passes(spec: &str) {
    *SELECTED.write().expect("pass selection") = Some(spec.to_string());
}

/// The names of a pass list (`OKKAMA_IR_PASSES`, `okkama ir --passes`) that select nothing: neither a pass nor
/// `all`, `none`, `debugger` or the test-only `sabotage-int-add`. A misspelt pass would be left out silently and weaken a
/// passes-on/off comparison (#999), so `okkama ir --passes` refuses them and lowering warns about them.
pub fn unknown_passes(spec: &str) -> Vec<&str> {
    spec.split(',').map(str::trim)
        .filter(|name| !name.is_empty() && !PASSES.contains(name) && !matches!(*name, "all" | "none" | DEBUGGER | "sabotage-int-add"))
        .collect()
}

/// The warning about the unknown names of `spec`, which came from `origin` (#1044): the variable, or the API
/// call that selected the passes.
fn unknown_passes_warning(spec: &str, origin: &str) -> Option<String> {
    let unknown = unknown_passes(spec);
    (!unknown.is_empty()).then(|| format!("{origin}: unknown pass {} (known: all, none, {})", unknown.join(", "), PASSES.join(", ")))
}

impl Passes {
    /// What selects the passes, and where it came from.
    fn spec() -> (String, &'static str) {
        match THREAD_PASSES.with(|passes| passes.borrow().clone()) {
            Some(spec) => (spec, "lowering::with_passes"),
            None => match SELECTED.read().expect("pass selection").clone() {
                Some(spec) => (spec, "lowering::select_passes"),
                None => (std::env::var("OKKAMA_IR_PASSES").unwrap_or_default(), "OKKAMA_IR_PASSES"),
            },
        }
    }

    fn from_env() -> Self {
        let (spec, origin) = Self::spec();
        if let Some(warning) = unknown_passes_warning(&spec, origin) {
            static WARNED: std::sync::Once = std::sync::Once::new();
            WARNED.call_once(|| eprintln!("{warning}"));
        }
        Self::from_spec(&spec, std::env::var("OKKAMA_OWNERSHIP_PROTOTYPE").ok().as_deref())
    }

    fn from_spec(spec: &str, prototype: Option<&str>) -> Self {
        let mut names: Vec<String> = spec.split(',').map(|name| name.trim().to_string()).filter(|name| !name.is_empty()).collect();
        let sabotage = names.iter().any(|name| name == "sabotage-int-add");
        names.retain(|name| name != "sabotage-int-add");
        // `none` names no pass, so every pass is off.
        let enabled = (!names.is_empty() && !names.iter().any(|name| name == "all")).then_some(names);
        // Separate from the default pass list; only an explicit opt-in enables it (#555).
        let param_adopts = crate::env_switch::value_enabled(prototype.map(std::ffi::OsStr::new));
        Self { enabled, sabotage, param_adopts }
    }

    fn elide_param_adopts(&self, module: &mut ir::Module) -> Vec<usize> {
        let mut removed = Vec::new();
        if self.param_adopts {
            ir::param_adopts::elide_param_adopts(module, &mut removed);
        }
        removed
    }

    fn on(&self, pass: &str) -> bool {
        self.enabled.as_ref().is_none_or(|names| names.iter().any(|name| name == pass))
    }
}

/// Development instrumentation of Sparrow's pipeline (OKKAMA_DEV=lower[:function][,dump]): the module's size and
/// its region operations by kind after a stage, and each function's text.
fn dev_ir(stage: &'static str, module: &ir::Module) {
    static GATE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("lower");
    if !GATE.on() {
        return;
    }
    let mut instructions = 0u64;
    let mut regions: std::collections::BTreeMap<&'static str, u64> = Default::default();
    for function in &module.functions {
        let mut ops = 0u64;
        for block in &function.blocks {
            instructions += block.insts.len() as u64;
            for inst in &block.insts {
                if matches!(inst.kind, ir::InstKind::ResourcePin { .. } | ir::InstKind::ResourceLeave { .. }
                    | ir::InstKind::ResourceUnwind { .. } | ir::InstKind::ResourceSettle { .. }
                    | ir::InstKind::ResourceSettleUnwind { .. })
                {
                    *regions.entry("resource (static)").or_default() += 1;
                    ops += 1;
                    continue;
                }
                let kind = match &inst.kind {
                    ir::InstKind::RegionEnter => "region.enter",
                    ir::InstKind::RegionAdopt { .. } => "region.adopt",
                    ir::InstKind::RegionTrack { .. } => "region.track",
                    ir::InstKind::RegionTransfer { .. } => "region.transfer",
                    ir::InstKind::RegionLeave { .. } => "region.leave",
                    ir::InstKind::RegionUnwind { .. } => "region.unwind",
                    ir::InstKind::RegionSettle { .. } => "region.settle",
                    _ => continue,
                };
                *regions.entry(kind).or_default() += 1;
                ops += 1;
            }
        }
        // #912: region and static-resource operations per function.
        if ops > 0 && GATE.on_for(&function.symbol) {
            okkama_devtrace::count("lower", &format!("{stage}: ownership ops in {}", function.symbol), ops);
        }
        if GATE.dumps_for(&function.symbol) {
            okkama_devtrace::dump(stage, &function.symbol, &ir::print::function_text(module, function));
        }
    }
    okkama_devtrace::count("lower", &format!("{stage}: functions"), module.functions.len() as u64);
    okkama_devtrace::count("lower", &format!("{stage}: instructions"), instructions);
    for (kind, count) in regions {
        okkama_devtrace::count("lower", &format!("{stage}: {kind}"), count);
    }
}

/// The deliberately wrong pass of `OKKAMA_IR_PASSES=sabotage-int-add`: the first `int.add` of a function the
/// program can still run becomes `int.sub`. #1207: after `inline` a callee's own body may be dead (every call to it
/// was copied into its callers), and corrupting it changed nothing the suite could see; a dead body is the last
/// resort only.
fn sabotage_int_add(module: &mut ir::Module, first_root: usize) {
    let live = runnable_functions(module);
    // The program's own functions first: code of an imported module may be reachable and still not run.
    let own = |f: &usize| module.debug.function_modules.get(*f).is_none_or(|owner| *owner >= first_root);
    let all = || 0..module.functions.len();
    let order = all().filter(|f| live[*f] && own(f)).chain(all().filter(|f| live[*f] && !own(f))).chain(all().filter(|f| !live[*f]));
    for index in order.collect::<Vec<_>>() {
        for block in &mut module.functions[index].blocks {
            for inst in &mut block.insts {
                if let ir::InstKind::IntBinary { op: op @ ir::IntBinaryOp::Add, .. } = &mut inst.kind {
                    *op = ir::IntBinaryOp::Sub;
                    return;
                }
            }
        }
    }
}

/// The functions reachable through direct calls and closures from what the runtime starts: the entry, the tests,
/// object tables (role slots, destroy, field defaults, caps), module constants and intrinsic helpers.
fn runnable_functions(module: &ir::Module) -> Vec<bool> {
    let mut roots: Vec<usize> = module.entry.iter().map(|f| f.0).collect();
    roots.extend(module.tests.iter().flatten().map(|(_, f)| f.0));
    for object in &module.objects {
        roots.extend(object.does.iter().flat_map(|witness| witness.slots.iter().map(|f| f.0)));
        roots.extend(object.destroy.iter().map(|f| f.0));
        roots.extend(object.fields.iter().filter_map(|field| field.default.map(|f| f.0)));
    }
    roots.extend(module.caps.iter().flat_map(|cap| cap.fields.iter().map(|(_, f)| f.0)));
    roots.extend(module.globals.iter().map(|global| global.init.0));
    roots.extend(module.functions.iter().flat_map(|function| function.intrinsic_helpers().iter().map(|f| f.0)));
    let mut live = vec![false; module.functions.len()];
    while let Some(index) = roots.pop() {
        if index >= live.len() || std::mem::replace(&mut live[index], true) {
            continue;
        }
        for inst in module.functions[index].blocks.iter().flat_map(|block| &block.insts) {
            if let ir::InstKind::Call { func, .. } | ir::InstKind::FnClosure { func, .. } = &inst.kind {
                roots.push(func.0);
            }
        }
    }
    live
}

#[cfg(test)]
mod param_adopts_tests {
    use super::*;

    #[test]
    fn prototype_off_keeps_printed_oir_byte_identical() {
        // Without the static pass (#909 2b), which would take the local resource's adopt for itself.
        let source = SourceFile::new("test.ok", "module app v1.0.0; \
            object Res { Res(); read() is int { 1; } destroy {} } \
            main() is int { let r = Res(); r.read(); }").expect("source");
        let program = crate::syntax::parse(&source, &crate::syntax::ParseOptions::default()).expect("parse");
        let module = with_passes("regions,tail-calls,fold,hoist,undef,jumps", || lower_program(&program)).expect("lower");
        let before = module.to_string();
        for switch in [None, Some("0"), Some("false"), Some("OFF"), Some("No"), Some("")] {
            for spec in ["", "all", "none", "param-adopts"] {
                let passes = Passes::from_spec(spec, switch);
                let mut after = module.clone();
                assert!(passes.elide_param_adopts(&mut after).is_empty());
                assert_eq!(after.to_string().as_bytes(), before.as_bytes());
            }
        }
        assert!(!PASSES.contains(&"param-adopts"));
        for switch in ["1", "true", "ON", "yes", "anything"] {
            let mut enabled = module.clone();
            assert!(Passes::from_spec("all", Some(switch)).elide_param_adopts(&mut enabled).iter().sum::<usize>() > 0);
            ir::verify(&enabled).expect("prototype verifies");
        }
    }
}


#[cfg(test)]
mod pass_list_tests {
    use super::*;

    /// #1044: the warning names where the list came from, and only names that select nothing.
    #[test]
    fn an_unknown_pass_is_named_with_the_origin_of_its_list() {
        assert_eq!(unknown_passes(" fold , hoistt,,all,none,sabotage-int-add,dce2"), ["hoistt", "dce2"]);
        assert!(unknown_passes("").is_empty());
        assert!(unknown_passes(&PASSES.join(",")).is_empty());
        assert_eq!(unknown_passes_warning("fold,hoistt", "OKKAMA_IR_PASSES").as_deref(),
            Some("OKKAMA_IR_PASSES: unknown pass hoistt (known: all, none, statics, regions, tail-calls, caps, inline, scalars, fold, hoist, dce, undef, jumps)"));
        assert!(unknown_passes_warning("fold,hoistt", "lowering::select_passes").unwrap().starts_with("lowering::select_passes: unknown pass hoistt "));
        assert_eq!(unknown_passes_warning("all", "OKKAMA_IR_PASSES"), None);
    }
}

#[cfg(test)]
mod internal_error_tests {
    use super::*;

    fn module(text: &str) -> ir::Module {
        let source = SourceFile::new("test.ok", text).unwrap();
        let ast = syntax_program(&source);
        with_passes("all", || lower_program(&ast)).unwrap()
    }

    fn syntax_program(source: &SourceFile) -> ast::Program {
        crate::syntax::parse(source, &crate::syntax::ParseOptions::default()).unwrap()
    }

    #[test]
    fn invalid_oir_is_an_internal_error() {
        let mut module = module(include_str!("../../../../fuzz/seeds/sum.ok"));
        verify_lowered(&module, module.span, true).unwrap();
        // Mutation: an undefined return operand in otherwise valid lowering.
        module.functions[0].blocks[0].term.kind = ir::TermKind::Ret(Some(ir::ValueId(usize::MAX)));
        let error = verify_lowered(&module, module.span, true).unwrap_err();
        assert!(matches!(error, LoweringError::Internal { .. }), "{error:?}");
        assert!(error.message().contains("lowering produced invalid IR"));
        assert!(std::panic::catch_unwind(|| crate::fuzz_lowering_policy::accepted(Err(error))).is_err());
    }

    #[test]
    fn missing_resource_close_is_an_internal_error() {
        let mut module = module("module app; object R { R(); destroy {} } main() is int { let r = R(); 0; }");
        let mut removed = 0;
        for function in &mut module.functions {
            for block in &mut function.blocks {
                block.insts.retain(|inst| {
                    let close = matches!(inst.kind, ir::InstKind::ResourceLeave { .. } | ir::InstKind::RegionLeave { .. });
                    removed += usize::from(close);
                    !close
                });
            }
        }
        assert!(removed > 0);
        ir::verify(&module).expect("only linearity is broken");
        let error = verify_lowered(&module, module.span, true).unwrap_err();
        assert!(matches!(error, LoweringError::Internal { .. }), "{error:?}");
        assert!(error.message().contains("may still be open"), "{error}");
        assert!(std::panic::catch_unwind(|| crate::fuzz_lowering_policy::accepted(Err(error))).is_err());
    }

    /// #288: a variant match lowers only through its decision tree. One that
    /// lost it is an internal error before any code, never a match whose last
    /// arm runs untested.
    #[test]
    fn a_variant_match_without_its_tree_is_an_internal_error() {
        fn strip(block: &mut crate::analysis::thir::Block, stripped: &mut usize) {
            use crate::analysis::thir::{ExprKind, StmtKind};
            for stmt in &mut block.stmts {
                let (StmtKind::Expr(expr) | StmtKind::Let { value: expr, .. }) = &mut stmt.kind else {
                    continue;
                };
                match &mut expr.kind {
                    ExprKind::Block(inner) => strip(inner, stripped),
                    ExprKind::Match(found) => {
                        *stripped += usize::from(found.tree.take().is_some());
                        for arm in &mut found.arms {
                            if let Some(guard) = &mut arm.guard {
                                strip(guard, stripped);
                            }
                            strip(&mut arm.body, stripped);
                        }
                    }
                    _ => {}
                }
            }
        }
        let text = "module app; enum P = (both(a is Maybe<int>, b is int), none); \
                    main() is int { let p is P = P.none; match p { case P.both(Maybe.some(x), y) { x + y; } \
                    case P.both(Maybe.none, _) { 1; } case P.none { 0; } } }";
        let source = SourceFile::new("test.ok", text).unwrap();
        let ast = syntax_program(&source);
        let modules = vec![crate::analysis::SourceModule { path: modules::module_path(&ast), program: &ast, imports: Vec::new(), source: None, replaces_std: false }];
        let mut analysis = crate::analysis::analyze_mode(modules, 1, false).unwrap();
        assert!(lower_analyzed(&analysis, &ast, Vec::new(), false, Extent::Checked).is_ok());
        let mut stripped = 0;
        for body in &mut analysis.bodies {
            strip(&mut body.block, &mut stripped);
        }
        assert_eq!(stripped, 1);
        let (_, error) = lower_analyzed(&analysis, &ast, Vec::new(), false, Extent::Checked).unwrap_err();
        assert!(matches!(error, LoweringError::Internal { .. }), "{error:?}");
        assert!(error.message().contains("a variant pattern in a match without a decision tree"), "{error}");
    }

    /// #1093: an internal error names its kind once. The message is the bare text, as a caller that prints
    /// "KIND: message" (the CLI) expects; the error as a whole reads "internal compiler error: …".
    #[test]
    fn an_internal_error_names_its_kind_once() {
        let mut module = module("module app; object R { R(); destroy {} } main() is int { let r = R(); 0; }");
        module.functions[0].blocks[0].term.kind = ir::TermKind::Ret(Some(ir::ValueId(usize::MAX)));
        let error = verify_lowered(&module, module.span, true).unwrap_err();
        assert!(error.message().starts_with("lowering produced invalid IR: "), "{error:?}");
        let text = error.to_string();
        assert!(text.starts_with("internal compiler error: lowering produced invalid IR: "), "{text}");
        assert_eq!(text.matches("internal compiler error").count(), 1, "{text}");
    }
}

#[cfg(test)]
mod build_environment_tests {
    use super::*;

    /// Variables the compiler reads that never change its output: checks, reports, profiles, dumps.
    const NOT_BUILD: [&str; 5] = [
        "OKKAMA_VERIFY_OWNERSHIP",
        "OKKAMA_CHECK_REGISTERS",
        "OKKAMA_PROFILE_REGISTERS",
        "OKKAMA_OWNERSHIP_REPORT",
        "OKKAMA_DUMP_INVALID_IR",
    ];

    /// Every `"OKKAMA_…"` literal in the files under `dir`.
    fn read_variables(dir: &std::path::Path, found: &mut std::collections::BTreeSet<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                read_variables(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                for (at, _) in text.match_indices("\"OKKAMA_") {
                    let name: String = text[at + 1..].chars().take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_').collect();
                    // The needle above is itself such a literal, with no name after the prefix.
                    if name.len() > "OKKAMA_".len() && text[at + 1 + name.len()..].starts_with('"') {
                        found.insert(name);
                    }
                }
            }
        }
    }

    /// #1087: a variable the compiler reads is either part of the build (Blade rebuilds when it changes) or
    /// named here as one that leaves the output as it is; a new one must be put in one list or the other.
    #[test]
    fn every_variable_the_compiler_reads_is_classified() {
        let mut found = std::collections::BTreeSet::new();
        read_variables(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
        assert!(found.contains("OKKAMA_IR_PASSES"), "{found:?}");
        for name in &found {
            let build = BUILD_ENVIRONMENT.contains(&name.as_str());
            let not_build = NOT_BUILD.contains(&name.as_str());
            assert!(build != not_build, "{name}: in {} of BUILD_ENVIRONMENT and NOT_BUILD", if build { "both" } else { "neither" });
        }
    }
}
