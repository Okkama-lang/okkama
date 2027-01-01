//! Таблица объявлений программы: модули, объекты, роли, enum, natives.
//!
//! Регистрация идёт несколькими проходами по модулям, чтобы объявления могли
//! ссылаться друг на друга в любом порядке (имена, импорты, сигнатуры, `does`,
//! ограничения), затем идут проверки всей программы. Ошибки копятся, а не
//! обрывают проход.

use std::collections::{HashMap, HashSet};

use super::SemanticError;
use super::ty::{ActionTy, EnumId, HandleId, MAX_TYPE_DEPTH, ObjectId, ParamId, RoleId, Ty};
use crate::source::Span;
use crate::syntax::ast;

/// Исходный модуль: корень или импортированный (зависимости первыми).
#[derive(Clone, Debug)]
pub struct SourceModule<'a> {
    /// Путь импорта (`io/stdout`); у корня — его имя модуля.
    pub path: String,
    pub program: &'a ast::Program,
    /// Импорты: индекс импортированного модуля и объявление.
    pub imports: Vec<(usize, &'a ast::ImportDecl)>,
    /// The file's text and name, when the caller has them: a `...` stub names its site by them (#1402).
    pub source: Option<&'a crate::source::SourceFile>,
    /// The program's own file under the path of a std module (`async/lock`): what the compiler knows of std's objects
    /// by their names is not said of it (#1935).
    pub replaces_std: bool,
}

/// Имя типа в области модуля.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TypeRef {
    Object(ObjectId),
    Role(RoleId),
    Enum(EnumId),
    Handle(HandleId),
}

#[derive(Clone, Debug, Default)]
pub struct Names {
    pub types: HashMap<String, TypeRef>,
    pub natives: HashMap<String, usize>,
    /// `const` модулей: индекс в `Registry::consts` (#153).
    pub consts: HashMap<String, usize>,
}

/// Вычисленная константа (#153): тип, значение для lowering и то же
/// значение в представлении рантайма (из него строятся зависящие константы).
#[derive(Clone, Debug)]
pub struct ConstResult {
    pub ty: Ty,
    pub value: super::thir::ConstValue,
    pub runtime: okkama_runtime_core::Value,
}

/// Состояние вычисления константы.
#[derive(Clone, Debug)]
pub enum ConstState {
    Pending,
    /// Вычисляется: ссылка на неё сейчас — цикл.
    Busy,
    /// `None` — ошибка уже сообщена.
    Done(Option<ConstResult>),
}

/// `const NAME = value;` модуля (#153); значение вычисляет анализ.
#[derive(Clone, Debug)]
pub struct ConstInfo<'a> {
    pub name: String,
    pub module: usize,
    pub decl: &'a ast::ConstDecl,
}

/// Пространство имён `import "p" [as alias] [take …]`.
#[derive(Clone, Debug)]
pub struct Namespace {
    /// The module; of a folder (`"DIR/*"`, #1534) the files whose names this file uses, so there may be none.
    pub modules: Vec<usize>,
    /// The import path of a folder.
    pub folder: Option<String>,
    /// `as alias take A, B`: видны только взятые имена.
    pub only: Option<Vec<String>>,
}

#[derive(Debug)]
pub struct ModuleInfo<'a> {
    pub path: String,
    /// Имя из объявления `module` (`collections/iteration`).
    pub name: String,
    pub program: &'a ast::Program,
    /// Собственные объявления: их можно взять импортом.
    pub own: Names,
    /// Видимые без квалификации имена.
    pub scope: Names,
    pub namespaces: HashMap<String, Namespace>,
    pub imports: Vec<(usize, &'a ast::ImportDecl)>,
    /// `hidden` объявления: видны только внутри модуля.
    pub hidden: HashSet<String>,
    /// [`SourceModule::source`].
    pub source: Option<&'a crate::source::SourceFile>,
    /// [`SourceModule::replaces_std`].
    pub replaces_std: bool,
}

/// The first equality use, retained while obligations propagate (#1350).
#[derive(Clone, Debug)]
pub struct CompareUse {
    pub module: usize,
    pub span: Span,
    pub action: String,
    pub text: String,
    pub path: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ParamInfo {
    pub name: String,
    /// `T: Comparing<T>` — роль-ограничение.
    pub bound: Option<Ty>,
    /// `%T:V` в объявлении: аргумент должен быть типом ключа (#242).
    pub key: bool,
    /// Equality required by this declaration, including transitive instantiations (#1350).
    pub compared: Option<CompareUse>,
    /// The first use of the parameter as a value (#1295), said when `void`
    /// is inferred for it; `None`: it stands only for a result and may be
    /// `void`.
    pub value: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FieldInfo<'a> {
    pub name: String,
    pub ty: Ty,
    pub default: Option<&'a ast::Expr>,
    pub span: Span,
    /// `has name = value;` (#967): the type is inferred from the initializer
    /// once every signature is known; until then `ty` is `Ty::Error`.
    pub inferred: bool,
}

#[derive(Clone, Debug)]
pub enum CtorShape<'a> {
    Full {
        params: Vec<(String, Ty)>,
        names: Vec<&'a ast::Name>,
        /// `name is T = value` per parameter (#149).
        defaults: Vec<Option<&'a ast::Expr>>,
        variadic: bool,
        body: &'a ast::Block,
    },
    /// `C(:a, :b)`: допустимые поля в порядке списка.
    Shorthand {
        fields: Vec<usize>,
        body: Option<&'a ast::Block>,
    },
}

#[derive(Clone, Debug)]
pub struct CtorInfo<'a> {
    pub shape: CtorShape<'a>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct MethodInfo<'a> {
    pub name: String,
    pub params: Vec<(String, Ty)>,
    /// `None` — `is void`; successor — `Ty::Successor`.
    pub result: Option<Ty>,
    pub successor: bool,
    /// `hidden` (#365): callable only through `self` from the object's own actions.
    pub hidden: bool,
    pub variadic: bool,
    pub is_async: bool,
    /// Системные действия (`NativeFailure.code()`) тела не имеют.
    pub decl: Option<&'a ast::ActionDecl>,
}

/// `string() is string`, synchronous and without parameters: the text conversion the language calls when a value
/// reaches a `...string` tail (`check::call::textual`); lint's `accessor` does not report it (#1195).
pub fn converts_to_text(
    name: &str,
    params: &[(String, Ty)],
    result: &Option<Ty>,
    is_async: bool,
) -> bool {
    name == "string" && params.is_empty() && !is_async && *result == Some(Ty::Str)
}

impl MethodInfo<'_> {
    /// See [`converts_to_text`].
    pub fn converts_to_text(&self) -> bool {
        converts_to_text(&self.name, &self.params, &self.result, self.is_async)
    }
}

#[derive(Clone, Debug)]
pub struct CapInfo<'a> {
    pub name: String,
    pub fields: Vec<(String, Ty, &'a ast::Block)>,
    pub span: Span,
    /// `shows Owner::Name` на уровне модуля: поля владельца — `Owner::field`.
    pub external: bool,
    pub decl: &'a ast::CapDecl,
}

#[derive(Debug)]
pub struct ObjectInfo<'a> {
    pub name: String,
    pub module: usize,
    pub params: Vec<ParamId>,
    pub fields: Vec<FieldInfo<'a>>,
    pub ctors: Vec<CtorInfo<'a>>,
    /// A declared constructor was refused with its own error: a construction no constructor fits
    /// is that error's echo and is not reported again (#1463).
    pub ctors_refused: bool,
    pub methods: Vec<MethodInfo<'a>>,
    /// Built on first lookup after signature collection; indices retain declaration order.
    method_names: std::sync::OnceLock<HashMap<String, Vec<usize>>>,
    /// Роли объекта с аргументами (в терминах параметров объекта).
    pub does: Vec<(RoleId, Vec<Ty>)>,
    pub destroy: Option<&'a ast::DestroyDecl>,
    pub caps: Vec<CapInfo<'a>>,
    pub decl: Option<&'a ast::ObjectDecl>,
}

impl ObjectInfo<'_> {
    pub(crate) fn methods_named(&self, name: &str) -> &[usize] {
        self.method_names.get_or_init(|| {
            let mut names: HashMap<String, Vec<usize>> = HashMap::new();
            for (index, method) in self.methods.iter().enumerate() {
                names.entry(method.name.clone()).or_default().push(index);
            }
            names
        }).get(name).map_or(&[], Vec::as_slice)
    }
}

#[derive(Clone, Debug)]
pub struct RoleMethod {
    pub name: String,
    pub params: Vec<(String, Ty)>,
    pub result: Option<Ty>,
    pub variadic: bool,
    pub is_async: bool,
}

impl RoleMethod {
    /// See [`converts_to_text`].
    pub fn converts_to_text(&self) -> bool {
        converts_to_text(&self.name, &self.params, &self.result, self.is_async)
    }
}

#[derive(Debug)]
pub struct RoleInfo<'a> {
    pub name: String,
    pub module: usize,
    pub params: Vec<ParamId>,
    pub methods: Vec<RoleMethod>,
    pub decl: Option<&'a ast::RoleDecl>,
}

#[derive(Clone, Debug)]
pub struct EnumInfo {
    pub params: Vec<ParamId>,
    pub payloads: Vec<Vec<(String, Ty)>>,
    pub variant: bool,
    /// `enum Name is Error`: значения бросаются и ловятся, `text()` порождается.
    pub error: bool,
    /// A variant that names itself in its payloads, directly or through other types (#287): its `==` is the
    /// runtime's deep equality instead of a comparison expanded field by field.
    pub recursive: bool,
    pub name: String,
    pub module: usize,
    pub cases: Vec<String>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct HandleInfo {
    pub name: String,
    pub module: usize,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct NativeInfo<'a> {
    pub name: String,
    pub module: usize,
    pub params: Vec<(String, Ty)>,
    pub result: Option<Ty>,
    pub variadic: bool,
    pub is_async: bool,
    pub decl: &'a ast::NativeActionDecl,
}

/// `test "name"` корневого модуля (тестовый режим, §14): имя уже с
/// владельцем (`Owner :: name`), тело и модуль.
#[derive(Clone, Debug)]
pub struct TestInfo<'a> {
    pub name: String,
    pub module: usize,
    pub is_async: bool,
    pub body: &'a ast::Block,
    pub span: Span,
}

/// Действие роли после подстановки: имя, параметры, результат, variadic, async.
pub type RoleAction = (String, Vec<Ty>, Option<Ty>, bool, bool);

/// Системные объявления, доступные без импорта.
#[derive(Copy, Clone, Debug)]
pub struct System {
    pub error: RoleId,
    pub native_failure: ObjectId,
    pub cancelled: ObjectId,
}

/// Адаптеры встроенных значений к стандартным ролям (массив как
/// `Sequencing<E>`, скаляр как `Comparing<T>`): системные объекты без
/// исходника, чьи конструктор и actions порождает lowering. `S` — элемент
/// массива, `T` — элемент роли (массив ковариантен, §12).
#[derive(Copy, Clone, Debug, Default)]
pub struct Adapters {
    /// `ArraySequence<S, T>`: `items: @S`; Sequencing<T>, Iterating<T>, Sizing.
    pub array_sequence: Option<ObjectId>,
    /// `ArrayCursor<S, T>`: `items: @S`, `at: int`; Cursor<T>.
    pub array_cursor: Option<ObjectId>,
    /// `ScalarOrder<T>`: `value: T`; Comparing<T>.
    pub scalar_order: Option<ObjectId>,
    /// `ByteArraySource`: `items: @byte`; ByteSource.
    pub byte_array_source: Option<ObjectId>,
    /// `StringSource`: `value: string`; ByteSource (строгий UTF-8).
    pub string_source: Option<ObjectId>,
}

/// Стандартные роли, которые язык узнаёт номинально по модулю (§6.6, §8.4.1, §9.9).
#[derive(Copy, Clone, Debug, Default)]
pub struct Standard {
    pub comparing: Option<RoleId>,
    pub order: Option<EnumId>,
    pub iterating: Option<RoleId>,
    pub cursor: Option<RoleId>,
    /// `collections/iteration.Batching<T>`: a stream walked batch by batch (#465).
    pub batching: Option<RoleId>,
    pub sequencing: Option<RoleId>,
    pub sizing: Option<RoleId>,
    pub byte_source: Option<RoleId>,
    pub writing: Option<RoleId>,
    /// `cell::Cell`: stays in synchronous code (#152).
    pub cell: Option<ObjectId>,
    /// The errors the builtin array adapters throw (#769): `collections/iteration.IterationEnded`,
    /// `collections/sequence.EmptySequence`, `error.OutOfRange`.
    pub iteration_ended: Option<EnumId>,
    pub empty_sequence: Option<EnumId>,
    pub out_of_range: Option<EnumId>,
    /// Operator roles of module `operators` (#215), by operator.
    pub operators: Operators,
}

impl Standard {
    /// The declarations the builtin forms rest on (#1336): an import of one is used where such a form needs it,
    /// though the file never names it (`ordering` compares through `Comparing`).
    pub fn declarations(&self) -> Vec<TypeRef> {
        let roles = [
            self.comparing, self.iterating, self.cursor, self.batching, self.sequencing, self.sizing,
            self.byte_source, self.writing, self.operators.adding, self.operators.subtracting,
            self.operators.multiplying, self.operators.dividing, self.operators.remaindering,
            self.operators.negating,
        ];
        let enums = [self.order, self.iteration_ended, self.empty_sequence, self.out_of_range];
        roles.into_iter().flatten().map(TypeRef::Role)
            .chain(enums.into_iter().flatten().map(TypeRef::Enum))
            .chain(self.cell.map(TypeRef::Object))
            .collect()
    }
}

/// The roles that give `+ - * / %` and unary `-` a meaning for objects.
#[derive(Clone, Copy, Debug, Default)]
pub struct Operators {
    pub adding: Option<RoleId>,
    pub subtracting: Option<RoleId>,
    pub multiplying: Option<RoleId>,
    pub dividing: Option<RoleId>,
    pub remaindering: Option<RoleId>,
    pub negating: Option<RoleId>,
    /// `value in collection` on the right operand (#1568).
    pub membership: Option<RoleId>,
}

#[derive(Debug)]
pub struct Registry<'a> {
    /// Static equality summaries of every object and enum (#1349), built on the first comparison and rebuilt
    /// only when declarations were added since.
    pub comparability: Option<crate::analysis::check::ComparabilitySummaries>,
    pub modules: Vec<ModuleInfo<'a>>,
    pub objects: Vec<ObjectInfo<'a>>,
    pub roles: Vec<RoleInfo<'a>>,
    pub enums: Vec<EnumInfo>,
    pub handles: Vec<HandleInfo>,
    pub natives: Vec<NativeInfo<'a>>,
    pub consts: Vec<ConstInfo<'a>>,
    /// Every use of a module constant in a body: module, span, constant (#1006).
    /// THIR folds the value in, so the IDE finds the declaration here.
    pub const_uses: Vec<(usize, Span, usize)>,
    pub(crate) keyed_families: HashMap<(ObjectId, String), super::check::keyed::Family>,
    pub keyed_objects: HashSet<ObjectId>,
    pub(crate) key_values: HashMap<(usize, Span), (Ty, super::check::keyed::Key)>,
    pub selected_key_calls: Vec<(usize, Span, Span, ObjectId, usize)>,
    pub key_actions: Vec<(usize, Span, usize, Span, String)>,
    /// По одному на `consts`, заполняется при проверке тел.
    pub const_state: Vec<ConstState>,
    pub params: Vec<ParamInfo>,
    pub system: System,
    pub standard: Standard,
    /// The standard declarations a module's builtin forms rested on (#1336), by module: `ordering` on
    /// `Comparing`, a builtin's `Order` or `Cursor` result, an operator on its role, `for` on `Iterating`. The
    /// linter counts an import of one as used.
    pub relied: HashSet<(usize, TypeRef)>,
    /// The default values of parameters as checked at their declarations (`BodyOwner::ParamDefault`), for the
    /// linter, the editor's index and check's Regex literals (#1642); lowering uses the copies at the calls.
    pub param_defaults: Vec<super::thir::Body>,
    pub adapters: Adapters,
    /// `main` корневого модуля.
    pub entry: Option<&'a ast::ActionDecl>,
    /// Файл корня, объявивший `main` (по умолчанию — последний модуль).
    pub entry_module: usize,
    /// Первый файл корневого модуля: файлы `root_start..` — одно
    /// пространство объявлений с раздельными импортами (§5.1).
    pub root_start: usize,
    /// Тестовый режим: fakes и тесты разобраны (`prune::desugar_test_items`).
    pub test_mode: bool,
    /// Тесты корневого модуля в порядке исходника.
    pub tests: Vec<TestInfo<'a>>,
    /// Программа запускает синхронное значение-action в воркере
    /// (`spawn action(…)`, §18.1): bound actions несут вход воркера.
    pub worker_actions: bool,
    pub errors: Vec<SemanticError>,
    pub warnings: Vec<SemanticError>,
    /// Every `...` stub the bodies hold (#1402): module and span, as checked (a body may be checked more than
    /// once); [`Registry::unimplemented_sites`] gives the program's sites.
    pub unimplemented: Vec<(usize, Span)>,
    /// Calls whose default value checks where it is declared but not at the
    /// call (#1294): reported after the bodies, when nothing else is.
    pub default_failures: Vec<SemanticError>,
    pub active_defaults: Vec<(ObjectId, bool, usize, usize)>,
    /// Модуль, в чьём файле сейчас сообщаются ошибки.
    current: usize,
    /// Применённые типы с ограничениями — проверяются после `does`.
    pending_bounds: Vec<(usize, Ty, Span)>,
    /// Объекты-ключи словарей в объявлениях — проверяются, когда известны
    /// поля всех объектов (#212).
    pending_keys: Vec<(usize, Ty, Span)>,
    /// Specializations whose key parameters are checked after the bodies (#242).
    pub key_uses: Vec<(usize, ObjectId, Vec<Ty>, Span)>,
    /// Written and inferred nominal specializations, including body annotations (#1350).
    pub equality_uses: Vec<(usize, Ty, Span)>,
    /// Names two or more nominal declarations of the program share: their
    /// types are qualified in diagnostics (#338).
    shared_names: HashSet<String>,
}

/// Объекты std без конструктора: их создаёт только рантайм.
const RUNTIME_CONSTRUCTED: [(&str, &str); 3] = [
    ("async/lock", "LockGuard"),
    ("async/semaphore", "Permit"),
    ("async/barrier", "BarrierState"),
];

/// The runtime alone makes this object: it has no constructor, not even an automatic one.
pub fn runtime_constructed(module: &str, object: &str) -> bool {
    RUNTIME_CONSTRUCTED.contains(&(module, object))
}

impl ModuleInfo<'_> {
    /// Whether this is the std module `name`, not the program's own one with its path.
    pub fn is_std(&self, name: &str) -> bool {
        !self.replaces_std && self.name == name
    }
}

/// The actions of the system `NativeFailure`, in method order: field getters, and `text()` (its message).
pub const NATIVE_FAILURE_METHODS: [&str; 5] = ["domain", "code", "operation", "message", "text"];

impl<'a> Registry<'a> {
    pub fn build(sources: Vec<SourceModule<'a>>) -> Registry<'a> {
        Self::build_files(sources, 1)
    }

    /// Последние `roots` источников — файлы корневого модуля.
    pub fn build_files(sources: Vec<SourceModule<'a>>, roots: usize) -> Registry<'a> {
        Self::build_mode(sources, roots, false)
    }

    /// Where the `...` stub at `span` of `module` is (#1402): the file as diagnostics name it and the one-based
    /// line. Without the module's text (a caller that lowers a bare tree) the module path stands for the file and
    /// the line is 0.
    pub fn unimplemented_site(&self, module: usize, span: Span) -> (String, u32) {
        let info = &self.modules[module];
        match info.source {
            Some(source) => (source.name().to_string(), source.location(span.start).line),
            None => (info.path.clone(), 0),
        }
    }

    /// The program's distinct `...` stub sites (#1402), by module (imports first, as loaded) and then in source
    /// order.
    pub fn unimplemented_sites(&self) -> Vec<(String, u32)> {
        let mut found = self.unimplemented.clone();
        found.sort_by_key(|(module, span)| (*module, span.start, span.end));
        found.dedup();
        found.into_iter().map(|(module, span)| self.unimplemented_site(module, span)).collect()
    }

    /// `test_mode` — тесты корня регистрируются (`Role.fake()` доступен в любом режиме, #1494).
    pub fn build_mode(
        sources: Vec<SourceModule<'a>>,
        roots: usize,
        test_mode: bool,
    ) -> Registry<'a> {
        let root_start = sources.len().saturating_sub(roots.max(1));
        let mut registry = Registry {
            modules: sources
                .into_iter()
                .map(|source| ModuleInfo {
                    name: module_name(source.program),
                    path: source.path,
                    program: source.program,
                    own: Names::default(),
                    scope: Names::default(),
                    namespaces: HashMap::new(),
                    imports: source.imports,
                    hidden: hidden_names(source.program),
                    source: source.source,
                    replaces_std: source.replaces_std,
                })
                .collect(),
            objects: Vec::new(),
            roles: Vec::new(),
            enums: Vec::new(),
            handles: Vec::new(),
            natives: Vec::new(),
            consts: Vec::new(),
            const_uses: Vec::new(),
            keyed_families: HashMap::new(),
            keyed_objects: HashSet::new(),
            key_values: HashMap::new(),
            selected_key_calls: Vec::new(),
            key_actions: Vec::new(),
            const_state: Vec::new(),
            params: Vec::new(),
            system: System {
                error: RoleId(0),
                native_failure: ObjectId(0),
                cancelled: ObjectId(1),
            },
            standard: Standard::default(),
            relied: HashSet::new(),
            param_defaults: Vec::new(),
            adapters: Adapters::default(),
            entry: None,
            worker_actions: false,
            entry_module: 0,
            root_start,
            test_mode,
            tests: Vec::new(),
            errors: Vec::new(),
            unimplemented: Vec::new(),
            default_failures: Vec::new(),
            active_defaults: Vec::new(),
            warnings: Vec::new(),
            current: 0,
            pending_bounds: Vec::new(),
            pending_keys: Vec::new(),
            comparability: None,
            key_uses: Vec::new(),
            equality_uses: Vec::new(),
            shared_names: HashSet::new(),
        };
        registry.entry_module = registry.root();
        registry.add_system();
        let system = (
            registry.objects.len(),
            registry.roles.len(),
            registry.enums.len(),
            registry.handles.len(),
        );
        let count = registry.modules.len();
        for module in 0..count {
            registry.current = module;
            registry.register_names(module);
        }
        registry.shared_names = registry.shared_names(system);
        registry.share_root_names();
        for module in 0..count {
            registry.current = module;
            registry.expose_imports(module);
        }
        for module in 0..count {
            registry.current = module;
            registry.collect_enum_payloads(module);
            registry.collect_signatures(module);
        }
        for module in 0..count {
            registry.current = module;
            registry.collect_objects(module);
        }
        for module in 0..count {
            registry.current = module;
            registry.collect_does(module);
        }
        registry.find_standard();
        super::check::check_key_declarations(&mut registry);
        // Every signature is known: inferred field types (#967) come from
        // their initializers, before the checks that read field types.
        super::check::infer_field_types(&mut registry);
        registry.check_ctor_overloads();
        registry.check_variant_recursion();
        registry.check_error_payloads();
        registry.check_hidden_leaks();
        registry.check_cell_fields();
        registry.check_cell_payloads();
        registry.add_adapters();
        for (module, ty, span) in std::mem::take(&mut registry.pending_bounds) {
            registry.current = module;
            registry.check_bounds(&ty, span);
        }
        for (module, ty, span) in std::mem::take(&mut registry.pending_keys) {
            registry.current = module;
            if let Some(problem) = registry.key_problem(&ty) {
                registry.error(span, problem);
            }
        }
        registry.current = registry.root();
        registry
    }

    /// Почему `ty` не может быть ключом словаря; `None` — может (#212).
    /// Ключ — скаляр, enum, параметр типа (проверяется при исполнении) или
    /// объект-значение: без `destroy` и cap, все поля которого — скаляры
    /// (также `byte`), enum или такие же объекты. Объекты
    /// неизменяемы, поэтому равенство и порядок ключа — по полям, как `==`.
    pub fn key_problem(&self, ty: &Ty) -> Option<String> {
        if ty.is_map_key() || matches!(ty, Ty::Param(_)) || ty.is_error() {
            return None;
        }
        let reason = match ty {
            Ty::Object(..) => self.object_key_problem(ty, &mut Vec::new()),
            Ty::Variant(..) => self.variant_key_problem(ty, &mut Vec::new()),
            _ => return Some(format!("Map key type {} is not a scalar key type", self.type_name(ty))),
        };
        reason.map(|reason| format!("Map key type {} cannot be a key: {reason}", self.type_name(ty)))
    }

    /// Marks the type parameters a key type stands on as key parameters (#242): the key itself, or the type
    /// arguments of a key variant (#289), whose payloads the variant's own key check leaves to them.
    pub fn mark_key_params(&mut self, key: &Ty) {
        match key {
            Ty::Param(param) => self.params[param.0].key = true,
            Ty::Variant(_, args) => {
                for arg in args {
                    self.mark_key_params(arg);
                }
            }
            _ => {}
        }
    }

    /// Why a key object's field or a key variant's payload of type `ty` cannot be part of a key (#289).
    /// `visiting` is the walk's path from the key type, carried across every object and variant hop (#1461).
    fn key_part_problem(&self, ty: &Ty, visiting: &mut Vec<Ty>) -> Option<String> {
        if ty.is_map_key() || matches!(ty, Ty::Byte | Ty::Error) {
            return None;
        }
        match ty {
            Ty::Object(..) => self.object_key_problem(ty, visiting),
            Ty::Variant(..) => self.variant_key_problem(ty, visiting),
            other => Some(format!("{} is not a key type", self.type_name(other))),
        }
    }

    /// Whether the key walk stops at `ty` without a verdict of its own (#1461): `ty` is on the path, so the
    /// frame that met it first decides; or the path grew past what a declaration can reach. A walk only grows
    /// that far through a recursive variant that grows its type arguments, which `check_variant_recursion`
    /// refuses with its own message.
    fn key_walk_ends(ty: &Ty, visiting: &[Ty]) -> bool {
        visiting.contains(ty) || visiting.len() > 1024 || ty.depth_up_to(MAX_TYPE_DEPTH) > MAX_TYPE_DEPTH
    }

    /// Why the variant `ty` cannot be a map key (#289): it can when every payload of every case is a key type.
    /// A variant that holds itself is a key like any other, directly or through objects (#1461): its values are
    /// finite trees, and the walk ends at a type already on its path. A payload that is a type parameter is left
    /// to the parameter's own key check (#242).
    fn variant_key_problem(&self, ty: &Ty, visiting: &mut Vec<Ty>) -> Option<String> {
        let Ty::Variant(id, args) = ty else {
            return self.key_part_problem(ty, visiting);
        };
        if Self::key_walk_ends(ty, visiting) {
            return None;
        }
        visiting.push(ty.clone());
        let info = &self.enums[id.0];
        let env: Vec<(ParamId, Ty)> = info.params.iter().copied().zip(args.iter().cloned()).collect();
        let problem = info.cases.iter().zip(&info.payloads).find_map(|(case, fields)| {
            fields.iter().find_map(|(name, field)| {
                let field_ty = field.subst(&env);
                let inner = match &field_ty {
                    Ty::Param(_) => None,
                    other => self.key_part_problem(other, visiting),
                };
                inner.map(|inner| format!("case \"{case}\" field \"{name}\" ({}): {inner}", self.type_name(&field_ty)))
            })
        });
        visiting.pop();
        problem
    }

    /// The argument of a parameter used as a map key must be a key type (#242).
    fn key_argument_problem(&self, object: ObjectId, param: ParamId, arg: &Ty) -> Option<String> {
        if !self.params[param.0].key {
            return None;
        }
        self.key_problem(arg).map(|problem| {
            format!(
                "Generic parameter \"{}\" for object \"{}\" is a map key: {problem}",
                self.params[param.0].name, self.objects[object.0].name
            )
        })
    }

    /// Key arguments (#242), checked once every body is known: a parameter
    /// passed on as a key argument — `Wrap<U> { has inner is Index<U>; }` —
    /// is a key parameter too, so `Wrap<@int>` fails like `Index<@int>`.
    pub fn check_key_arguments(&mut self) {
        let uses = std::mem::take(&mut self.key_uses);
        let mut changed = true;
        while changed {
            changed = false;
            for (_, object, args, _) in &uses {
                for (param, arg) in self.objects[object.0].params.iter().zip(args) {
                    if let Ty::Param(inner) = arg
                        && self.params[param.0].key
                        && !self.params[inner.0].key
                    {
                        self.params[inner.0].key = true;
                        changed = true;
                    }
                }
            }
        }
        self.follow_value_uses(&uses);
        for (module, object, args, span) in uses {
            let params = self.objects[object.0].params.clone();
            for (param, arg) in params.iter().zip(&args) {
                if let Some(message) = self.key_argument_problem(object, *param, arg) {
                    self.set_module(module);
                    self.error(span, message);
                }
                if let (Ty::Void, Some(using)) = (arg, &self.params[param.0].value) {
                    let message = format!(
                        "Generic parameter \"{}\" for object \"{}\" cannot be void: {using}, and void stands only for a result",
                        self.params[param.0].name, self.objects[object.0].name
                    );
                    self.set_module(module);
                    self.error(span, message);
                }
            }
        }
    }

    /// Marks the parameters `ty` uses as values (#1295) with the use `what`
    /// gives, unless an earlier use marked them; `result`: `ty` is an
    /// action's declared result.
    pub fn note_value_uses(&mut self, ty: &Ty, result: bool, what: &dyn Fn(&Self) -> String) {
        let mut found = Vec::new();
        if result {
            ty.result_value_params(&mut found);
        } else {
            ty.value_params(&mut found);
        }
        for param in found {
            if self.params[param.0].value.is_none() {
                let using = what(self);
                self.params[param.0].value = Some(using);
            }
        }
    }

    /// The value uses in the declarations of generic objects (#1295):
    /// fields, constructor and action parameters, results other than a bare
    /// parameter, cap fields, roles done and bounds. Bodies add theirs as
    /// they are checked (`Checker::finish`).
    pub fn note_declared_value_uses(&mut self) {
        for object in 0..self.objects.len() {
            let params = self.objects[object].params.clone();
            if params.is_empty() {
                continue;
            }
            let info = &self.objects[object];
            let module = info.module;
            let shown = |ty: &Ty| self.type_name_in(module, ty);
            // (the type walked, a declared result, the use)
            let mut uses: Vec<(Ty, bool, String)> = Vec::new();
            for field in &info.fields {
                uses.push((field.ty.clone(), false, format!("field \"{}\" has type {}", field.name, shown(&field.ty))));
            }
            for ctor in &info.ctors {
                if let CtorShape::Full { params, .. } = &ctor.shape {
                    for (name, ty) in params {
                        uses.push((ty.clone(), false, format!("constructor parameter \"{name}\" has type {}", shown(ty))));
                    }
                }
            }
            for method in &info.methods {
                for (name, ty) in &method.params {
                    let what = format!("parameter \"{name}\" of action \"{}\" has type {}", self.action_display(module, method), shown(ty));
                    uses.push((ty.clone(), false, what));
                }
                if let Some(result) = &method.result {
                    uses.push((result.clone(), true, format!("action \"{}\" returns {}", self.action_display(module, method), shown(result))));
                }
            }
            for cap in &info.caps {
                for (name, ty, _) in &cap.fields {
                    uses.push((ty.clone(), false, format!("view field \"{}::{name}\" has type {}", cap.name, shown(ty))));
                }
            }
            for (role, args) in &info.does {
                let role = Ty::Role(*role, args.clone());
                uses.push((role.clone(), false, format!("it does {}", shown(&role))));
            }
            for param in &params {
                if let Some(bound) = &self.params[param.0].bound {
                    // The bounded parameter, and those its bound names.
                    let what = format!("\"{}\" has the bound {}", self.params[param.0].name, shown(bound));
                    uses.push((Ty::Param(*param), false, what.clone()));
                    uses.push((bound.clone(), false, what));
                }
            }
            for (ty, result, what) in uses {
                self.note_value_uses(&ty, result, &|_| what.clone());
            }
        }
    }

    /// A parameter passed on as a bare argument to one that stands for a
    /// value stands for one too (#1295): `Wrap<U> { has inner is Holder<U>; }`
    /// with `Holder<T> { has item is T; }`.
    fn follow_value_uses(&mut self, uses: &[(usize, ObjectId, Vec<Ty>, Span)]) {
        let mut changed = true;
        while changed {
            changed = false;
            for (_, object, args, _) in uses {
                for (param, arg) in self.objects[object.0].params.clone().iter().zip(args) {
                    if let Ty::Param(inner) = arg
                        && self.params[inner.0].value.is_none()
                        && let Some(using) = &self.params[param.0].value
                    {
                        let using = format!(
                            "it is passed on as \"{}\" of \"{}\", where {using}",
                            self.params[param.0].name, self.objects[object.0].name
                        );
                        self.params[inner.0].value = Some(using);
                        changed = true;
                    }
                }
            }
        }
    }

    /// The object, or one it holds in a field, has an async destroy (#154):
    /// it may be owned only where the end of its scope can be awaited.
    pub fn async_destroy(&self, ty: &Ty) -> bool {
        self.async_destroy_in(ty, &mut Vec::new())
    }

    fn async_destroy_in(&self, ty: &Ty, visiting: &mut Vec<ObjectId>) -> bool {
        let (id, args) = match ty {
            Ty::Object(id, args) => (id, args),
            Ty::Array(element) => return self.async_destroy_in(element, visiting),
            Ty::Map(_, value) => return self.async_destroy_in(value, visiting),
            _ => return false,
        };
        if visiting.contains(id) {
            return false;
        }
        let info = &self.objects[id.0];
        if info.destroy.is_some_and(|destroy| destroy.is_async) {
            return true;
        }
        let env: Vec<(ParamId, Ty)> = info.params.iter().copied().zip(args.iter().cloned()).collect();
        visiting.push(*id);
        let found = info.fields.iter().any(|field| self.async_destroy_in(&field.ty.subst(&env), visiting));
        visiting.pop();
        found
    }

    /// Why the value object `ty` cannot be a map key: its fields are not all keys. An object met again with only
    /// objects on the path since — a field of its own type, directly or through other objects — has no finite
    /// value ("contains itself"). Met again through a variant, it is a recursive variant's payload, and is a key
    /// as that variant is (#1461).
    fn object_key_problem(&self, ty: &Ty, visiting: &mut Vec<Ty>) -> Option<String> {
        let Ty::Object(id, args) = ty else {
            return Some(format!("{} is not a key type", self.type_name(ty)));
        };
        let same = |seen: &Ty| matches!(seen, Ty::Object(seen_id, _) if seen_id == id);
        if let Some(at) = visiting.iter().rposition(same)
            && !visiting[at..].iter().any(|seen| matches!(seen, Ty::Variant(..)))
        {
            return Some(format!("{} contains itself", self.type_name(ty)));
        }
        if Self::key_walk_ends(ty, visiting) {
            return None;
        }
        let info = &self.objects[id.0];
        if info.destroy.is_some() {
            return Some(format!("{} has a destroy block", self.type_name(ty)));
        }
        if !info.caps.is_empty() {
            return Some(format!("{} holds views", self.type_name(ty)));
        }
        if crate::lowering::intrinsics::runtime_backed(&self.modules[info.module], &info.name) {
            return Some(format!("{} is held by the runtime and compares by identity", self.type_name(ty)));
        }
        let env: Vec<(ParamId, Ty)> = info.params.iter().copied().zip(args.iter().cloned()).collect();
        visiting.push(ty.clone());
        let problem = info.fields.iter().find_map(|field| {
            let field_ty = field.ty.subst(&env);
            let fits = field_ty.is_map_key() || matches!(field_ty, Ty::Byte | Ty::Error);
            if fits {
                return None;
            }
            match &field_ty {
                Ty::Object(..) | Ty::Variant(..) => self
                    .key_part_problem(&field_ty, visiting)
                    .map(|inner| format!("field \"{}\" ({}): {inner}", field.name, self.type_name(&field_ty))),
                other => Some(format!("field \"{}\" is {}", field.name, self.type_name(other))),
            }
        });
        visiting.pop();
        problem
    }

    pub fn root(&self) -> usize {
        self.modules.len() - 1
    }

    /// Файл корневого модуля (их несколько у многофайлового модуля).
    pub fn is_root(&self, module: usize) -> bool {
        module >= self.root_start
    }

    /// Файлы корня — одно пространство объявлений (§5.1): имя и версия
    /// совпадают, объявления одного файла видны в остальных, повтор имени —
    /// ошибка. Импорты остаются у своего файла.
    fn share_root_names(&mut self) {
        let roots: Vec<usize> = (self.root_start..self.modules.len()).collect();
        let Some((&first, rest)) = roots.split_first() else {
            return;
        };
        let first_program = self.modules[first].program;
        for &module in rest {
            self.current = module;
            let program = self.modules[module].program;
            let (name, other) = (&self.modules[first].name, &self.modules[module].name);
            if name != other {
                let message =
                    format!("source files declare different modules \"{name}\" and \"{other}\"");
                self.error(program.module.span, message);
                continue;
            }
            let (version, other) = (
                first_program.module.version_text(),
                program.module.version_text(),
            );
            if version != other {
                let shown = |version: &str| match version {
                    "" => "no version".to_string(),
                    version => format!("\"{version}\""),
                };
                let message = format!(
                    "module \"{name}\" has conflicting versions {} and {}",
                    shown(&version),
                    shown(&other)
                );
                self.error(program.module.span, message);
            }
        }
        // Повтор имени из предыдущего файла сообщается у позднего объявления.
        for (position, &module) in roots.iter().enumerate() {
            self.current = module;
            let program = self.modules[module].program;
            for item in &program.items {
                let (name, kind) = match item {
                    ast::Item::Object(decl) => (&decl.name, "Object"),
                    ast::Item::Role(decl) => (&decl.name, "Role"),
                    ast::Item::Enum(decl) => (&decl.name, "Enum"),
                    ast::Item::NativeObject(decl) => (&decl.name, "Native object type"),
                    _ => continue,
                };
                if let Some(&earlier) = roots[..position]
                    .iter()
                    .find(|earlier| self.modules[**earlier].own.types.contains_key(&name.text))
                {
                    self.error(
                        name.span,
                        format!("{kind} \"{}\" is already declared in another file of this module", name.text),
                    );
                    // The first declaration, reported in its own file.
                    let first = self.modules[earlier].program.items.iter().find_map(|item| match item {
                        ast::Item::Object(decl) if decl.name.text == name.text => Some(decl.name.span),
                        ast::Item::Role(decl) if decl.name.text == name.text => Some(decl.name.span),
                        ast::Item::Enum(decl) if decl.name.text == name.text => Some(decl.name.span),
                        ast::Item::NativeObject(decl) if decl.name.text == name.text => Some(decl.name.span),
                        _ => None,
                    });
                    if let Some(span) = first {
                        self.errors.push(SemanticError::invalid(
                            earlier,
                            span,
                            format!("{kind} \"{}\" is first declared here", name.text),
                        ));
                    }
                }
            }
        }
        for &module in &roots {
            for &sibling in &roots {
                if sibling == module {
                    continue;
                }
                let own = self.modules[sibling].own.clone();
                let scope = &mut self.modules[module].scope;
                for (name, found) in own.types {
                    scope.types.entry(name).or_insert(found);
                }
                for (name, found) in own.natives {
                    scope.natives.entry(name).or_insert(found);
                }
                for (name, found) in own.consts {
                    scope.consts.entry(name).or_insert(found);
                }
            }
        }
    }

    pub fn set_module(&mut self, module: usize) {
        self.current = module;
    }

    pub fn current_module(&self) -> usize {
        self.current
    }

    pub fn error(&mut self, span: Span, message: impl Into<String>) {
        self.errors
            .push(SemanticError::invalid(self.current, span, message));
    }

    /// An error whose remedy is `text` at `fix` (#1546).
    pub fn error_fixed(&mut self, span: Span, message: impl Into<String>, fix: Span, text: String) {
        let mut error = SemanticError::invalid(self.current, span, message);
        error.fix = Some(crate::diagnostics::Fix { span: fix, text });
        self.errors.push(error);
    }

    /// The source text at `span` of `module`; `None` when the module has no source here.
    pub fn source_text(&self, module: usize, span: Span) -> Option<&str> {
        self.modules[module].source.map(|source| source.slice(span))
    }

    pub fn warn(&mut self, span: Span, message: impl Into<String>) {
        self.warnings
            .push(SemanticError::warning(self.current, span, message));
    }

    pub fn unsupported(&mut self, span: Span, message: impl Into<String>) {
        self.errors
            .push(SemanticError::unsupported(self.current, span, message));
    }

    // ----- системные объявления -----

    fn add_system(&mut self) {
        let module = self.root();
        for (name, cases) in [
            ("Maybe", vec!["some", "none"]),
            ("Presence", vec!["some", "none", "missing"]),
        ] {
            let param = ParamId(self.params.len());
            self.params.push(ParamInfo {
                name: "T".into(),
                bound: None,
                key: false,
                compared: None,
                value: None,
            });
            let mut payloads = vec![Vec::new(); cases.len()];
            payloads[0] = vec![("value".into(), Ty::Param(param))];
            self.enums.push(EnumInfo {
                name: name.into(),
                module,
                params: vec![param],
                payloads,
                variant: true,
                error: false,
                recursive: false,
                cases: cases.into_iter().map(str::to_string).collect(),
                span: Span::empty(0),
            });
        }
        self.roles.push(RoleInfo {
            name: "Error".to_string(),
            module,
            params: Vec::new(),
            methods: vec![RoleMethod {
                name: "text".to_string(),
                params: Vec::new(),
                result: Some(Ty::Str),
                variadic: false,
                is_async: false,
            }],
            decl: None,
        });
        let getter = |name: &str| MethodInfo {
            name: name.to_string(),
            params: Vec::new(),
            result: Some(Ty::Str),
            successor: false,
            hidden: false,
            variadic: false,
            is_async: false,
            decl: None,
        };
        for (name, methods) in [
            ("NativeFailure", NATIVE_FAILURE_METHODS.to_vec()),
            ("Cancelled", vec!["text"]),
        ] {
            self.objects.push(ObjectInfo {
                method_names: Default::default(),
                name: name.to_string(),
                module,
                params: Vec::new(),
                fields: Vec::new(),
                ctors: Vec::new(),
                ctors_refused: false,
                methods: methods.into_iter().map(getter).collect(),
                does: vec![(RoleId(0), Vec::new())],
                destroy: None,
                caps: Vec::new(),
                decl: None,
            });
        }
    }

    /// Системное имя типа: видно без импорта, если его не перекрыло своё.
    fn system_type(&self, name: &str) -> Option<Ty> {
        match name {
            "Error" => Some(Ty::role(self.system.error)),
            "NativeFailure" => Some(Ty::object(self.system.native_failure)),
            "Cancelled" => Some(Ty::object(self.system.cancelled)),
            _ => None,
        }
    }

    pub fn is_system_object(&self, id: ObjectId) -> bool {
        id == self.system.native_failure || id == self.system.cancelled || self.is_adapter(id)
    }

    pub fn is_adapter(&self, id: ObjectId) -> bool {
        let adapters = self.adapters;
        [
            adapters.array_sequence,
            adapters.array_cursor,
            adapters.scalar_order,
            adapters.byte_array_source,
            adapters.string_source,
        ]
        .contains(&Some(id))
    }

    // ----- проход 1: имена -----

    fn new_params(&mut self, generics: &[ast::GenericParam]) -> Vec<ParamId> {
        generics
            .iter()
            .map(|param| {
                // A system type name cannot be a type parameter either (#1005);
                // the parameter is still registered, so its uses do not cascade.
                if let Some(message) = reserved_type_name(&param.name.text) {
                    self.error(param.name.span, format!("{message}; it cannot name a type parameter"));
                }
                self.params.push(ParamInfo {
                    name: param.name.text.clone(),
                    bound: None,
                    key: false,
                    compared: None,
                    value: None,
                });
                ParamId(self.params.len() - 1)
            })
            .collect()
    }

    fn own_type(&self, module: usize, name: &str) -> Option<TypeRef> {
        self.modules[module].own.types.get(name).copied()
    }

    /// The module declaring `ty`, named for a diagnostic: both sources of a
    /// conflicting name are shown (H-16).
    fn origin(&self, ty: TypeRef) -> String {
        let module = match ty {
            TypeRef::Object(id) => self.objects[id.0].module,
            TypeRef::Role(id) => self.roles[id.0].module,
            TypeRef::Enum(id) => self.enums[id.0].module,
            TypeRef::Handle(id) => self.handles[id.0].module,
        };
        format!("module \"{}\"", self.modules[module].name)
    }

    fn register_names(&mut self, module: usize) {
        let program = self.modules[module].program;
        for item in &program.items {
            match item {
                ast::Item::Object(decl) => {
                    let name = &decl.name.text;
                    if let Some(message) = reserved_type_name(name) {
                        self.error(decl.name.span, message);
                        continue;
                    }
                    match self.own_type(module, name) {
                        Some(TypeRef::Handle(_)) => {
                            self.error(
                                decl.name.span,
                                format!("Type name \"{name}\" conflicts with another declaration"),
                            );
                            continue;
                        }
                        Some(_) => {
                            self.error(
                                decl.name.span,
                                format!("Object \"{name}\" is already declared"),
                            );
                            continue;
                        }
                        None => {}
                    }
                    let params = self.new_params(&decl.generics);
                    let id = ObjectId(self.objects.len());
                    self.objects.push(ObjectInfo {
                        method_names: Default::default(),
                        name: name.clone(),
                        module,
                        params,
                        fields: Vec::new(),
                        ctors: Vec::new(),
                        ctors_refused: false,
                        methods: Vec::new(),
                        does: Vec::new(),
                        destroy: None,
                        caps: Vec::new(),
                        decl: Some(decl),
                    });
                    // Имена caps известны раньше типов: `Owner::Cap` — тип.
                    for member in &decl.members {
                        if let ast::ObjectMember::Cap(cap) = member {
                            self.add_cap(id, cap, false);
                        }
                    }
                    self.modules[module]
                        .own
                        .types
                        .insert(name.clone(), TypeRef::Object(id));
                }
                ast::Item::Role(decl) => {
                    let name = &decl.name.text;
                    if let Some(message) = reserved_type_name(name) {
                        self.error(decl.name.span, message);
                        continue;
                    }
                    if self.own_type(module, name).is_some() {
                        self.error(
                            decl.name.span,
                            format!("Role \"{name}\" is already declared"),
                        );
                        continue;
                    }
                    let params = self.new_params(&decl.generics);
                    let id = RoleId(self.roles.len());
                    self.roles.push(RoleInfo {
                        name: name.clone(),
                        module,
                        params,
                        methods: Vec::new(),
                        decl: Some(decl),
                    });
                    self.modules[module]
                        .own
                        .types
                        .insert(name.clone(), TypeRef::Role(id));
                }
                ast::Item::Enum(decl) => {
                    let name = &decl.name.text;
                    if let Some(message) = reserved_type_name(name) {
                        self.error(decl.name.span, message);
                        continue;
                    }
                    if self.own_type(module, name).is_some() {
                        self.error(
                            decl.name.span,
                            format!("Enum \"{name}\" is already declared"),
                        );
                        continue;
                    }
                    // A value of an enum is one of its cases, so an enum needs at
                    // least one (#966). Reported at the name; the enum is still
                    // registered, so its uses do not cascade into more errors.
                    if decl.cases.is_empty() {
                        self.error(
                            decl.name.span,
                            format!("Enum \"{name}\" has no cases; an enum needs at least one"),
                        );
                    }
                    // Ordinals follow `cases`; `seen` answers "declared already?" (#475).
                    let mut cases: Vec<String> = Vec::with_capacity(decl.cases.len());
                    let mut seen: HashSet<&str> = HashSet::with_capacity(decl.cases.len());
                    for case in &decl.cases {
                        if !seen.insert(case.text.as_str()) {
                            self.error(
                                case.span,
                                format!("Enum \"{name}\" already has case \"{}\"", case.text),
                            );
                            continue;
                        }
                        cases.push(case.text.clone());
                    }
                    let error = match &decl.role {
                        Some(role) if role.text != "Error" => {
                            self.error(
                                role.span,
                                format!(
                                    "An enum can only be declared \"is Error\", not \"is {}\"",
                                    role.text
                                ),
                            );
                            false
                        }
                        Some(role) if !decl.generics.is_empty() => {
                            self.error(
                                role.span,
                                format!("Error enum \"{name}\" cannot have type parameters"),
                            );
                            false
                        }
                        Some(_) => true,
                        None => false,
                    };
                    let id = EnumId(self.enums.len());
                    let params = self.new_params(&decl.generics);
                    self.enums.push(EnumInfo {
                        params,
                        payloads: vec![Vec::new(); cases.len()],
                        // Error enum — всегда вариантный: полный match и объект в OIR.
                        variant: error
                            || !decl.generics.is_empty()
                            || decl.payloads.iter().any(|p| !p.is_empty()),
                        error,
                        recursive: false,
                        name: name.clone(),
                        module,
                        cases,
                        span: decl.span,
                    });
                    self.modules[module]
                        .own
                        .types
                        .insert(name.clone(), TypeRef::Enum(id));
                }
                ast::Item::NativeObject(decl) => {
                    let name = &decl.name.text;
                    if let Some(message) = reserved_type_name(name) {
                        self.error(decl.name.span, message);
                        continue;
                    }
                    if let Some(existing) = self.own_type(module, name) {
                        let message = match existing {
                            TypeRef::Handle(_) => {
                                format!("Native object type \"{name}\" is already declared")
                            }
                            _ => format!("Type name \"{name}\" conflicts with another declaration"),
                        };
                        self.error(decl.name.span, message);
                        continue;
                    }
                    let id = HandleId(self.handles.len());
                    self.handles.push(HandleInfo {
                        name: name.clone(),
                        module,
                        span: decl.span,
                    });
                    self.modules[module]
                        .own
                        .types
                        .insert(name.clone(), TypeRef::Handle(id));
                }
                ast::Item::NativeAction(decl) => {
                    let name = &decl.name.text;
                    if matches!(name.as_str(), "int" | "string" | "byte" | "float" | "rat") {
                        self.error(
                            decl.name.span,
                            format!(
                                "Native declaration \"{name}\" conflicts with builtin callable \"{name}\""
                            ),
                        );
                        continue;
                    }
                    if self.modules[module].own.natives.contains_key(name) {
                        self.error(
                            decl.name.span,
                            format!("Native declaration \"{name}\" is already visible"),
                        );
                        continue;
                    }
                    let index = self.natives.len();
                    self.natives.push(NativeInfo {
                        name: name.clone(),
                        module,
                        params: Vec::new(),
                        result: None,
                        variadic: false,
                        is_async: decl.is_async,
                        decl,
                    });
                    self.modules[module].own.natives.insert(name.clone(), index);
                }
                ast::Item::Const(decl) => {
                    let name = &decl.name.text;
                    let own = &self.modules[module].own;
                    if own.consts.contains_key(name) || own.natives.contains_key(name) {
                        self.error(decl.name.span, format!("Constant \"{name}\" is already declared"));
                        continue;
                    }
                    let index = self.consts.len();
                    self.consts.push(ConstInfo {
                        name: name.clone(),
                        module,
                        decl,
                    });
                    self.modules[module].own.consts.insert(name.clone(), index);
                }
                ast::Item::Action(_) | ast::Item::Test(_) | ast::Item::Cap(_) => {}
            }
        }
        // Внешние caps — после всех имён модуля: владелец может идти позже.
        for item in &program.items {
            let ast::Item::Cap(cap) = item else {
                continue;
            };
            let owner = cap
                .owner
                .as_ref()
                .expect("module-scope caps name their owner");
            match self.own_type(module, &owner.text) {
                Some(TypeRef::Object(id)) => self.add_cap(id, cap, true),
                _ => self.error(
                    owner.span,
                    format!(
                        "View owner \"{}\" must be an object declared in this module",
                        owner.text
                    ),
                ),
            }
        }
        let own = self.modules[module].own.clone();
        self.modules[module].scope = own;
    }

    fn add_cap(&mut self, object: ObjectId, cap: &'a ast::CapDecl, external: bool) {
        if self.objects[object.0]
            .caps
            .iter()
            .any(|other| other.name == cap.name.text)
        {
            self.error(cap.name.span, format!("Duplicate view {}", cap.name.text));
            return;
        }
        self.objects[object.0].caps.push(CapInfo {
            name: cap.name.text.clone(),
            fields: Vec::new(),
            span: cap.span,
            external,
            decl: cap,
        });
    }

    /// Типы вычисляемых полей caps объекта.
    fn collect_caps(&mut self, object: ObjectId) {
        let scope = self.object_scope(object);
        for index in 0..self.objects[object.0].caps.len() {
            let decl = self.objects[object.0].caps[index].decl;
            let mut fields: Vec<(String, Ty, &'a ast::Block)> = Vec::new();
            for field in &decl.fields {
                if fields.iter().any(|(other, _, _)| *other == field.name.text) {
                    self.error(
                        field.name.span,
                        format!("Duplicate computed field {}", field.name.text),
                    );
                    continue;
                }
                let ty = self.resolve(&field.ty, &scope);
                fields.push((field.name.text.clone(), ty, &field.body));
            }
            self.objects[object.0].caps[index].fields = fields;
        }
    }

    // ----- проход 2: импорты -----

    fn expose_imports(&mut self, module: usize) {
        let imports = self.modules[module].imports.clone();
        let program = self.modules[module].program;
        for import in &program.imports {
            let mut files = imports.iter().filter(|(_, from)| std::ptr::eq(*from, import)).map(|(file, _)| *file);
            if import.folder().is_some() {
                let files = files.collect();
                self.expose_folder(module, files, import);
                continue;
            }
            // Without an import walk (a single file analyzed alone) an import has no module.
            let Some(dependency) = files.next() else { continue };
            let path = import.path.literal.value.clone();
            let mut taken: Vec<String> = Vec::new();
            for name in &import.take {
                if taken.contains(&name.text) {
                    self.error(
                        name.span,
                        format!("Import \"{path}\" already takes \"{}\"", name.text),
                    );
                    continue;
                }
                if self.modules[dependency].hidden.contains(&name.text) {
                    self.error(
                        name.span,
                        format!(
                            "Import \"{path}\" cannot take hidden declaration \"{}\"",
                            name.text
                        ),
                    );
                    continue;
                }
                let own = &self.modules[dependency].own;
                if !own.types.contains_key(&name.text)
                    && !own.natives.contains_key(&name.text)
                    && !own.consts.contains_key(&name.text)
                {
                    self.error(
                        name.span,
                        format!("Import \"{path}\" has no declaration \"{}\"", name.text),
                    );
                    continue;
                }
                taken.push(name.text.clone());
            }
            match &import.alias {
                // `take` без `as`: только голые имена, без пространства имён.
                None if !import.take.is_empty() => {
                    for text in &taken {
                        self.bind_taken(module, dependency, text, import.span);
                    }
                }
                _ => {
                    let only = (!import.take.is_empty()).then(|| taken.clone());
                    self.name_space(module, import, Namespace { modules: vec![dependency], folder: None, only });
                }
            }
        }
    }

    /// The namespace of `import` in `module`; one name stands for one module or folder.
    fn name_space(&mut self, module: usize, import: &ast::ImportDecl, space: Namespace) {
        let name = import.namespace();
        if let Some(existing) = self.modules[module].namespaces.get(name)
            && (existing.folder != space.folder || existing.folder.is_none() && existing.modules != space.modules) {
                let describe = |space: &Namespace| match &space.folder {
                    Some(folder) => format!("folder \"{folder}\""),
                    None => format!("module \"{}\"", self.modules[space.modules[0]].name),
                };
                let message = format!(
                    "Namespace \"{name}\" is already declared for {}; this import names {}",
                    describe(existing),
                    describe(&space)
                );
                self.error(import.span, message);
                return;
            }
        self.modules[module].namespaces.insert(name.to_string(), space);
    }

    /// `import "DIR/*"` (#1534): `files` are the folder's files that declare the names `module` uses.
    fn expose_folder(&mut self, module: usize, files: Vec<usize>, import: &'a ast::ImportDecl) {
        let path = &import.path.literal.value;
        let mut taken: Vec<String> = Vec::new();
        for name in &import.take {
            let owners = self.declaring(&files, &name.text);
            if taken.contains(&name.text) {
                self.error(name.span, format!("Import \"{path}\" already takes \"{}\"", name.text));
            } else if owners.len() > 1 {
                let message = self.declared_twice(&name.text, path, &owners);
                self.error(name.span, message);
            } else if let Some(owner) = owners.first() {
                taken.push(name.text.clone());
                if import.alias.is_none() {
                    self.bind_taken(module, *owner, &name.text, import.span);
                }
            } else if files.iter().any(|file| self.modules[*file].hidden.contains(&name.text)) {
                self.error(name.span, format!("Import \"{path}\" cannot take hidden declaration \"{}\"", name.text));
            } else {
                self.error(name.span, format!("Import \"{path}\" has no declaration \"{}\"", name.text));
            }
        }
        if import.alias.is_some() || import.take.is_empty() {
            let only = (!import.take.is_empty()).then_some(taken);
            self.name_space(module, import, Namespace { modules: files, folder: Some(path.clone()), only });
        }
    }

    /// The modules among `files` with a public declaration `name`.
    fn declaring(&self, files: &[usize], name: &str) -> Vec<usize> {
        let declares = |file: &&usize| {
            let module = &self.modules[**file];
            let own = &module.own;
            !module.hidden.contains(name)
                && (own.types.contains_key(name) || own.natives.contains_key(name) || own.consts.contains_key(name))
        };
        files.iter().filter(declares).copied().collect()
    }

    fn declared_twice(&self, name: &str, folder: &str, owners: &[usize]) -> String {
        let file = |owner: &usize| {
            let module = &self.modules[*owner];
            format!("\"{}\"", module.source.map_or(module.name.as_str(), |source| source.name()))
        };
        let files: Vec<String> = owners.iter().map(file).collect();
        format!("\"{name}\" of \"{folder}\" is declared in {}; import the file you mean", files.join(" and "))
    }

    /// The module that `namespace.name` of `module` is declared in: `None` when there is none, or more than one.
    fn qualified_owner(&self, module: usize, namespace: &str, name: &str) -> Option<usize> {
        let space = self.modules[module].namespaces.get(namespace)?;
        if space.only.as_ref().is_some_and(|only| !only.iter().any(|taken| taken == name)) {
            return None;
        }
        match self.declaring(&space.modules, name)[..] {
            [owner] => Some(owner),
            _ => None,
        }
    }

    fn bind_taken(&mut self, module: usize, dependency: usize, text: &str, span: Span) {
        let own = self.modules[dependency].own.clone();
        if let Some(found) = own.types.get(text) {
            let scope = &self.modules[module].scope;
            if let Some(existing) = scope.types.get(text)
                && existing != found {
                    let kind = match existing {
                        TypeRef::Object(_) => "Object",
                        TypeRef::Role(_) => "Role",
                        TypeRef::Enum(_) => "Enum",
                        TypeRef::Handle(_) => "Type",
                    };
                    let (first, second) = (self.origin(*existing), self.origin(*found));
                    self.error(span, format!("{kind} \"{text}\" is already declared by {first}; this import takes another from {second}"));
                    return;
                }
            self.modules[module]
                .scope
                .types
                .insert(text.to_string(), *found);
        }
        if let Some(found) = own.natives.get(text) {
            let scope = &self.modules[module].scope;
            if scope
                .natives
                .get(text)
                .is_some_and(|existing| existing != found)
            {
                self.error(
                    span,
                    format!("Native declaration \"{text}\" is already visible"),
                );
                return;
            }
            self.modules[module]
                .scope
                .natives
                .insert(text.to_string(), *found);
        }
        if let Some(found) = own.consts.get(text) {
            if self.modules[module].scope.consts.get(text).is_some_and(|existing| existing != found) {
                self.error(span, format!("Constant \"{text}\" is already visible"));
                return;
            }
            self.modules[module].scope.consts.insert(text.to_string(), *found);
        }
    }

    // ----- разрешение имён -----

    /// Тип по имени в области модуля `module` (`None` — не объявлен).
    pub fn find_type(&self, module: usize, name: &str) -> Option<TypeRef> {
        self.modules[module]
            .scope
            .types
            .get(name)
            .copied()
            .or(match name {
                "Maybe" => Some(TypeRef::Enum(EnumId(0))),
                "Presence" => Some(TypeRef::Enum(EnumId(1))),
                _ => None,
            })
    }

    /// `ns.Name`: собственное объявление модуля пространства имён.
    pub fn find_qualified(&self, module: usize, namespace: &str, name: &str) -> Option<TypeRef> {
        self.modules[self.qualified_owner(module, namespace, name)?].own.types.get(name).copied()
    }

    /// `ns.Name` называет `hidden` объявление модуля `ns` или имя двух файлов папки (#1534): текст ошибки.
    pub fn refused_qualified(&self, module: usize, namespace: &str, name: &str) -> Option<String> {
        let space = self.modules[module].namespaces.get(namespace)?;
        if let Some(folder) = &space.folder {
            let owners = self.declaring(&space.modules, name);
            if owners.len() > 1 {
                return Some(self.declared_twice(name, folder, &owners));
            }
            if !owners.is_empty() {
                return None;
            }
        }
        let owner = space.modules.iter().map(|owner| &self.modules[*owner]).find(|owner| owner.hidden.contains(name))?;
        Some(format!("Type \"{namespace}.{name}\" is hidden in module \"{}\"", owner.name))
    }

    /// `NAME`: константа модуля или взятая импортом (#153).
    /// Evaluated source key for editor and documentation consumers after analysis.
    pub fn action_key(&self, module: usize, key: &ast::Expr) -> Option<String> {
        self.action_key_in(module, key, module)
    }

    /// An action as its declaration names it in messages (#1634): `get(=> "email")` for a keyed action, whose
    /// registry name is the internal `get$key$0`, with the key as written (`get(=> PHONE)`); the plain name
    /// otherwise.
    pub fn action_display(&self, module: usize, method: &MethodInfo<'_>) -> String {
        let Some(decl) = method.decl else {
            return method.name.clone();
        };
        match decl.keyed.as_deref() {
            Some((_, key)) => {
                // The key as written (`PHONE`), as lint names it; its value when the text is not at hand.
                let written = self.modules[module].source.and_then(|source| source.text().get(key.span.start as usize..key.span.end as usize));
                let key = written.map(str::to_string).or_else(|| self.action_key(module, key)).unwrap_or_else(|| "…".to_string());
                format!("{}(=> {key})", decl.name.text)
            }
            None => decl.name.text.clone(),
        }
    }

    pub(crate) fn action_key_in(&self, module: usize, key: &ast::Expr, context: usize) -> Option<String> {
        self.key_values.get(&(module, key.span)).and_then(|(_, value)| value.accessible_source_in(self, context))
    }

    pub fn find_const(&self, module: usize, name: &str) -> Option<usize> {
        self.modules[module].scope.consts.get(name).copied()
    }

    /// `ns.NAME`: открытая константа модуля пространства имён.
    pub fn find_qualified_const(&self, module: usize, namespace: &str, name: &str) -> Option<usize> {
        self.modules[self.qualified_owner(module, namespace, name)?].own.consts.get(name).copied()
    }

    pub fn find_native(&self, module: usize, name: &str) -> Option<usize> {
        self.modules[module].scope.natives.get(name).copied()
    }

    pub fn find_qualified_native(
        &self,
        module: usize,
        namespace: &str,
        name: &str,
    ) -> Option<usize> {
        self.modules[self.qualified_owner(module, namespace, name)?].own.natives.get(name).copied()
    }

    pub fn is_namespace(&self, module: usize, name: &str) -> bool {
        self.modules[module].namespaces.contains_key(name)
    }

    /// Тип, записанный в объявлении или теле. `params` — видимые параметры
    /// типа (имя → параметр). Ошибка сообщается, результат — `Ty::Error`.
    pub fn resolve(&mut self, ty: &ast::TypeExpr, params: &[(String, ParamId)]) -> Ty {
        match &ty.kind {
            ast::TypeKind::Array(element) => Ty::array(self.resolve(element, params)),
            ast::TypeKind::Map { key, value } => {
                let key_type = self.resolve(key, params);
                let value_type = self.resolve(value, params);
                // A parameter used as a key bounds its argument to key types (#242), also as a key variant's
                // argument (#289): `%Maybe<T>:V` keys on a `T`.
                self.mark_key_params(&key_type);
                if matches!(key_type, Ty::Object(..) | Ty::Variant(..)) {
                    // Поля объекта ещё могут быть не собраны: проверка в конце.
                    self.pending_keys.push((self.current, key_type.clone(), key.span));
                } else if !key_type.is_error()
                    && !key_type.is_map_key()
                    && !matches!(key_type, Ty::Param(_))
                {
                    self.error(
                        key.span,
                        format!(
                            "Map key type {} is not a scalar key type",
                            self.type_name(&key_type)
                        ),
                    );
                    return Ty::Error;
                }
                Ty::map(key_type, value_type)
            }
            ast::TypeKind::Action {
                is_async,
                params: action_params,
                result,
            } => {
                let resolved = action_params
                    .iter()
                    .map(|param| self.resolve(param, params))
                    .collect();
                let result = match result {
                    ast::ActionResult::Void(_) => None,
                    ast::ActionResult::Type(result) => Some(self.resolve(result, params)),
                };
                Ty::Action(Box::new(ActionTy {
                    is_async: *is_async,
                    params: resolved,
                    result,
                    written: true,
                }))
            }
            ast::TypeKind::Nested { owner, name } => {
                let owner_type = self.resolve(owner, params);
                match owner_type {
                    Ty::Object(id, args) => {
                        match self.objects[id.0]
                            .caps
                            .iter()
                            .position(|cap| cap.name == name.text)
                        {
                            Some(cap) => Ty::Cap(id, args, cap),
                            None => {
                                self.error(
                                    name.span,
                                    format!("Object has no view \"{}\"", name.text),
                                );
                                Ty::Error
                            }
                        }
                    }
                    Ty::Error => Ty::Error,
                    other => {
                        self.error(
                            ty.span,
                            format!("Type {} has no views", self.type_name(&other)),
                        );
                        Ty::Error
                    }
                }
            }
            ast::TypeKind::Named { path, args } => self.resolve_named(ty, path, args, params),
        }
    }

    fn resolve_named(
        &mut self,
        ty: &ast::TypeExpr,
        path: &[ast::Name],
        args: &[ast::TypeExpr],
        params: &[(String, ParamId)],
    ) -> Ty {
        let module = self.current;
        let found = match path {
            [name] => {
                if let Some((_, param)) = params.iter().rev().find(|(text, _)| *text == name.text) {
                    if !args.is_empty() {
                        self.error(
                            ty.span,
                            format!(
                                "Type parameter \"{}\" cannot accept type arguments",
                                name.text
                            ),
                        );
                        return Ty::Error;
                    }
                    return Ty::Param(*param);
                }
                let builtin = match name.text.as_str() {
                    "int" => Some(Ty::Int),
                    "bool" => Some(Ty::Bool),
                    "byte" => Some(Ty::Byte),
                    "float" => Some(Ty::Float),
                    "rat" => Some(Ty::Rat),
                    "char" => Some(Ty::Char),
                    "string" => Some(Ty::Str),
                    "any" => Some(Ty::Any),
                    _ => None,
                };
                if let Some(builtin) = builtin {
                    if !args.is_empty() {
                        self.error(
                            ty.span,
                            format!(
                                "Type \"{}\" is not generic and cannot accept type arguments",
                                name.text
                            ),
                        );
                        return Ty::Error;
                    }
                    return builtin;
                }
                if name.text == "Future" {
                    let [arg] = args else {
                        self.error(
                            ty.span,
                            format!(
                                "Generic type \"Future\" expects 1 type argument(s), got {}",
                                args.len()
                            ),
                        );
                        return Ty::Error;
                    };
                    let inner = self.resolve(arg, params);
                    return Ty::Future(Some(Box::new(inner)));
                }
                match self.find_type(module, &name.text) {
                    Some(found) => found,
                    None => match self.system_type(&name.text) {
                        Some(system) => {
                            if !args.is_empty() {
                                self.error(
                                    ty.span,
                                    format!(
                                        "Type \"{}\" is not generic and cannot accept type arguments",
                                        name.text
                                    ),
                                );
                                return Ty::Error;
                            }
                            return system;
                        }
                        None => {
                            self.error(
                                name.span,
                                format!("Type \"{}\" is not declared", name.text),
                            );
                            return Ty::Error;
                        }
                    },
                }
            }
            [namespace, name] => match self.find_qualified(module, &namespace.text, &name.text) {
                Some(found) => found,
                None => {
                    let message = if let Some(hidden) =
                        self.refused_qualified(module, &namespace.text, &name.text)
                    {
                        hidden
                    } else if self.is_namespace(module, &namespace.text) {
                        format!(
                            "Namespace \"{}\" has no type \"{}\"",
                            namespace.text, name.text
                        )
                    } else {
                        format!("Namespace \"{}\" is not imported", namespace.text)
                    };
                    self.error(ty.span, message);
                    return Ty::Error;
                }
            },
            _ => {
                self.error(ty.span, "Qualified type names have one namespace");
                return Ty::Error;
            }
        };
        let display = path.last().expect("named types have a name").text.clone();
        let arity = match found {
            TypeRef::Object(id) => self.objects[id.0].params.len(),
            TypeRef::Role(id) => self.roles[id.0].params.len(),
            TypeRef::Enum(id) => self.enums[id.0].params.len(),
            TypeRef::Handle(_) => 0,
        };
        if arity == 0 && !args.is_empty() {
            self.error(
                ty.span,
                format!("Type \"{display}\" is not generic and cannot accept type arguments"),
            );
            return Ty::Error;
        }
        if arity != args.len() {
            self.error(
                ty.span,
                format!(
                    "Generic type \"{display}\" expects {arity} type argument(s), got {}",
                    args.len()
                ),
            );
            return Ty::Error;
        }
        let resolved: Vec<Ty> = args.iter().map(|arg| self.resolve(arg, params)).collect();
        let result = match found {
            TypeRef::Object(id) => Ty::Object(id, resolved),
            TypeRef::Role(id) => Ty::Role(id, resolved),
            TypeRef::Enum(id) if self.enums[id.0].variant => Ty::Variant(id, resolved),
            TypeRef::Enum(id) => Ty::Enum(id),
            TypeRef::Handle(id) => Ty::Handle(id),
        };
        if arity > 0 {
            self.note_equality_instance(&result, ty.span);
            self.pending_bounds
                .push((self.current, result.clone(), ty.span));
        }
        result
    }

    /// Equality needs every nominal specialization, even an annotation whose initializer diverges.
    pub fn note_equality_instance(&mut self, ty: &Ty, span: Span) {
        if matches!(ty, Ty::Object(_, args) | Ty::Role(_, args) | Ty::Variant(_, args) if !args.is_empty()) {
            self.equality_uses.push((self.current, ty.clone(), span));
        }
    }

    /// Ограничения параметров применённого generic-типа.
    fn check_bounds(&mut self, ty: &Ty, span: Span) {
        let Ty::Object(id, args) = ty else {
            return;
        };
        self.key_uses.push((self.current, *id, args.clone(), span));
        let params = self.objects[id.0].params.clone();
        let env: Vec<(ParamId, Ty)> = params.iter().copied().zip(args.iter().cloned()).collect();
        for (param, arg) in params.iter().zip(args) {
            let Some(bound) = self.params[param.0].bound.clone() else {
                continue;
            };
            let required = bound.subst(&env);
            if arg.is_error() || matches!(arg, Ty::Param(_)) {
                continue;
            }
            if !self.satisfies_bound(arg, &required) {
                let message = self.bound_refusal(self.current, *param, *id, arg, &required);
                self.error(span, message);
            }
        }
    }

    // ----- проход 3: сигнатуры ролей, natives, точка входа -----

    fn param_scope(&self, params: &[ParamId]) -> Vec<(String, ParamId)> {
        params
            .iter()
            .map(|param| (self.params[param.0].name.clone(), *param))
            .collect()
    }

    fn resolve_bounds(
        &mut self,
        generics: &[ast::GenericParam],
        params: &[ParamId],
        owner: &str,
        kind: &str,
    ) {
        let scope = self.param_scope(params);
        for (generic, param) in generics.iter().zip(params) {
            let Some(bound) = &generic.bound else {
                continue;
            };
            let ty = self.resolve(bound, &scope);
            match ty {
                Ty::Role(..) => self.params[param.0].bound = Some(ty),
                Ty::Error => {}
                other => {
                    let message = format!(
                        "Generic bound \"{}\" on {kind} \"{owner}\" must be a role",
                        self.type_name(&other)
                    );
                    self.error(bound.span, message);
                }
            }
        }
    }

    /// Recursive variants (#287). A variant may name itself in its payloads, directly or through arrays, maps,
    /// objects, other variants and type arguments; such a value is a chain of references, which the runtime, its
    /// collector, `destroy` and its iterative `==` already walk without a depth limit. Three are refused: an error
    /// enum (its `text()` is generated field by field), a variant no case of which can be built without itself (no
    /// value of it could ever exist), and one whose recursive uses grow their type arguments without bound
    /// (instantiation would not end).
    fn check_variant_recursion(&mut self) {
        let count = self.enums.len();
        let own = |reg: &Registry<'_>, index: usize| {
            Ty::Variant(EnumId(index), reg.enums[index].params.iter().copied().map(Ty::Param).collect())
        };
        let recursive: Vec<bool> = (0..count)
            .map(|index| self.enums[index].variant && reaches(self, index))
            .collect();
        for (index, &flag) in recursive.iter().enumerate() {
            self.enums[index].recursive = flag;
        }
        for index in 0..count {
            if !recursive[index] {
                continue;
            }
            let decl = &self.enums[index];
            let (span, module, name) = (decl.span, decl.module, decl.name.clone());
            let message = if decl.error {
                Some(format!("Recursive variant \"{name}\" is an error enum; an error cannot contain itself"))
            } else if !bounded(self, index, &recursive) {
                Some(format!("Recursive variant \"{name}\" grows its type arguments without bound"))
            } else if !inhabited(self, &own(self, index), &mut Vec::new(), &mut HashSet::new()) {
                Some(format!("Recursive variant \"{name}\" has no case that ends the recursion"))
            } else {
                None
            };
            if let Some(message) = message {
                self.current = module;
                self.error(span, message);
            }
        }

        /// Whether the variant `target` is reachable from its own payloads.
        fn reaches(reg: &Registry<'_>, target: usize) -> bool {
            let mut enums = vec![false; reg.enums.len()];
            let mut objects = vec![false; reg.objects.len()];
            let mut stack: Vec<&Ty> = reg.enums[target].payloads.iter().flatten().map(|(_, ty)| ty).collect();
            while let Some(ty) = stack.pop() {
                match ty {
                    Ty::Variant(id, args) => {
                        if id.0 == target {
                            return true;
                        }
                        stack.extend(args.iter());
                        if !enums[id.0] {
                            enums[id.0] = true;
                            stack.extend(reg.enums[id.0].payloads.iter().flatten().map(|(_, ty)| ty));
                        }
                    }
                    Ty::Object(id, args) => {
                        stack.extend(args.iter());
                        if !objects[id.0] {
                            objects[id.0] = true;
                            stack.extend(reg.objects[id.0].fields.iter().map(|field| &field.ty));
                        }
                    }
                    other => parts(other, &mut stack),
                }
            }
            false
        }

        /// The types a type is made of, other than a variant's or an object's own payloads and fields: element,
        /// key and value, type arguments (of roles and caps too), an action's parameters and result, a future's
        /// value.
        fn parts<'t>(ty: &'t Ty, out: &mut Vec<&'t Ty>) {
            match ty {
                Ty::Array(inner) | Ty::Successor(inner) | Ty::Varargs(inner) => out.push(inner),
                Ty::Map(key, value) => out.extend([&**key, &**value]),
                Ty::Future(inner) => out.extend(inner.iter().map(|inner| &**inner)),
                Ty::Object(_, args) | Ty::Role(_, args) | Ty::Variant(_, args) | Ty::Cap(_, args, _) => out.extend(args.iter()),
                Ty::Action(action) => out.extend(action.params.iter().chain(action.result.iter())),
                _ => {}
            }
        }

        /// The number of nodes in `ty`, counted up to `cap` (a substitution can double a type each time).
        fn size_up_to(ty: &Ty, cap: usize) -> usize {
            let mut count = 0;
            let mut stack = vec![ty];
            while let Some(ty) = stack.pop() {
                count += 1;
                if count > cap {
                    break;
                }
                parts(ty, &mut stack);
            }
            count
        }

        /// Whether a value of `ty` can be built without one of the types on `building` (least fixpoint): an empty
        /// array or map, any scalar, a type parameter or a role stands for itself; an object needs every field and a
        /// variant one case with every field.
        fn inhabited(reg: &Registry<'_>, ty: &Ty, building: &mut Vec<Ty>, known: &mut HashSet<Ty>) -> bool {
            match ty {
                Ty::Variant(..) | Ty::Object(..) if known.contains(ty) => true,
                Ty::Variant(..) | Ty::Object(..) if building.contains(ty) || building.len() > MAX_TYPE_DEPTH => false,
                Ty::Variant(id, args) => {
                    let decl = &reg.enums[id.0];
                    let env: Vec<_> = decl.params.iter().copied().zip(args.iter().cloned()).collect();
                    building.push(ty.clone());
                    let found = decl
                        .payloads
                        .iter()
                        .any(|fields| fields.iter().all(|(_, field)| inhabited(reg, &field.subst(&env), building, known)));
                    building.pop();
                    if found {
                        known.insert(ty.clone());
                    }
                    found
                }
                Ty::Object(id, args) => {
                    let decl = &reg.objects[id.0];
                    let env: Vec<_> = decl.params.iter().copied().zip(args.iter().cloned()).collect();
                    building.push(ty.clone());
                    let found = decl.fields.iter().all(|field| inhabited(reg, &field.ty.subst(&env), building, known));
                    building.pop();
                    if found {
                        known.insert(ty.clone());
                    }
                    found
                }
                _ => true,
            }
        }

        /// Whether the instances of recursive variants reachable from `target`'s own type stay finite: at most 1024,
        /// none deeper than MAX_TYPE_DEPTH.
        fn bounded(reg: &Registry<'_>, target: usize, recursive: &[bool]) -> bool {
            let start = Ty::Variant(EnumId(target), reg.enums[target].params.iter().copied().map(Ty::Param).collect());
            let mut seen = vec![start.clone()];
            let mut queue = vec![start];
            let mut objects = Vec::new();
            while let Some(ty) = queue.pop() {
                let fields: Vec<Ty> = match &ty {
                    Ty::Variant(id, args) => {
                        let decl = &reg.enums[id.0];
                        let env: Vec<_> = decl.params.iter().copied().zip(args.iter().cloned()).collect();
                        decl.payloads.iter().flatten().map(|(_, field)| field.subst(&env)).collect()
                    }
                    Ty::Object(id, args) => {
                        let decl = &reg.objects[id.0];
                        let env: Vec<_> = decl.params.iter().copied().zip(args.iter().cloned()).collect();
                        decl.fields.iter().map(|field| field.ty.subst(&env)).collect()
                    }
                    _ => Vec::new(),
                };
                let mut pending: Vec<Ty> = fields;
                while let Some(part) = pending.pop() {
                    // A type past these limits is the growth itself, whatever kind of type carries it.
                    if size_up_to(&part, 4096) > 4096 || part.depth_up_to(MAX_TYPE_DEPTH) > MAX_TYPE_DEPTH {
                        return false;
                    }
                    let mut inner = Vec::new();
                    parts(&part, &mut inner);
                    pending.extend(inner.into_iter().cloned());
                    match &part {
                        Ty::Variant(id, _) if recursive[id.0] && !seen.contains(&part) => {
                            if seen.len() >= 1024 {
                                return false;
                            }
                            seen.push(part.clone());
                            queue.push(part.clone());
                        }
                        Ty::Object(..) if !objects.contains(&part) => {
                            if objects.len() >= 1024 {
                                return false;
                            }
                            objects.push(part.clone());
                            queue.push(part.clone());
                        }
                        _ => {}
                    }
                }
            }
            true
        }
    }

    /// Payload error enum — значения, которые `text()` умеет показать: строки,
    /// числа, `bool`, enum (в том числе другие ошибки) с такими же payload.
    /// The error enum itself, met again in its payloads, is not judged here: a recursive error enum is refused
    /// once, by `check_variant_recursion` (#1463).
    fn check_error_payloads(&mut self) {
        fn shown(reg: &Registry<'_>, ty: &Ty, depth: usize, this: EnumId) -> bool {
            match ty {
                Ty::Str | Ty::Int | Ty::Byte | Ty::Float | Ty::Rat | Ty::Bool | Ty::Enum(_) => true,
                Ty::Variant(id, _) if *id == this => true,
                Ty::Variant(id, args) if depth < 64 => {
                    let decl = &reg.enums[id.0];
                    let env: Vec<(ParamId, Ty)> =
                        decl.params.iter().copied().zip(args.iter().cloned()).collect();
                    decl.payloads
                        .iter()
                        .flatten()
                        .all(|(_, field)| shown(reg, &field.subst(&env), depth + 1, this))
                }
                Ty::Error => true,
                _ => false,
            }
        }
        for index in 0..self.enums.len() {
            if !self.enums[index].error {
                continue;
            }
            let decl = self.enums[index].clone();
            for (field, ty) in decl.payloads.iter().flatten() {
                if !shown(self, ty, 0, EnumId(index)) {
                    self.current = decl.module;
                    let message = format!(
                        "Payload \"{field}\" of error enum \"{}\" has type {}; error payloads are limited to string, int, byte, float, rat, bool and enums with such payloads",
                        decl.name,
                        self.type_name(ty)
                    );
                    self.error(decl.span, message);
                }
            }
        }
    }

    /// `hidden` тип не утекает через публичную сигнатуру: его нельзя назвать
    /// снаружи, значит, и получить в публичном контракте. Публичный объект не
    /// делает скрытую роль: так наружу ушёл бы внутренний контракт.
    fn check_hidden_leaks(&mut self) {
        let mut found: Vec<(usize, Span, String)> = Vec::new();
        let bound_leak = |reg: &Registry<'_>, params: &[ParamId]| {
            params
                .iter()
                .filter_map(|param| reg.params[param.0].bound.as_ref())
                .find_map(|bound| reg.hidden_in(bound))
        };
        for object in &self.objects {
            let Some(decl) = object.decl else {
                continue;
            };
            if self.is_hidden(object.module, &object.name) {
                continue;
            }
            let module = object.module;
            for (role, args) in &object.does {
                let info = &self.roles[role.0];
                if self.is_hidden(info.module, &info.name) {
                    found.push((
                        module,
                        decl.name.span,
                        format!(
                            "Public object \"{}\" does hidden role \"{}\"",
                            object.name, info.name
                        ),
                    ));
                } else if let Some(hidden) = args.iter().find_map(|arg| self.hidden_in(arg)) {
                    found.push((
                        module,
                        decl.name.span,
                        format!(
                            "Public object \"{}\" exposes hidden type \"{hidden}\" in role \"{}\"",
                            object.name, info.name
                        ),
                    ));
                }
            }
            if let Some(hidden) = bound_leak(self, &object.params) {
                found.push((
                    module,
                    decl.name.span,
                    format!(
                        "Type parameter bound of public object \"{}\" exposes hidden type \"{hidden}\"",
                        object.name
                    ),
                ));
            }
            for method in &object.methods {
                let Some(action) = method.decl else {
                    continue;
                };
                if method.hidden {
                    continue;
                }
                let leak = method
                    .params
                    .iter()
                    .map(|(_, ty)| ty)
                    .chain(method.result.iter())
                    .find_map(|ty| self.hidden_in(ty));
                if let Some(hidden) = leak {
                    found.push((
                        module,
                        action.name.span,
                        format!(
                            "Public action \"{}\" of \"{}\" exposes hidden type \"{hidden}\"",
                            self.action_display(module, method),
                            object.name
                        ),
                    ));
                }
            }
            for ctor in &object.ctors {
                let leak = match &ctor.shape {
                    CtorShape::Full { params, .. } => {
                        params.iter().find_map(|(_, ty)| self.hidden_in(ty))
                    }
                    CtorShape::Shorthand { fields, .. } => fields
                        .iter()
                        .find_map(|field| self.hidden_in(&object.fields[*field].ty)),
                };
                if let Some(hidden) = leak {
                    found.push((
                        module,
                        ctor.span,
                        format!(
                            "Constructor of public object \"{}\" exposes hidden type \"{hidden}\"",
                            object.name
                        ),
                    ));
                }
            }
            for cap in &object.caps {
                if let Some((field, hidden)) = cap
                    .fields
                    .iter()
                    .find_map(|(field, ty, _)| self.hidden_in(ty).map(|hidden| (field, hidden)))
                {
                    found.push((
                        module,
                        cap.span,
                        format!(
                            "View \"{}\" field \"{field}\" of public object \"{}\" exposes hidden type \"{hidden}\"",
                            cap.name, object.name
                        ),
                    ));
                }
            }
        }
        for role in &self.roles {
            let Some(decl) = role.decl else {
                continue;
            };
            if self.is_hidden(role.module, &role.name) {
                continue;
            }
            let leak = bound_leak(self, &role.params).or_else(|| {
                role.methods.iter().find_map(|method| {
                    method
                        .params
                        .iter()
                        .map(|(_, ty)| ty)
                        .chain(method.result.iter())
                        .find_map(|ty| self.hidden_in(ty))
                })
            });
            if let Some(hidden) = leak {
                found.push((
                    role.module,
                    decl.name.span,
                    format!(
                        "Public role \"{}\" exposes hidden type \"{hidden}\"",
                        role.name
                    ),
                ));
            }
        }
        for info in &self.enums {
            if info.module >= self.modules.len() || self.is_hidden(info.module, &info.name) {
                continue;
            }
            if let Some((field, hidden)) = info
                .payloads
                .iter()
                .flatten()
                .find_map(|(field, ty)| self.hidden_in(ty).map(|hidden| (field, hidden)))
            {
                found.push((
                    info.module,
                    info.span,
                    format!(
                        "Payload \"{field}\" of public enum \"{}\" exposes hidden type \"{hidden}\"",
                        info.name
                    ),
                ));
            }
        }
        for (module, span, message) in found {
            self.current = module;
            self.error(span, message);
        }
    }

    fn is_hidden(&self, module: usize, name: &str) -> bool {
        self.modules
            .get(module)
            .is_some_and(|info| info.hidden.contains(name))
    }

    /// Первый `hidden` тип внутри типа (с аргументами и элементами).
    pub(super) fn hidden_in(&self, ty: &Ty) -> Option<String> {
        let own = |module: usize, name: &String| self.is_hidden(module, name).then(|| name.clone());
        match ty {
            Ty::Object(id, args) | Ty::Cap(id, args, _) => {
                let info = &self.objects[id.0];
                own(info.module, &info.name).or_else(|| args.iter().find_map(|arg| self.hidden_in(arg)))
            }
            Ty::Role(id, args) => {
                let info = &self.roles[id.0];
                own(info.module, &info.name).or_else(|| args.iter().find_map(|arg| self.hidden_in(arg)))
            }
            Ty::Variant(id, args) => {
                let info = &self.enums[id.0];
                own(info.module, &info.name).or_else(|| args.iter().find_map(|arg| self.hidden_in(arg)))
            }
            Ty::Enum(id) => {
                let info = &self.enums[id.0];
                own(info.module, &info.name)
            }
            Ty::Array(inner) | Ty::Successor(inner) | Ty::Varargs(inner) => self.hidden_in(inner),
            Ty::Future(Some(inner)) => self.hidden_in(inner),
            Ty::Map(key, value) => self.hidden_in(key).or_else(|| self.hidden_in(value)),
            Ty::Action(action) => action
                .params
                .iter()
                .chain(action.result.iter())
                .find_map(|ty| self.hidden_in(ty)),
            _ => None,
        }
    }

    fn collect_enum_payloads(&mut self, module: usize) {
        let mut collected = HashSet::new();
        for item in &self.modules[module].program.items {
            let ast::Item::Enum(decl) = item else {
                continue;
            };
            let Some(TypeRef::Enum(id)) = self.own_type(module, &decl.name.text) else {
                continue;
            };
            // The first declaration of a name is the registered one; its twins were refused there (#1530).
            if !collected.insert(id.0) {
                continue;
            }
            let params = self.enums[id.0].params.clone();
            let names: Vec<_> = decl
                .generics
                .iter()
                .zip(&params)
                .map(|(g, p)| (g.name.text.clone(), *p))
                .collect();
            // Parallel to `EnumInfo::cases`: a repeated case, refused when the enum was registered, is not in them (#1521).
            let mut payloads = Vec::with_capacity(decl.cases.len());
            let mut seen: HashSet<&str> = HashSet::with_capacity(decl.cases.len());
            for (case, fields) in decl.cases.iter().zip(&decl.payloads) {
                let (fields, variadic) = self.signature_params(fields, &names, Some("Enum payloads"));
                if variadic {
                    self.error(decl.span, "Variant payloads cannot be variadic");
                }
                if seen.insert(case.text.as_str()) {
                    payloads.push(fields);
                }
            }
            self.enums[id.0].payloads = payloads;
        }
    }

    /// A native the runtime's table does not name is an extension's (#1463): its types are those of the
    /// extension ABI 1, which has no `any`. Refused here, at the declaration; the binder's refusal at load stays
    /// as the backstop for an SPB made elsewhere.
    fn check_extension_any(&mut self, module: usize, decl: &ast::NativeActionDecl, params: &[(String, Ty)], result: Option<&Ty>) {
        let symbol = format!(
            "{}@{}::{}/{}",
            self.modules[module].name,
            self.modules[module].program.module.major(),
            decl.name.text,
            params.len()
        );
        if okkama_sparrow::abi::Native::resolve(&symbol).is_some() {
            return;
        }
        let name = &decl.name.text;
        for (param, (_, ty)) in decl.params.iter().zip(params) {
            if mentions_any(ty) {
                let message = format!(
                    "Extension native \"{name}\": parameter \"{}\" is {}, and extension ABI 1 has no any",
                    param.name.text,
                    self.type_name(ty)
                );
                self.error(param.name.span, message);
            }
        }
        if let Some(ty) = result.filter(|ty| mentions_any(ty)) {
            let message =
                format!("Extension native \"{name}\": the result is {}, and extension ABI 1 has no any", self.type_name(ty));
            self.error(decl.result.span(), message);
        }
    }

    fn collect_signatures(&mut self, module: usize) {
        let program = self.modules[module].program;
        let root = self.is_root(module);
        for item in &program.items {
            match item {
                ast::Item::Role(decl) => {
                    let Some(TypeRef::Role(id)) = self.own_type(module, &decl.name.text) else {
                        continue;
                    };
                    if self.roles[id.0].decl.map(|known| std::ptr::eq(known, decl)) != Some(true) {
                        continue;
                    }
                    let params = self.roles[id.0].params.clone();
                    self.resolve_bounds(&decl.generics, &params, &decl.name.text, "role");
                    self.collect_role(id, decl);
                }
                ast::Item::NativeAction(decl) => {
                    let Some(&index) = self.modules[module].own.natives.get(&decl.name.text) else {
                        continue;
                    };
                    if !std::ptr::eq(self.natives[index].decl, decl) {
                        continue;
                    }
                    let (params, variadic) = self.signature_params(&decl.params, &[], Some("Natives"));
                    for (param, (_, ty)) in decl.params.iter().zip(&params) {
                        if contains_action(ty) {
                            self.error(
                                param.name.span,
                                format!(
                                    "Native declaration \"{}\" cannot accept action values",
                                    decl.name.text
                                ),
                            );
                        }
                    }
                    let result = self.resolve_result(&decl.result, &[]);
                    if result.as_ref().is_some_and(contains_action) {
                        self.error(
                            decl.name.span,
                            format!(
                                "Native declaration \"{}\" cannot return an action value",
                                decl.name.text
                            ),
                        );
                    }
                    self.check_extension_any(module, decl, &params, result.as_ref());
                    let native = &mut self.natives[index];
                    native.params = params;
                    native.variadic = variadic;
                    native.result = result.map(|ty| ty.taken());
                }
                // Точка входа — только у корня; `main` библиотеки не исполняется.
                ast::Item::Action(action) if root => {
                    if self.entry.is_some() && self.entry_module != module {
                        self.error(action.name.span, "Module declares main() more than once");
                        continue;
                    }
                    if self.entry.is_some() {
                        self.error(
                            action.name.span,
                            format!(
                                "Duplicate action name \"{}\" in the module.",
                                action.name.text
                            ),
                        );
                        continue;
                    }
                    let entry_signature =
                        "The module entry point must be declared `main() is int`.";
                    if !action.params.is_empty() || action.name.text != "main" {
                        self.error(action.span, entry_signature);
                    } else if let ast::ResultSpec::Type(result) = &action.result {
                        if self.resolve(result, &[]) != Ty::Int {
                            self.error(result.span, entry_signature);
                        }
                    } else {
                        self.error(action.result.span(), entry_signature);
                    }
                    self.entry = Some(action);
                    self.entry_module = module;
                }
                ast::Item::Test(test) if self.test_mode => {
                    // Исполняются только тесты корневого модуля (§14).
                    let ast::TestBody::Parsed(body) = &test.body else {
                        continue;
                    };
                    if !self.is_root(module) {
                        continue;
                    }
                    let name = test.name.literal.value.clone();
                    if self.tests.iter().any(|known| known.name == name) {
                        self.error(test.name.span, format!("Duplicate test \"{name}\""));
                        continue;
                    }
                    self.tests.push(TestInfo {
                        name,
                        module,
                        is_async: test.is_async,
                        body,
                        span: test.span,
                    });
                }
                ast::Item::Test(test) => {
                    self.unsupported(
                        test.span,
                        "Test declarations must be pruned before semantic analysis.",
                    );
                }
                _ => {}
            }
        }
    }

    /// Параметры сигнатуры; variadic-хвост `...T` — последний, его тип
    /// внутри действия — массив `@T` (§11.8.1).
    /// `without_defaults` names a declaration whose parameters cannot have
    /// default values (roles, natives, enum payloads).
    fn signature_params(
        &mut self,
        params: &[ast::Param],
        scope: &[(String, ParamId)],
        without_defaults: Option<&str>,
    ) -> (Vec<(String, Ty)>, bool) {
        let mut resolved: Vec<(String, Ty)> = Vec::new();
        // Default values (#149): only on trailing parameters, not with a
        // variadic tail, and only on object actions and constructors.
        let mut defaulted = false;
        for param in params {
            match (&param.default, without_defaults) {
                (Some(default), Some(what)) => {
                    self.error(default.span, format!("{what} cannot declare default values"));
                }
                (Some(default), None) if params.last().is_some_and(|last| last.variadic) => {
                    self.error(default.span, "An action with a variadic parameter cannot declare default values");
                }
                (Some(_), None) => defaulted = true,
                (None, None) if defaulted && !param.variadic => {
                    self.error(
                        param.name.span,
                        format!("Parameter \"{}\" follows a parameter with a default value, so it needs one too", param.name.text),
                    );
                }
                _ => {}
            }
        }
        for (index, param) in params.iter().enumerate() {
            if param.variadic && index + 1 != params.len() {
                self.error(
                    param.span,
                    "A variadic parameter must be the final parameter",
                );
            }
            if resolved
                .iter()
                .any(|(existing, _)| *existing == param.name.text)
            {
                self.error(
                    param.name.span,
                    format!("Parameter \"{}\" is declared twice", param.name.text),
                );
            }
            let ty = self.resolve(&param.ty, scope);
            let ty = if param.variadic { Ty::array(ty) } else { ty };
            resolved.push((param.name.text.clone(), ty));
        }
        let variadic = params.last().is_some_and(|param| param.variadic);
        (resolved, variadic)
    }

    /// Результат действия; `^T` — `Ty::Successor(T)`.
    fn resolve_result(
        &mut self,
        result: &ast::ResultSpec,
        scope: &[(String, ParamId)],
    ) -> Option<Ty> {
        match result {
            ast::ResultSpec::Void(_) => None,
            ast::ResultSpec::Type(ty) => Some(self.resolve(ty, scope)),
            ast::ResultSpec::Successor { ty, span } => match self.resolve(ty, scope) {
                inner @ (Ty::Object(..) | Ty::Role(..)) => Some(Ty::Successor(Box::new(inner))),
                Ty::Error => Some(Ty::Error),
                _ => {
                    self.error(*span, "A successor result must name an object or role type");
                    Some(Ty::Error)
                }
            },
        }
    }

    fn collect_role(&mut self, id: RoleId, decl: &'a ast::RoleDecl) {
        let scope = self.param_scope(&self.roles[id.0].params.clone());
        let mut methods: Vec<RoleMethod> = Vec::new();
        let mut spans: Vec<Span> = Vec::new();
        for member in &decl.members {
            let signature = match member {
                ast::RoleMember::Signature(signature) => signature,
                ast::RoleMember::Fake(fake) => {
                    self.unsupported(
                        fake.span,
                        "Test and fake declarations must be pruned before semantic analysis.",
                    );
                    continue;
                }
                ast::RoleMember::Test(test) => {
                    self.unsupported(
                        test.span,
                        "Test and fake declarations must be pruned before semantic analysis.",
                    );
                    continue;
                }
            };
            let (params, variadic) = self.signature_params(&signature.params, &scope, Some("Role actions"));
            let result = self.resolve_result(&signature.result, &scope);
            let types: Vec<&Ty> = params.iter().map(|(_, ty)| ty).collect();
            let twin = methods.iter().zip(&spans).find(|(other, _)| {
                let others: Vec<&Ty> = other.params.iter().map(|(_, ty)| ty).collect();
                other.name == signature.name.text && same_overload(&types, variadic, &others, other.variadic) == Some(true)
            });
            if let Some((_, &first)) = twin {
                let shown = self.overload_signature(&signature.name.text, &types, variadic);
                self.overload_error(
                    signature.name.span,
                    Some(first),
                    &signature.name.text,
                    format!(
                        "Action \"{}\" of role \"{}\" has conflicting overloads with signature {shown}; parameter names and return types do not distinguish overloads",
                        signature.name.text, decl.name.text
                    ),
                );
                continue;
            }
            spans.push(signature.name.span);
            methods.push(RoleMethod {
                name: signature.name.text.clone(),
                params,
                result,
                variadic,
                is_async: signature.is_async,
            });
        }
        self.roles[id.0].methods = methods;
    }

    // ----- проход 4: объекты -----

    fn collect_objects(&mut self, module: usize) {
        let program = self.modules[module].program;
        for item in &program.items {
            if let ast::Item::Object(decl) = item {
                let Some(TypeRef::Object(id)) = self.own_type(module, &decl.name.text) else {
                    continue;
                };
                if self.objects[id.0]
                    .decl
                    .map(|known| std::ptr::eq(known, decl))
                    != Some(true)
                {
                    continue;
                }
                let params = self.objects[id.0].params.clone();
                self.resolve_bounds(&decl.generics, &params, &decl.name.text, "object");
                self.collect_object(id, decl);
            }
        }
    }

    /// Тип объекта внутри его объявления: `Box<T>`.
    pub fn self_type(&self, id: ObjectId) -> Ty {
        Ty::Object(
            id,
            self.objects[id.0]
                .params
                .iter()
                .map(|param| Ty::Param(*param))
                .collect(),
        )
    }

    pub fn object_scope(&self, id: ObjectId) -> Vec<(String, ParamId)> {
        self.param_scope(&self.objects[id.0].params)
    }

    fn collect_object(&mut self, id: ObjectId, decl: &'a ast::ObjectDecl) {
        let name = decl.name.text.clone();
        let scope = self.object_scope(id);
        let self_type = self.self_type(id);
        let mut fields: Vec<FieldInfo<'a>> = Vec::new();
        let mut ctor_decls = Vec::new();
        let mut actions: Vec<&'a ast::ActionDecl> = Vec::new();
        let mut destroy = None;
        for member in &decl.members {
            match member {
                ast::ObjectMember::Has(has) => {
                    // Without a type the initializer gives it (#967), never a
                    // constructor's assignment; with neither the type is missing.
                    let ty = match &has.ty {
                        Some(ty) => self.resolve(ty, &scope),
                        None => {
                            if has.default.is_none() {
                                for field_name in &has.names {
                                    self.error(
                                        field_name.span,
                                        format!(
                                            "Field \"{0}\" of object \"{name}\" needs a type: write \"has {0} is T;\", or give it an initializer to infer the type from",
                                            field_name.text
                                        ),
                                    );
                                }
                            }
                            Ty::Error
                        }
                    };
                    for field_name in &has.names {
                        if fields.iter().any(|field| field.name == field_name.text) {
                            self.error(
                                field_name.span,
                                format!(
                                    "Field \"{}\" is already declared on object \"{name}\"",
                                    field_name.text
                                ),
                            );
                            continue;
                        }
                        fields.push(FieldInfo {
                            name: field_name.text.clone(),
                            ty: ty.clone(),
                            default: has.default.as_ref(),
                            span: field_name.span,
                            inferred: has.ty.is_none() && has.default.is_some(),
                        });
                    }
                }
                ast::ObjectMember::Constructor(ctor) => ctor_decls.push(ctor),
                ast::ObjectMember::Action(action) => {
                    if action.keyed.is_some() && decl.name.text.ends_with("$fake") {
                        self.error(action.name.span, "Keyed actions are allowed only on objects");
                    }
                    actions.push(action);
                },
                ast::ObjectMember::Destroy(block) => {
                    if destroy.is_some() {
                        self.error(
                            block.span,
                            format!("Object \"{name}\" cannot declare more than one destroy block"),
                        );
                        continue;
                    }
                    destroy = Some(block);
                }
                ast::ObjectMember::Cap(_) => {}
                ast::ObjectMember::Test(test) => {
                    self.unsupported(
                        test.span,
                        "Test declarations must be pruned before semantic analysis.",
                    );
                }
            }
        }
        self.objects[id.0].fields = fields;
        self.objects[id.0].destroy = destroy;
        self.collect_caps(id);

        let module = &self.modules[self.objects[id.0].module];
        let runtime_constructed = !module.replaces_std && runtime_constructed(&module.name, &name);
        let mut ctors: Vec<CtorInfo<'a>> = Vec::new();
        // #1795: use the same named-only binding and defaults as an explicit list.
        // Decide from declarations before rejecting any invalid overload.
        if ctor_decls.is_empty() && !runtime_constructed {
            ctors.push(CtorInfo {
                shape: CtorShape::Shorthand {
                    fields: (0..self.objects[id.0].fields.len()).collect(),
                    body: None,
                },
                span: decl.name.span,
            });
        }
        for ctor in &ctor_decls {
            if ctor.name.text != decl.name.text {
                // A fake's constructor is generated (#276), and its name
                // cannot be written: say what to do instead (#987).
                let message = match name.strip_suffix("$fake") {
                    Some(role) => format!(
                        "The fake of role \"{role}\" cannot declare a constructor: it is made from its field defaults; remove \"{}\"",
                        ctor.name.text
                    ),
                    None => format!(
                        "Constructor \"{}\" must be named \"{}\"",
                        ctor.name.text, decl.name.text
                    ),
                };
                self.error(ctor.name.span, message);
                self.objects[id.0].ctors_refused = true;
                continue;
            }
            let shape = match &ctor.form {
                ast::ConstructorForm::Full { params, body } => {
                    let (resolved, variadic) = self.signature_params(params, &scope, None);
                    CtorShape::Full {
                        params: resolved,
                        names: params.iter().map(|param| &param.name).collect(),
                        defaults: params.iter().map(|param| param.default.as_ref()).collect(),
                        variadic,
                        body,
                    }
                }
                ast::ConstructorForm::Shorthand {
                    fields: listed,
                    body,
                } => {
                    let mut indices = Vec::new();
                    let mut valid = true;
                    for field in listed {
                        let info = &self.objects[id.0];
                        let Some(index) = info
                            .fields
                            .iter()
                            .position(|known| known.name == field.text)
                        else {
                            let message =
                                format!("Object \"{name}\" has no field \"{}\"", field.text);
                            self.error(field.span, message);
                            valid = false;
                            continue;
                        };
                        if indices.contains(&index) {
                            self.error(
                                field.span,
                                format!("Field \"{}\" is listed twice", field.text),
                            );
                            valid = false;
                            continue;
                        }
                        indices.push(index);
                    }
                    if !valid {
                        self.objects[id.0].ctors_refused = true;
                        continue;
                    }
                    if body.is_none() {
                        let missing: Vec<(String, Span)> = self.objects[id.0]
                            .fields
                            .iter()
                            .enumerate()
                            .filter(|(index, field)| {
                                !indices.contains(index) && field.default.is_none()
                            })
                            .map(|(_, field)| (field.name.clone(), field.span))
                            .collect();
                        if let Some((field, at)) = missing.first() {
                            // A fake's constructor is generated (#276): the
                            // field is what needs fixing.
                            match name.strip_suffix("$fake") {
                                Some(role) => self.error(
                                    *at,
                                    format!(
                                        "Fake field \"{field}\" of role \"{role}\" needs a default: a fake takes no constructor arguments"
                                    ),
                                ),
                                None => self.error(
                                    ctor.span,
                                    format!(
                                        "Constructor shorthand for \"{name}\" cannot initialize required field \"{field}\""
                                    ),
                                ),
                            }
                            self.objects[id.0].ctors_refused = true;
                            continue;
                        }
                    }
                    CtorShape::Shorthand {
                        fields: indices,
                        body: body.as_ref(),
                    }
                }
            };
            ctors.push(CtorInfo {
                shape,
                span: ctor.span,
            });
        }
        self.objects[id.0].ctors = ctors;

        let mut methods: Vec<MethodInfo<'a>> = Vec::new();
        // Hash full overload identities; preserve declaration order and first conflict (#1631).
        let mut identities: HashMap<(String, Vec<Ty>, bool), usize> = HashMap::new();
        for action in actions {
            let (params, variadic) = self.signature_params(&action.params, &scope, None);
            let mut result = if action.result.successor_self_span().is_some() {
                Some(Ty::Successor(Box::new(self_type.clone())))
            } else {
                self.resolve_result(&action.result, &scope)
            };
            let successor = matches!(action.result, ast::ResultSpec::Successor { .. });
            let hidden = action.visibility == ast::Visibility::Hidden;
            // Successor объекта — его собственная копия (§11.9); `^Role` бывает
            // только в сигнатуре роли, реализация которой возвращает `^Self`.
            if let Some(Ty::Successor(target)) = &result
                && **target != self_type {
                    let message = if matches!(&**target, Ty::Role(..)) {
                        format!(
                            "Successor action \"{}\" on object \"{name}\" must return ^{name}; declare ^{} in a role signature and implement it as ^{name}",
                            action.name.text,
                            self.type_name(target)
                        )
                    } else {
                        format!(
                            "Successor action \"{}\" on object \"{name}\" must return ^{name}",
                            action.name.text
                        )
                    };
                    self.error(action.result.span(), message);
                    result = Some(Ty::Error);
                }
            let candidate = MethodInfo {
                // A keyed variant's internal name carries its key as written, so a stack trace or a lowering
                // diagnostic names it as declared (#1643, `failure::frame_name`).
                name: match action.keyed.as_deref() {
                    Some((_, key)) => {
                        let module = self.objects[id.0].module;
                        // Its tokens as written, without the comments between them (`- /* note */ 1` is `-1`).
                        let written = self.modules[module]
                            .source
                            .and_then(|source| source.text().get(key.span.start as usize..key.span.end as usize))
                            .map(|text| {
                                crate::syntax::lexer::lex(text)
                                    .tokens
                                    .iter()
                                    .filter(|token| token.kind != crate::syntax::token::TokenKind::Eof)
                                    .filter_map(|token| text.get(token.span.start as usize..token.span.end as usize))
                                    .collect::<String>()
                            })
                            .unwrap_or_default();
                        okkama_runtime_core::failure::keyed_symbol(&action.name.text, methods.len(), &written)
                    }
                    None => action.name.text.clone(),
                },
                params,
                result,
                successor,
                hidden,
                variadic,
                is_async: action.is_async,
                decl: Some(action),
            };
            let identity = (candidate.name.clone(), candidate.params.iter().map(|(_, ty)| ty.clone()).collect::<Vec<_>>(), candidate.variadic);
            let valid = !identity.1.iter().any(Ty::is_error);
            if let Some(first) = valid.then(|| identities.get(&identity)).flatten() {
                let first = methods[*first].decl.map(|decl| decl.name.span);
                let types: Vec<&Ty> = candidate.params.iter().map(|(_, ty)| ty).collect();
                let signature = self.overload_signature(&candidate.name, &types, candidate.variadic);
                let owner = match name.strip_suffix("$fake") {
                    Some(role) => format!("of the fake of role \"{role}\""),
                    None => format!("on object \"{name}\""),
                };
                self.overload_error(
                    action.name.span,
                    first,
                    &candidate.name,
                    format!(
                        "Action \"{}\" {owner} has conflicting overloads with signature {signature}; parameter names and return types do not distinguish overloads",
                        candidate.name
                    ),
                );
                continue;
            }
            if valid { identities.insert(identity, methods.len()); }
            methods.push(candidate);
        }
        self.objects[id.0].methods = methods;
    }

    /// Constructors follow the overload identity of actions (#1005): a full
    /// constructor is its parameter types, a shorthand one the types of the
    /// fields it names, in order. Run once inferred field types (#967) are
    /// known, so a shorthand naming one is checked too.
    fn check_ctor_overloads(&mut self) {
        let mut found: Vec<(usize, Span, Span, String)> = Vec::new();
        for object in &self.objects {
            let shapes: Vec<(Vec<&Ty>, bool)> = object
                .ctors
                .iter()
                .map(|ctor| match &ctor.shape {
                    CtorShape::Full { params, variadic, .. } => (params.iter().map(|(_, ty)| ty).collect(), *variadic),
                    CtorShape::Shorthand { fields, .. } => {
                        (fields.iter().map(|&index| &object.fields[index].ty).collect(), false)
                    }
                })
                .collect();
            for (index, (types, variadic)) in shapes.iter().enumerate() {
                let first = shapes[..index]
                    .iter()
                    .position(|(others, other_variadic)| same_overload(types, *variadic, others, *other_variadic) == Some(true));
                if let Some(first) = first {
                    let signature = self.overload_signature(&object.name, types, *variadic);
                    found.push((object.module, object.ctors[index].span, object.ctors[first].span, format!(
                        "Constructor of object \"{}\" has conflicting overloads with signature {signature}; parameter names and the shorthand form do not distinguish constructors",
                        object.name
                    )));
                }
            }
        }
        let current = self.current;
        for (module, span, first, message) in found {
            self.current = module;
            self.error(span, message);
            self.first_declared(first, "The constructor is first declared here".to_string());
        }
        self.current = current;
    }

    /// `name(int, ...string)`: an overload's identity as a diagnostic shows it.
    fn overload_signature(&self, name: &str, types: &[&Ty], variadic: bool) -> String {
        let shown: Vec<String> = types
            .iter()
            .enumerate()
            .map(|(index, ty)| match ty {
                Ty::Array(element) if variadic && index + 1 == types.len() => format!("...{}", self.type_name(element)),
                other => self.type_name(other),
            })
            .collect();
        format!("{name}({})", shown.join(", "))
    }

    /// One error at the later declaration, and a note at the first (#1005).
    fn overload_error(&mut self, span: Span, first: Option<Span>, name: &str, message: String) {
        self.error(span, message);
        if let Some(first) = first {
            self.first_declared(first, format!("\"{name}\" is first declared here"));
        }
    }

    /// The note at a first declaration, once however many twins it has.
    fn first_declared(&mut self, span: Span, message: String) {
        let module = self.current;
        if !self.errors.iter().any(|error| error.module == module && error.span == span && error.message == message) {
            self.error(span, message);
        }
    }

    fn collect_does(&mut self, module: usize) {
        let program = self.modules[module].program;
        for item in &program.items {
            let ast::Item::Object(decl) = item else {
                continue;
            };
            let Some(TypeRef::Object(id)) = self.own_type(module, &decl.name.text) else {
                continue;
            };
            if self.objects[id.0]
                .decl
                .map(|known| std::ptr::eq(known, decl))
                != Some(true)
            {
                continue;
            }
            let scope = self.object_scope(id);
            let mut does: Vec<(RoleId, Vec<Ty>)> = Vec::new();
            for role_type in &decl.roles {
                let resolved = self.resolve(role_type, &scope);
                let (role, args) = match resolved {
                    Ty::Role(role, args) => (role, args),
                    Ty::Error => continue,
                    _ => {
                        self.error(role_type.span, "`does` must name a role");
                        continue;
                    }
                };
                // A generic role may be declared again with other arguments
                // (`Subtracting<Duration, Instant>` and `Subtracting<Instant,
                // Duration>`, #215); the same instance twice is an error.
                if does.iter().any(|(declared, known)| *declared == role && *known == args) {
                    self.error(
                        role_type.span,
                        format!("Role \"{}\" is listed twice", self.roles[role.0].name),
                    );
                    continue;
                }
                // Ошибки — только error enum (§9.5.1): объект не делает Error.
                if role == self.system.error {
                    self.error(
                        role_type.span,
                        format!(
                            "Object \"{}\" cannot do Error: errors are enums, declare `enum {} is Error = (...)`",
                            decl.name.text, decl.name.text
                        ),
                    );
                    continue;
                }
                does.push((role, args));
            }
            // Конформность проверяется по полному списку: роль может
            // возвращать `^Role`, который объект делает.
            self.objects[id.0].does = does.clone();
            for (role, args) in &does {
                self.check_conformance(id, *role, args, decl);
            }
        }
    }

    /// `does R`: каждый action роли реализован публичным action с той же сигнатурой.
    fn check_conformance(
        &mut self,
        id: ObjectId,
        role: RoleId,
        args: &[Ty],
        decl: &ast::ObjectDecl,
    ) {
        let env: Vec<(ParamId, Ty)> = self.roles[role.0]
            .params
            .iter()
            .copied()
            .zip(args.iter().cloned())
            .collect();
        let role_display = self.type_name(&Ty::Role(role, args.to_vec()));
        let object = decl.name.text.clone();
        // A fake is named by its role, not by the generated object, and its
        // errors point at the fake's own code (#276).
        let fake = object.ends_with("$fake");
        let (on, for_role) = if fake {
            (format!("of the fake of role \"{role_display}\""), String::new())
        } else {
            (format!("on object \"{object}\""), format!(" for role \"{role_display}\""))
        };
        let required: Vec<RoleMethod> = self.roles[role.0].methods.clone();
        for method in required {
            let mut at = if fake { decl.span } else { decl.name.span };
            let mut point = |candidate: &MethodInfo<'_>| {
                if let (true, Some(action)) = (fake, candidate.decl) {
                    at = action.span;
                }
            };
            let params: Vec<Ty> = method.params.iter().map(|(_, ty)| ty.subst(&env)).collect();
            let result = Ty::subst_result(method.result.as_ref(), &env);
            let message = {
                let named: Vec<&MethodInfo<'_>> = self.objects[id.0]
                    .methods_named(&method.name)
                    .iter().map(|index| &self.objects[id.0].methods[*index])
                    .collect();
                let same_params = |candidate: &MethodInfo<'_>| {
                    candidate.variadic == method.variadic
                        && candidate.params.len() == params.len()
                        && candidate
                            .params
                            .iter()
                            .zip(&params)
                            .all(|((_, left), right)| left == right)
                };
                if let Some(found) = named.iter().find(|candidate| {
                    same_params(candidate) && self.result_conforms(id, &candidate.result, &result)
                }) {
                    point(found);
                    if found.hidden {
                        Some(format!(
                            "Role \"{role_display}\" has no public implementation of action \"{}\"",
                            method.name
                        ))
                    } else if found.is_async != method.is_async {
                        Some(format!(
                            "Action \"{}\" {on} must match async shape{for_role}",
                            method.name
                        ))
                    } else {
                        None
                    }
                } else if let Some(first) = named.first() {
                    point(first);
                    // Та же арность; среди перегрузок — с той же вариадичностью.
                    let same_arity =
                        |candidate: &&&MethodInfo<'_>| candidate.params.len() == params.len();
                    match named
                        .iter()
                        .filter(same_arity)
                        .find(|candidate| candidate.variadic == method.variadic)
                        .or_else(|| named.iter().find(same_arity))
                    {
                        None if fake => Some(format!(
                            "Action \"{}\" {on} does not accept {} parameter(s)",
                            first.name,
                            params.len()
                        )),
                        None => Some(format!(
                            "Object \"{object}\" does role \"{role_display}\" but action \"{}\" does not accept {} parameter(s)",
                            first.name,
                            params.len()
                        )),
                        Some(candidate) => {
                            point(candidate);
                            let mismatch = candidate
                                .params
                                .iter()
                                .zip(&params)
                                .enumerate()
                                .find(|(_, ((_, actual), expected))| actual != *expected);
                            // Хвост показывается как `...T`, а не `@T`.
                            let shown = |ty: &Ty, variadic: bool, position: usize| match ty {
                                Ty::Array(element) if variadic && position + 1 == params.len() => {
                                    format!("...{}", self.type_name(element))
                                }
                                _ => self.type_name(ty),
                            };
                            // A type that already failed was reported where it
                            // is written: no cascade from it (#987).
                            match mismatch {
                                Some((_, ((_, actual), expected)))
                                    if actual.is_error() || expected.is_error() => None,
                                Some((position, ((_, actual), expected))) => Some(format!(
                                    "Action \"{}\" parameter {} {on} must be {}{for_role}, got {}",
                                    method.name,
                                    position + 1,
                                    shown(expected, method.variadic, position),
                                    shown(actual, candidate.variadic, position)
                                )),
                                None if candidate.result.as_ref().is_some_and(Ty::is_error)
                                    || result.as_ref().is_some_and(Ty::is_error) => None,
                                None => Some(format!(
                                    "Action \"{}\" {on} must return {}{for_role}, got {}",
                                    method.name,
                                    self.result_name(&result),
                                    self.result_name(&candidate.result)
                                )),
                            }
                        }
                    }
                } else if fake {
                    Some(format!(
                        "The fake of role \"{role_display}\" does not implement action \"{}\"",
                        method.name
                    ))
                } else {
                    Some(format!(
                        "Object \"{object}\" does role \"{role_display}\" but does not implement action \"{}\"",
                        method.name
                    ))
                }
            };
            if let Some(message) = message {
                self.error(at, message);
            }
        }
    }

    /// Результат реализации подходит роли: тот же тип или `^Self` вместо `^Role`.
    fn result_conforms(&self, id: ObjectId, actual: &Option<Ty>, expected: &Option<Ty>) -> bool {
        if actual == expected {
            return true;
        }
        match (actual, expected) {
            (Some(Ty::Successor(actual)), Some(Ty::Successor(expected))) => {
                matches!(&**actual, Ty::Object(object, _) if *object == id)
                    && self.assignable(actual, expected)
            }
            _ => false,
        }
    }

    // ----- стандартные роли -----

    /// A field cannot hold a `Cell` (#152): an object can reach async code,
    /// and a cell stays in synchronous code.
    fn check_cell_fields(&mut self) {
        let Some(cell) = self.standard.cell else {
            return;
        };
        for object in 0..self.objects.len() {
            if object == cell.0 {
                continue;
            }
            let found: Vec<(Span, String)> = self.objects[object]
                .fields
                .iter()
                .filter(|field| field.ty.holds_object(cell))
                .map(|field| (field.span, field.name.clone()))
                .collect();
            if found.is_empty() {
                continue;
            }
            self.current = self.objects[object].module;
            for (span, name) in found {
                self.error(
                    span,
                    format!("Field \"{name}\" cannot hold a Cell: a cell stays in synchronous code; state an object shares with tasks is an Atomic"),
                );
            }
        }
    }

    /// Nominal enum payloads must obey the same storage rule as fields (#957).
    fn check_cell_payloads(&mut self) {
        let Some(cell) = self.standard.cell else { return; };
        for index in 0..self.enums.len() {
            let info = &self.enums[index];
            let found: Vec<_> = info.payloads.iter().flatten()
                .filter(|(_, ty)| ty.holds_object(cell))
                .map(|(name, _)| name.clone()).collect();
            let (module, span) = (info.module, info.span);
            self.current = module;
            for name in found {
                self.error(span, format!("Case payload \"{name}\" cannot hold a Cell: a cell stays in synchronous code; share state between tasks with Atomic"));
            }
        }
    }

    fn find_standard(&mut self) {
        // The first module of that name is the only one: a program cannot
        // load two files of one module (lowering/modules.rs, #989).
        let lookup = |registry: &Registry<'_>, module: &str, name: &str| {
            registry
                .modules
                .iter()
                .position(|info| info.name == module)
                .and_then(|index| registry.modules[index].own.types.get(name).copied())
        };
        let role = |found: Option<TypeRef>| match found {
            Some(TypeRef::Role(id)) => Some(id),
            _ => None,
        };
        let error_enum = |found: Option<TypeRef>| match found {
            Some(TypeRef::Enum(id)) if self.enums[id.0].error && self.enums[id.0].variant => Some(id),
            _ => None,
        };
        self.standard = Standard {
            comparing: role(lookup(self, "compare", "Comparing")),
            order: match lookup(self, "compare", "Order") {
                Some(TypeRef::Enum(id)) => Some(id),
                _ => None,
            },
            iterating: role(lookup(self, "collections/iteration", "Iterating")),
            cursor: role(lookup(self, "collections/iteration", "Cursor")),
            batching: role(lookup(self, "collections/iteration", "Batching")),
            sequencing: role(lookup(self, "collections/sequence", "Sequencing")),
            sizing: role(lookup(self, "size", "Sizing")),
            byte_source: role(lookup(self, "io/stream", "ByteSource")),
            writing: role(lookup(self, "io/stream", "Writing")),
            cell: match lookup(self, "cell", "Cell") {
                Some(TypeRef::Object(id)) if self.modules[self.objects[id.0].module].is_std("cell") => Some(id),
                _ => None,
            },
            iteration_ended: error_enum(lookup(self, "collections/iteration", "IterationEnded")),
            empty_sequence: error_enum(lookup(self, "collections/sequence", "EmptySequence")),
            out_of_range: error_enum(lookup(self, "error", "OutOfRange")),
            operators: Operators {
                adding: role(lookup(self, "operators", "Adding")),
                subtracting: role(lookup(self, "operators", "Subtracting")),
                multiplying: role(lookup(self, "operators", "Multiplying")),
                dividing: role(lookup(self, "operators", "Dividing")),
                remaindering: role(lookup(self, "operators", "Remaindering")),
                negating: role(lookup(self, "operators", "Negating")),
                membership: role(lookup(self, "operators", "Membership")),
            },
        };
    }

    fn add_adapters(&mut self) {
        let module = self.root();
        let standard = self.standard;
        let method = |name: &str, params: Vec<(String, Ty)>, result: Option<Ty>| MethodInfo {
            name: name.to_string(),
            params,
            result,
            successor: false,
            hidden: false,
            variadic: false,
            is_async: false,
            decl: None,
        };
        let field = |name: &str, ty: Ty| FieldInfo {
            name: name.to_string(),
            ty,
            default: None,
            span: Span::empty(0),
            inferred: false,
        };
        let param = |registry: &mut Self, name: &str| {
            registry.params.push(ParamInfo {
                name: name.to_string(),
                bound: None,
                key: false,
                compared: None,
                value: None,
            });
            ParamId(registry.params.len() - 1)
        };
        let add = |registry: &mut Self,
                   name: &str,
                   params: Vec<ParamId>,
                   fields: Vec<FieldInfo<'a>>,
                   methods: Vec<MethodInfo<'a>>,
                   does: Vec<(RoleId, Vec<Ty>)>| {
            registry.objects.push(ObjectInfo {
                method_names: Default::default(),
                name: format!("core::{name}"),
                module,
                params,
                fields,
                ctors: Vec::new(),
                ctors_refused: false,
                methods,
                does,
                destroy: None,
                caps: Vec::new(),
                decl: None,
            });
            Some(ObjectId(registry.objects.len() - 1))
        };
        let array_of = |ty: Ty| Ty::Array(Box::new(ty));
        if let Some(cursor) = standard.cursor {
            let (s, t) = (param(self, "S"), param(self, "T"));
            self.adapters.array_cursor = add(
                self,
                "ArrayCursor",
                vec![s, t],
                vec![field("items", array_of(Ty::Param(s))), field("at", Ty::Int)],
                vec![
                    method("available", Vec::new(), Some(Ty::Bool)),
                    method("item", Vec::new(), Some(Ty::Param(t))),
                    method(
                        "successor",
                        Vec::new(),
                        Some(Ty::Role(cursor, vec![Ty::Param(t)])),
                    ),
                ],
                vec![(cursor, vec![Ty::Param(t)])],
            );
        }
        let (s, t) = (param(self, "S"), param(self, "T"));
        let mut methods = Vec::new();
        let mut does = Vec::new();
        if let Some(cursor) = standard.cursor {
            methods.push(method(
                "cursor",
                Vec::new(),
                Some(Ty::Role(cursor, vec![Ty::Param(t)])),
            ));
        }
        methods.push(method("size", Vec::new(), Some(Ty::Int)));
        methods.push(method(
            "item",
            vec![("index".to_string(), Ty::Int)],
            Some(Ty::Param(t)),
        ));
        methods.push(method("first", Vec::new(), Some(Ty::Param(t))));
        methods.push(method("last", Vec::new(), Some(Ty::Param(t))));
        for role in [standard.sequencing, standard.iterating]
            .into_iter()
            .flatten()
        {
            does.push((role, vec![Ty::Param(t)]));
        }
        if let Some(sizing) = standard.sizing {
            does.push((sizing, Vec::new()));
        }
        if !does.is_empty() {
            self.adapters.array_sequence = add(
                self,
                "ArraySequence",
                vec![s, t],
                vec![field("items", array_of(Ty::Param(s)))],
                methods,
                does,
            );
        }
        if let (Some(comparing), Some(order)) = (standard.comparing, standard.order) {
            let t = param(self, "T");
            self.adapters.scalar_order = add(
                self,
                "ScalarOrder",
                vec![t],
                vec![field("value", Ty::Param(t))],
                vec![method(
                    "order",
                    vec![("other".to_string(), Ty::Param(t))],
                    Some(Ty::Enum(order)),
                )],
                vec![(comparing, vec![Ty::Param(t)])],
            );
        }
        if let Some(byte_source) = standard.byte_source {
            self.adapters.byte_array_source = add(
                self,
                "ByteArraySource",
                Vec::new(),
                vec![field("items", array_of(Ty::Byte))],
                vec![method("bytes", Vec::new(), Some(array_of(Ty::Byte)))],
                vec![(byte_source, Vec::new())],
            );
            self.adapters.string_source = add(
                self,
                "StringSource",
                Vec::new(),
                vec![field("value", Ty::Str)],
                vec![method("bytes", Vec::new(), Some(array_of(Ty::Byte)))],
                vec![(byte_source, Vec::new())],
            );
        }
    }

    // ----- отношения типов -----

    /// Роли, которые делает тип, с подставленными аргументами.
    pub fn roles_of(&self, ty: &Ty) -> Vec<Ty> {
        match ty {
            Ty::Object(id, args) => {
                let info = &self.objects[id.0];
                let env: Vec<(ParamId, Ty)> = info
                    .params
                    .iter()
                    .copied()
                    .zip(args.iter().cloned())
                    .collect();
                info.does
                    .iter()
                    .map(|(role, role_args)| {
                        Ty::Role(*role, role_args.iter().map(|arg| arg.subst(&env)).collect())
                    })
                    .collect()
            }
            Ty::Param(param) => self.params[param.0].bound.iter().cloned().collect(),
            Ty::Variant(id, _) if self.enums[id.0].error => vec![Ty::role(self.system.error)],
            Ty::Int | Ty::Float | Ty::Rat | Ty::Byte | Ty::Str | Ty::Char => {
                let mut roles: Vec<Ty> = self
                    .standard
                    .comparing
                    .map(|role| Ty::Role(role, vec![ty.clone()]))
                    .into_iter()
                    .collect();
                if *ty == Ty::Str {
                    roles.extend(self.standard.byte_source.map(Ty::role));
                }
                roles
            }
            Ty::Array(element) => {
                let mut roles = Vec::new();
                for role in [self.standard.sequencing, self.standard.iterating]
                    .into_iter()
                    .flatten()
                {
                    roles.push(Ty::Role(role, vec![(**element).clone()]));
                }
                roles.extend(self.standard.sizing.map(Ty::role));
                if **element == Ty::Byte {
                    roles.extend(self.standard.byte_source.map(Ty::role));
                }
                roles
            }
            _ => Vec::new(),
        }
    }

    /// Значение типа `from` пересекает границу типа `to` (§12): тот же тип,
    /// `^C` → `C`, конкретный тип → роль, которую он делает, `[]`/`[:]` → коллекция.
    pub fn assignable(&self, from: &Ty, to: &Ty) -> bool {
        if from == to || from.is_error() || to.is_error() {
            return true;
        }
        if from.future_handoff(to).is_some() {
            return true;
        }
        match (from, to) {
            (Ty::Never, _) => true,
            (Ty::Successor(inner), _) if !to.is_successor() => self.assignable(inner, to),
            (Ty::Successor(inner), Ty::Successor(target)) => self.assignable(inner, target),
            (Ty::Array(element), Ty::Array(_)) if **element == Ty::Never => true,
            (Ty::Map(key, _), Ty::Map(..)) if **key == Ty::Never => true,
            // `[]` пересекает границу роли массивов с любым элементом.
            (Ty::Array(element), Ty::Role(role, args)) if **element == Ty::Never => {
                let candidate = Ty::Array(Box::new(args.first().cloned().unwrap_or(Ty::Never)));
                self.roles_of(&candidate)
                    .iter()
                    .any(|found| matches!(found, Ty::Role(id, _) if id == role))
            }
            // Массив — только читаемый `Sequencing<E>`/`Iterating<E>`: элементы
            // пересекают границу `E` по одному (как адаптер Perl).
            (Ty::Array(element), Ty::Role(role, args))
                if args.len() == 1
                    && (Some(*role) == self.standard.sequencing
                        || Some(*role) == self.standard.iterating) =>
            {
                self.assignable(element, &args[0])
            }
            (Ty::Role(..), Ty::Role(..)) => self.narrows(from, to),
            (_, Ty::Role(..)) => self.roles_of(from).iter().any(|role| role == to),
            (_, Ty::Any) => !matches!(
                from,
                Ty::Action(_) | Ty::Handle(_) | Ty::Varargs(_) | Ty::Future(_) | Ty::Cap(..)
            ),
            _ => false,
        }
    }

    /// A type argument meets its parameter's role bound (§6.5, #1456). A concrete type meets it by doing the
    /// role, a parameter through its own bound. A role type meets it only by being that role: a role declares no
    /// other roles, and that some object of the program does both roles says nothing about the object behind a
    /// given value. Narrowing (§12.1) is a checked conversion of a value, never evidence for a bound.
    pub fn satisfies_bound(&self, arg: &Ty, bound: &Ty) -> bool {
        match arg {
            Ty::Role(..) => arg == bound || bound.is_error(),
            Ty::Successor(inner) => self.satisfies_bound(inner, bound),
            _ => self.assignable(arg, bound),
        }
    }

    /// The diagnostic of a type argument that does not meet its parameter's bound, in module `module`.
    pub fn bound_refusal(&self, module: usize, param: ParamId, object: ObjectId, arg: &Ty, bound: &Ty) -> String {
        let (name, owner) = (&self.params[param.0].name, &self.objects[object.0].name);
        let role = matches!(arg, Ty::Role(..));
        let (arg, bound) = (self.type_name_in(module, arg), self.type_name_in(module, bound));
        let mut message =
            format!("Generic parameter \"{name}\" for object \"{owner}\" has type {arg}, which does not satisfy {bound}");
        if role {
            message.push_str(&format!(
                ": role {arg} is not {bound}; that some object does both roles does not make every {arg} a {bound}"
            ));
        }
        message
    }

    /// Действия роли с подставленными аргументами.
    pub fn role_actions(&self, ty: &Ty) -> Vec<RoleAction> {
        let Ty::Role(role, args) = ty else {
            return Vec::new();
        };
        let info = &self.roles[role.0];
        let env: Vec<(ParamId, Ty)> = info
            .params
            .iter()
            .copied()
            .zip(args.iter().cloned())
            .collect();
        info.methods
            .iter()
            .map(|method| {
                (
                    method.name.clone(),
                    method.params.iter().map(|(_, ty)| ty.subst(&env)).collect(),
                    Ty::subst_result(method.result.as_ref(), &env),
                    method.variadic,
                    method.is_async,
                )
            })
            .collect()
    }

    /// Роль → роль только сужением (§12.1): действия цели уже доступны через
    /// источник, и какой-то объект делает обе роли; что исходный объект
    /// делает цель, проверяется во время исполнения.
    pub fn narrows(&self, from: &Ty, to: &Ty) -> bool {
        let (Ty::Role(source, _), Ty::Role(target, _)) = (from, to) else {
            return false;
        };
        let available = self.role_actions(from);
        let subset = self
            .role_actions(to)
            .iter()
            .all(|action| available.contains(action));
        let builtin = [
            Ty::array(Ty::Never),
            Ty::Int,
            Ty::Float,
            Ty::Rat,
            Ty::Byte,
            Ty::Str,
            Ty::Char,
        ];
        let has_both = |ty: &Ty| {
            let roles = self.roles_of(ty);
            let has = |id: &RoleId| {
                roles
                    .iter()
                    .any(|role| matches!(role, Ty::Role(found, _) if found == id))
            };
            has(source) && has(target)
        };
        subset
            && (builtin.iter().any(has_both)
                || self.objects.iter().enumerate().any(|(index, object)| {
                    let ty = Ty::Object(
                        ObjectId(index),
                        object
                            .params
                            .iter()
                            .map(|param| Ty::Param(*param))
                            .collect(),
                    );
                    let roles = self.roles_of(&ty);
                    let has = |id: &RoleId| {
                        roles
                            .iter()
                            .any(|role| matches!(role, Ty::Role(found, _) if found == id))
                    };
                    has(source) && has(target)
                }))
    }

    // ----- имена типов для сообщений -----

    /// Names that two or more nominal declarations of the program share; the
    /// system's own declarations, before `system`, are not counted.
    fn shared_names(&self, system: (usize, usize, usize, usize)) -> HashSet<String> {
        let (objects, roles, enums, handles) = system;
        let names = self.objects[objects..]
            .iter()
            .map(|object| object.name.as_str())
            .chain(self.roles[roles..].iter().map(|role| role.name.as_str()))
            .chain(self.enums[enums..].iter().map(|info| info.name.as_str()))
            .chain(self.handles[handles..].iter().map(|handle| handle.name.as_str()));
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for name in names {
            *seen.entry(name).or_default() += 1;
        }
        seen.into_iter()
            .filter(|(_, count)| *count > 1)
            .map(|(name, _)| name.to_string())
            .collect()
    }

    /// The name of `ty` in a diagnostic of the module being checked.
    pub fn type_name(&self, ty: &Ty) -> String {
        self.type_name_in(self.current, ty)
    }

    /// The name of `ty` in a diagnostic of module `module` (#338): a nominal
    /// type whose name another declaration of the program also has is
    /// qualified as that module can name it — `shop.Money` through a
    /// namespace, `Money` when that is the `Money` in its scope, otherwise
    /// `Money from "bank/money"`. Other names stay short.
    pub fn type_name_in(&self, module: usize, ty: &Ty) -> String {
        self.render(ty, Some(module))
    }

    /// The source name of `ty`, never qualified: names of instances in the IR
    /// and texts the program reports at run time.
    pub fn plain_type_name(&self, ty: &Ty) -> String {
        self.render(ty, None)
    }

    /// The name of a nominal declaration `of`, declared in `declared`, as
    /// module `context` names it.
    fn nominal(&self, name: &str, of: TypeRef, declared: usize, context: Option<usize>) -> String {
        let Some(context) = context.filter(|_| self.shared_names.contains(name)) else {
            return name.to_string();
        };
        let module = &self.modules[context];
        if module.scope.types.get(name) == Some(&of) {
            return name.to_string();
        }
        let visible = !self.modules[declared].hidden.contains(name);
        let alias = module
            .namespaces
            .iter()
            .filter(|(_, namespace)| {
                namespace.modules.contains(&declared)
                    && namespace
                        .only
                        .as_ref()
                        .is_none_or(|only| only.iter().any(|taken| taken == name))
            })
            .map(|(alias, _)| alias)
            .filter(|_| visible)
            .min();
        match alias {
            Some(alias) => format!("{alias}.{name}"),
            None => format!("{name} from \"{}\"", self.modules[declared].name),
        }
    }

    fn render(&self, ty: &Ty, context: Option<usize>) -> String {
        let name = |ty: &Ty| self.render(ty, context);
        match ty {
            Ty::Int => "int".to_string(),
            Ty::Bool => "bool".to_string(),
            Ty::Byte => "byte".to_string(),
            Ty::Char => "char".to_string(),
            Ty::Float => "float".to_string(),
            Ty::Rat => "rat".to_string(),
            Ty::Str => "string".to_string(),
            Ty::Any => "any".to_string(),
            Ty::Range => "range".to_string(),
            Ty::Array(element) if **element == Ty::Never => "[]".to_string(),
            Ty::Array(element) => format!("@{}", name(element)),
            Ty::Map(key, _) if **key == Ty::Never => "[:]".to_string(),
            Ty::Map(key, value) => format!("%{}:{}", name(key), name(value)),
            Ty::Object(id, args) => self.applied(&self.object_name(*id, context), args, context),
            Ty::Role(id, args) => {
                let info = &self.roles[id.0];
                let role = self.nominal(&info.name, TypeRef::Role(*id), info.module, context);
                self.applied(&role, args, context)
            }
            Ty::Variant(id, args) => {
                let info = &self.enums[id.0];
                let variant = self.nominal(&info.name, TypeRef::Enum(*id), info.module, context);
                self.applied(&variant, args, context)
            }
            Ty::Enum(id) => {
                let info = &self.enums[id.0];
                self.nominal(&info.name, TypeRef::Enum(*id), info.module, context)
            }
            Ty::Handle(id) => {
                let info = &self.handles[id.0];
                self.nominal(&info.name, TypeRef::Handle(*id), info.module, context)
            }
            Ty::Successor(inner) => format!("^{}", name(inner)),
            Ty::Param(param) => self.params[param.0].name.clone(),
            Ty::Action(action) => {
                let params: Vec<String> = action
                    .params
                    .iter()
                    .map(&name)
                    .collect();
                let result = action
                    .result
                    .as_ref()
                    .map_or_else(|| "void".to_string(), &name);
                format!(
                    "{}({}) is {result}",
                    if action.is_async { "async " } else { "" },
                    params.join(", ")
                )
            }
            Ty::Future(None) => "Future<void>".to_string(),
            Ty::Future(Some(inner)) => format!("Future<{}>", name(inner)),
            Ty::Cap(id, args, cap) => format!(
                "{}::{}",
                self.applied(&self.object_name(*id, context), args, context),
                self.objects[id.0].caps[*cap].name
            ),
            Ty::Varargs(inner) => format!("...{}", name(inner)),
            Ty::Never => "never".to_string(),
            Ty::Void => "void".to_string(),
            Ty::Test => "test".to_string(),
            Ty::Error => "<error>".to_string(),
        }
    }

    fn object_name(&self, id: ObjectId, context: Option<usize>) -> String {
        let info = &self.objects[id.0];
        if context.is_some() && let Some(role) = info.name.strip_suffix("$fake") {
            return format!("{role}.fake");
        }
        self.nominal(&info.name, TypeRef::Object(id), info.module, context)
    }

    fn applied(&self, name: &str, args: &[Ty], context: Option<usize>) -> String {
        if args.is_empty() {
            return name.to_string();
        }
        let args: Vec<String> = args.iter().map(|arg| self.render(arg, context)).collect();
        format!("{name}<{}>", args.join(", "))
    }

    pub fn result_name(&self, result: &Option<Ty>) -> String {
        result
            .as_ref()
            .map_or_else(|| "void".to_string(), |ty| self.type_name(ty))
    }

    /// `result_name`, never qualified (the editor's hover and completion).
    pub fn plain_result_name(&self, result: &Option<Ty>) -> String {
        result
            .as_ref()
            .map_or_else(|| "void".to_string(), |ty| self.plain_type_name(ty))
    }
}

/// Overload identity (#1005, owner decision 2026-11-23): one rule for actions,
/// role signatures, fakes and constructors — the number and resolved types of
/// the parameters and the variadic shape. Parameter names, results, `async`,
/// `hidden` and successor markers do not distinguish overloads. `None` when a
/// type already failed to resolve: no duplicate is reported from it.
fn same_overload(left: &[&Ty], left_variadic: bool, right: &[&Ty], right_variadic: bool) -> Option<bool> {
    if left.iter().chain(right).any(|ty| ty.is_error()) {
        return None;
    }
    Some(left_variadic == right_variadic && left == right)
}

/// Does a value of `ty` hold an action value anywhere: also under the type
/// arguments of an enum or a cap and inside a Future (#987).
/// Whether `ty` is `any` or is made of it (#1463).
fn mentions_any(ty: &Ty) -> bool {
    match ty {
        Ty::Any => true,
        Ty::Array(inner) | Ty::Successor(inner) | Ty::Varargs(inner) => mentions_any(inner),
        Ty::Future(Some(inner)) => mentions_any(inner),
        Ty::Map(key, value) => mentions_any(key) || mentions_any(value),
        Ty::Object(_, args) | Ty::Role(_, args) | Ty::Variant(_, args) | Ty::Cap(_, args, _) => args.iter().any(mentions_any),
        _ => false,
    }
}

fn contains_action(ty: &Ty) -> bool {
    match ty {
        Ty::Action(_) => true,
        Ty::Array(inner) | Ty::Successor(inner) | Ty::Varargs(inner) => contains_action(inner),
        Ty::Future(Some(inner)) => contains_action(inner),
        Ty::Map(key, value) => contains_action(key) || contains_action(value),
        Ty::Object(_, args) | Ty::Role(_, args) | Ty::Variant(_, args) | Ty::Cap(_, args, _) => {
            args.iter().any(contains_action)
        }
        _ => false,
    }
}

fn module_name(program: &ast::Program) -> String {
    program
        .module
        .path
        .iter()
        .map(|segment| segment.text.as_str())
        .collect::<Vec<_>>()
        .join("/")
}

/// `import "io/stdout"` — пространство имён `stdout`.
/// Имена `hidden` объявлений программы модуля.
fn hidden_names(program: &ast::Program) -> HashSet<String> {
    program
        .items
        .iter()
        .filter_map(|item| match item {
            ast::Item::Object(decl) if decl.hidden => Some(decl.name.text.clone()),
            ast::Item::Role(decl) if decl.hidden => Some(decl.name.text.clone()),
            ast::Item::Enum(decl) if decl.hidden => Some(decl.name.text.clone()),
            ast::Item::Const(decl) if decl.hidden => Some(decl.name.text.clone()),
            _ => None,
        })
        .collect()
}

/// The system type names (#1005): no declaration of any kind, nor a type
/// parameter, may take one.
fn reserved_type_name(name: &str) -> Option<String> {
    match name {
        "Error" => Some("\"Error\" is the name of the system role".to_string()),
        "Maybe" | "Presence" => Some(format!("\"{name}\" is the name of a system enum")),
        "Future" => Some("\"Future\" is the name of the system type of an async result".to_string()),
        "NativeFailure" | "Cancelled" => Some(format!("\"{name}\" is the name of a system object")),
        _ => None,
    }
}
