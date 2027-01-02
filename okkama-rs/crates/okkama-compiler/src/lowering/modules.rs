//! Загрузка импортов и связывание модулей программы (OIR-1 §2).
//!
//! `import "path" take A, B;` ищет модуль через [`ModuleLoader`] (порядок
//! поиска задаёт загрузчик; CLI повторяет Perl: каталоги импорта, каталог
//! импортирующего файла, std). Граф обходится в глубину: зависимости
//! получают меньшие индексы, корень — последний, цикл — ошибка с текстом
//! Perl. Связанная программа становится одним модулем OIR: объявления
//! импортированных модулей квалифицированы (`io.stdout::Stdout`).

use std::collections::{BTreeMap, HashMap, HashSet};

use super::folders::Folders;
use super::{LinkError, LoweringError};
use crate::analysis::SourceModule;
use crate::source::SourceFile;
use crate::syntax::ast;

/// Найденный и разобранный модуль.
#[derive(Debug)]
pub struct LoadedModule {
    /// Каноническое имя (путь файла): один модуль загружается один раз.
    pub id: String,
    pub source: SourceFile,
    /// Программа без тестовых объявлений.
    pub program: ast::Program,
}

/// Поставщик импортируемых модулей.
pub trait ModuleLoader {
    /// Модуль `path`, импортированный из файла `importer`; `Ok(None)` — не
    /// найден. `Err` — готовый к выводу текст (например, синтаксическая
    /// ошибка в найденном файле).
    fn load(&mut self, path: &str, importer: &str) -> Result<Option<LoadedModule>, String>;

    /// Id модуля `path` (как у [`LoadedModule::id`]) без чтения и разбора;
    /// `Ok(None)` — загрузчик не умеет или модуль не найден. Обход графа
    /// узнаёт по нему уже загруженный модуль до [`Self::load`] (#51).
    fn resolve(&mut self, _path: &str, _importer: &str) -> Result<Option<String>, String> {
        Ok(None)
    }

    /// [`Self::resolve`] для модуля только из стандартной библиотеки.
    fn resolve_std(&mut self, _path: &str, _importer: &str) -> Result<Option<String>, String> {
        Ok(None)
    }

    /// Модуль `path` только из стандартной библиотеки (пути `std.…`).
    /// Загрузчик без отдельного поиска std ищет его, как обычный импорт.
    fn load_std(&mut self, path: &str, importer: &str) -> Result<Option<LoadedModule>, String> {
        self.load(path, importer)
    }

    /// The files directly in `folder` as `importer` sees them (#1534), by name without `.ok`, each with the id that
    /// [`Self::resolve`] gives for `folder/name`: those of every directory an exact import would look in, the first
    /// one of a name, without the importer itself. `None`: no such directory has the folder.
    fn folder(&mut self, _folder: &str, _importer: &str) -> Option<BTreeMap<String, String>> {
        None
    }

    /// The text of the file with id `id` (as [`Self::resolve`] gives it), unparsed; `None` when it cannot be read.
    fn read(&mut self, _id: &str) -> Option<String> {
        None
    }

    /// Разрешён ли импорт `path` из файла `importer` до поиска файла
    /// (например, `lib/…` — только прямые зависимости проекта); `Err` —
    /// текст ошибки у импорта.
    fn check_import(&mut self, _path: &str, _importer: &str) -> Result<(), String> {
        Ok(())
    }

    /// Whether the file `importer` may import the module with id `id`, now that it is found: one file has one
    /// answer however its path is written (#1951); `Err` is the text of the error at the import.
    fn check_found(&mut self, _id: &str, _importer: &str) -> Result<(), String> {
        Ok(())
    }

    /// Файл принадлежит blade-проекту: версия модуля задаётся в `blade.toml`,
    /// а не в объявлении `module`.
    fn in_project(&mut self, _file: &str) -> bool {
        false
    }

    /// The identity of file `file`: two names of one file give the same, so the name a caller typed and the
    /// loader's own name for that file compare equal (#1116). The default is the name itself, for loaders
    /// whose names are already unique (the playground's, in-memory ones); the CLI's resolves the file system's.
    fn identity(&mut self, file: &str) -> String {
        file.to_string()
    }
}

/// Загруженный граф: модули в порядке зависимостей и импорты каждого
/// (индекс зависимости, индекс `import` в программе модуля); последние
/// записи `imports` — файлы корня.
pub(super) struct Graph {
    pub loaded: Vec<LoadedModule>,
    pub imports: Vec<Vec<(usize, usize)>>,
    /// By the index of `imports`: [`SourceModule::replaces_std`].
    replaces_std: Vec<bool>,
}

/// Файл корня: программа, имя файла (от него ищутся импорты) и исходник
/// (`None` — ошибки рендерит вызывающий).
pub(super) type Root<'a> = (&'a ast::Program, &'a str, Option<&'a SourceFile>);

pub(super) fn load_graph(
    roots: &[Root<'_>],
    loader: &mut dyn ModuleLoader,
) -> Result<Graph, LinkError> {
    let mut walk = Walk {
        loader,
        loaded: Vec::new(),
        imports: Vec::new(),
        cache: HashMap::new(),
        active: Vec::new(),
        on_path: HashSet::new(),
        bytes: 0,
        folders: Folders::default(),
        root_ids: HashSet::new(),
    };
    if roots.iter().any(|(program, ..)| program.imports.iter().any(|import| import.folder().is_some())) {
        walk.root_ids = roots.iter().map(|(_, name, _)| walk.loader.identity(name)).collect();
    }
    let mut root_imports = Vec::new();
    for (program, name, source) in roots {
        walk.unversioned(program, name, *source)?;
        root_imports.push(walk.imports_of(program, name, *source)?);
    }
    walk.imports.extend(root_imports);
    // Имена объявлений квалифицируются именем модуля: два разных файла с
    // одним `module` (локальный модуль, затеняющий std, и сам std через
    // `std.…` или импорт внутри std) в одной программе не уживутся.
    let mut seen: HashMap<String, &LoadedModule> = HashMap::new();
    for loaded in &walk.loaded {
        let name = module_path(&loaded.program);
        if let Some(first) = seen.get(&name) {
            return Err(LinkError::Lowering {
                source: Some(loaded.source.clone()),
                error: LoweringError::invalid(
                    loaded.program.module.span,
                    format!(
                        "Module \"{name}\" is loaded from two files: {} and {}; a program can use only one",
                        first.id, loaded.id
                    ),
                ),
            });
        }
        seen.insert(name, loaded);
    }
    let files = walk.loaded.iter().map(|loaded| (&loaded.program, loaded.id.as_str()));
    let replaces_std = files.chain(roots.iter().map(|(program, name, _)| (*program, *name)))
        .map(|(program, file)| replaces_std(&module_path(program), file, walk.loader))
        .collect();
    Ok(Graph {
        loaded: walk.loaded,
        imports: walk.imports,
        replaces_std,
    })
}

/// Whether `file` declares a std module whose objects the compiler knows by name, and is not the file std has for it
/// (#1935). A loader that knows no std file of that name leaves the name to std.
fn replaces_std(module: &str, file: &str, loader: &mut dyn ModuleLoader) -> bool {
    let known = module.starts_with("async/") || matches!(module, "cell" | "parallel/map" | "regex/pattern");
    known
        && match loader.resolve_std(module, file) {
            Ok(Some(found)) => found != file && loader.identity(&found) != loader.identity(file),
            _ => false,
        }
}

/// Наибольшая глубина вложенных импортов (корень → … → модуль).
pub const IMPORT_DEPTH: usize = 1024;
/// Наибольшее число загруженных модулей программы.
pub const MODULE_COUNT: usize = 16384;
/// Наибольший суммарный размер исходников загруженных модулей.
pub const MODULE_BYTES: usize = 256 << 20;

struct Walk<'l> {
    loader: &'l mut dyn ModuleLoader,
    loaded: Vec<LoadedModule>,
    imports: Vec<Vec<(usize, usize)>>,
    cache: HashMap<String, usize>,
    /// Пути импортов на текущем пути обхода (для текста о цикле) и id.
    active: Vec<(String, String)>,
    /// id модулей `active`: проверка цикла без линейного поиска.
    on_path: HashSet<String>,
    bytes: usize,
    folders: Folders,
    /// The program's own files, one module: none of them imports another through a folder (#1534).
    root_ids: HashSet<String>,
}

/// Программа, импорты которой обходятся: файл корня или загруженный модуль.
#[allow(clippy::large_enum_variant)] // один на кадр обхода импортов
enum Owner<'a> {
    Root(&'a ast::Program, &'a str, Option<&'a SourceFile>),
    Loaded(LoadedModule),
}

/// Кадр обхода: следующий импорт программы и уже связанные.
struct Frame<'a> {
    owner: Owner<'a>,
    next: usize,
    /// The files still to load for the folder import before `next` (#1534), the first one last.
    files: Vec<String>,
    result: Vec<(usize, usize)>,
    /// Номер `import` в программе родителя, который привёл сюда.
    parent_import: usize,
}

impl Frame<'_> {
    fn program(&self) -> &ast::Program {
        match &self.owner {
            Owner::Root(program, ..) => program,
            Owner::Loaded(module) => &module.program,
        }
    }

    fn name(&self) -> &str {
        match &self.owner {
            Owner::Root(_, name, _) => name,
            Owner::Loaded(module) => &module.id,
        }
    }

    fn source(&self) -> Option<SourceFile> {
        match &self.owner {
            Owner::Root(_, _, source) => source.cloned(),
            Owner::Loaded(module) => Some(module.source.clone()),
        }
    }
}

impl Walk<'_> {
    /// Текст о цикле: импорты от модуля `id` на текущем пути до `path`.
    fn cycle(&self, id: &str, path: String) -> String {
        let position = self.active.iter().position(|(_, active)| active == id).expect("on path");
        let mut chain: Vec<String> = self.active[position..].iter().map(|(path, _)| path.clone()).collect();
        chain.push(path);
        format!("Import cycle detected: {}", chain.join(" -> "))
    }

    /// В blade-проекте версия модуля — в `blade.toml`, не в файле.
    fn unversioned(
        &mut self,
        program: &ast::Program,
        name: &str,
        source: Option<&SourceFile>,
    ) -> Result<(), LinkError> {
        match &program.module.version {
            Some(version) if self.loader.in_project(name) => Err(LinkError::Lowering {
                source: source.cloned(),
                error: LoweringError::invalid(
                    version.span,
                    format!(
                        "Module version {} is not allowed in a blade project: the version is set in blade.toml",
                        version.text()
                    ),
                ),
            }),
            _ => Ok(()),
        }
    }

    /// Импорты программы `program` из файла `name`; `source` — её исходник
    /// (у корня `None`: ошибки корня рендерит вызывающий). Обход в глубину
    /// с явным стеком: глубина графа не расходует стек потока.
    fn imports_of(
        &mut self,
        program: &ast::Program,
        name: &str,
        source: Option<&SourceFile>,
    ) -> Result<Vec<(usize, usize)>, LinkError> {
        let mut stack = vec![Frame {
            owner: Owner::Root(program, name, source),
            next: 0,
            files: Vec::new(),
            result: Vec::new(),
            parent_import: 0,
        }];
        loop {
            let frame = stack.last_mut().expect("root frame");
            let file = frame.files.pop();
            if file.is_none() && frame.next == frame.program().imports.len() {
                let done = stack.pop().expect("frame");
                let Owner::Loaded(module) = done.owner else {
                    return Ok(done.result);
                };
                self.active.pop();
                self.on_path.remove(&module.id);
                let position = self.loaded.len();
                self.cache.insert(module.id.clone(), position);
                self.loaded.push(module);
                self.imports.push(done.result);
                stack.last_mut().expect("parent frame").result.push((position, done.parent_import));
                continue;
            }
            if file.is_none() {
                frame.next += 1;
            }
            let index = frame.next - 1;
            let frame = stack.last().expect("frame");
            let import = &frame.program().imports[index];
            if import.tests_only {
                continue;
            }
            let folder = if file.is_none() { import.folder().map(str::to_string) } else { None };
            let path = file.unwrap_or_else(|| import.path.literal.value.clone());
            let (path_span, span) = (import.path.span, import.span);
            let name = frame.name().to_string();
            let fail = |stack: &[Frame<'_>], span, message: String| LinkError::Lowering {
                source: stack.last().expect("frame").source(),
                error: LoweringError::invalid(span, message),
            };
            let std_module = path.strip_prefix(super::std_paths::STD_IMPORT);
            if std_module.is_none()
                && let Err(message) = self.loader.check_import(&path, &name) {
                    return Err(fail(&stack, path_span, message));
                }
            if let Some(folder) = folder {
                let taken = !import.take.is_empty();
                let wanted = if taken { import.take.iter().map(|name| name.text.clone()).collect() } else { import.uses.clone() };
                let none = HashSet::new();
                let skip = if matches!(frame.owner, Owner::Root(..)) { &self.root_ids } else { &none };
                let needed = self.folders.needed(&folder, &name, &wanted, taken, skip, self.loader).map_err(LinkError::Load)?;
                match needed {
                    None => return Err(fail(&stack, path_span, format!("Import \"{path}\" not found: no import directory has the folder \"{folder}\""))),
                    Some(mut files) => {
                        files.reverse();
                        stack.last_mut().expect("frame").files = files;
                        continue;
                    }
                }
            }
            // A module loaded already (or on the current path) is known by
            // its id before it is read and parsed again (#51).
            let resolved = match std_module {
                Some(module) => self.loader.resolve_std(module, &name),
                None => self.loader.resolve(&path, &name),
            }
            .map_err(LinkError::Load)?;
            if let Some(id) = resolved {
                if std_module.is_none()
                    && let Err(message) = self.loader.check_found(&id, &name) {
                        return Err(fail(&stack, path_span, message));
                    }
                if self.on_path.contains(&id) {
                    return Err(fail(&stack, span, self.cycle(&id, path)));
                }
                if let Some(done) = self.cache.get(&id) {
                    stack.last_mut().expect("frame").result.push((*done, index));
                    continue;
                }
            }
            let found = match std_module {
                Some(module) => self.loader.load_std(module, &name),
                None => self.loader.load(&path, &name),
            };
            let Some(mut module) = found.map_err(LinkError::Load)? else {
                let message = match std_module {
                    Some(module) => format!(
                        "Standard library module \"{module}\" not found (std.{})",
                        module.replace('/', ".")
                    ),
                    None => format!("Import \"{path}\" not found"),
                };
                return Err(fail(&stack, span, message));
            };
            super::std_paths::desugar(&mut module.program).map_err(|error| {
                LinkError::Lowering {
                    source: Some(module.source.clone()),
                    error,
                }
            })?;
            if self.on_path.contains(&module.id) {
                return Err(fail(&stack, span, self.cycle(&module.id, path)));
            }
            if let Some(done) = self.cache.get(&module.id) {
                stack.last_mut().expect("frame").result.push((*done, index));
                continue;
            }
            if self.active.len() >= IMPORT_DEPTH {
                return Err(fail(
                    &stack,
                    span,
                    format!("Import \"{path}\" nests deeper than {IMPORT_DEPTH} modules"),
                ));
            }
            self.bytes += module.source.len() as usize;
            if self.loaded.len() + self.active.len() >= MODULE_COUNT || self.bytes > MODULE_BYTES {
                return Err(fail(
                    &stack,
                    span,
                    format!(
                        "Import \"{path}\" exceeds the program limit of {MODULE_COUNT} modules or {} MiB of module sources",
                        MODULE_BYTES >> 20
                    ),
                ));
            }
            self.unversioned(&module.program, &module.id, Some(&module.source))?;
            self.active.push((path, module.id.clone()));
            self.on_path.insert(module.id.clone());
            stack.push(Frame {
                owner: Owner::Loaded(module),
                next: 0,
                files: Vec::new(),
                result: Vec::new(),
                parent_import: index,
            });
        }
    }
}

/// Исходные модули для анализа: импортированные, затем файлы корня.
pub(super) fn source_modules<'a>(graph: &'a Graph, roots: &[Root<'a>]) -> Vec<SourceModule<'a>> {
    let mut modules = Vec::new();
    for (index, loaded) in graph.loaded.iter().enumerate() {
        modules.push(source_module(&loaded.program, &graph.imports[index], Some(&loaded.source), graph.replaces_std[index]));
    }
    for (position, (program, _, source)) in roots.iter().enumerate() {
        modules.push(source_module(
            program,
            &graph.imports[graph.loaded.len() + position],
            *source,
            graph.replaces_std[graph.loaded.len() + position],
        ));
    }
    modules
}

fn source_module<'a>(
    program: &'a ast::Program,
    imports: &[(usize, usize)],
    source: Option<&'a crate::source::SourceFile>,
    replaces_std: bool,
) -> SourceModule<'a> {
    SourceModule {
        source,
        replaces_std,
        path: module_path(program),
        program,
        imports: imports
            .iter()
            .map(|(dependency, index)| (*dependency, &program.imports[*index]))
            .collect(),
    }
}

pub(super) fn module_path(program: &ast::Program) -> String {
    program
        .module
        .path
        .iter()
        .map(|part| part.text.as_str())
        .collect::<Vec<_>>()
        .join("/")
}
