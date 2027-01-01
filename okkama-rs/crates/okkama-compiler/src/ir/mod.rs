//! OIR-2 — промежуточное представление программы (стадии конвейера: `docs/map/pipeline.md`).
//!
//! Модуль содержит функции в форме типизированного SSA: у каждого значения
//! есть ровно одно определение и статический тип, блоки имеют параметры и
//! заканчиваются ровно одним терминатором. Значения и блоки функции
//! пронумерованы индексами; вход функции — блок 0, его значения — параметры
//! функции.
//!
//! [`verify`] проверяет правила §17 спецификации (её разделы — по OIR-1,
//! `okkama-docs/docs/compiler/OIR-1.md`), текстовая форма (§18)
//! выводится через `Display` у [`Module`].

pub mod caps;
pub mod cfg;
pub mod fold;
pub mod hoist;
pub mod inline;
pub mod ownership;
pub mod param_adopts;
pub mod regions;
pub mod scalars;
pub mod statics;
pub mod linearity;
pub mod print;
pub mod quotients;
pub mod recursion;
pub mod verify;

pub use verify::{VerifyError, verify};

use crate::source::{SourceFile, Span};

/// Статический тип значения OIR (§3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    /// Целое произвольной точности.
    Int,
    Bool,
    /// Целое 0..255.
    Byte,
    /// IEEE 754 binary64; неконечные значения не появляются (trap).
    Float,
    /// Точная несократимая дробь с положительным знаменателем.
    Rat,
    /// Unicode scalar value.
    Char,
    /// Неизменяемая строка Unicode.
    Str,
    /// Конкретная ссылка на объект модуля.
    Object(ObjectId),
    /// Результат successor-действия: обязательство использования (§8.4).
    Successor(ObjectId),
    /// Ограниченная ссылка роли (§9).
    Role(RoleId),
    /// Значение enum модуля.
    Enum(EnumId),
    /// Значение варианта (#290): ровно один из его случаев.
    Variant(VariantId),
    /// Служебный: активный отказ (§6).
    Failure,
    /// Неизменяемый массив (§12.1).
    Array(Box<Type>),
    /// Элемент нетегированной пустой коллекции: `[]` без целевого типа.
    Never,
    /// Служебный: линейный сборщик массива (§12.2).
    Builder(Box<Type>),
    /// Immutable map (§12.3): keys may be `int`, `bool`, `byte`, `char`,
    /// `float`, `rat`, `str`, enums, variants or value objects (see [`Type::is_map_key`]).
    /// `map<never,never>` is the untyped empty literal `[:]`.
    Map(Box<Type>, Box<Type>),
    /// Служебный: линейный сборщик словаря.
    MapBuilder(Box<Type>, Box<Type>),
    /// Служебный: регион владения лексической области (§7).
    Region,
    /// Непрозрачный native object (§14.1): создают и читают только natives.
    Handle(HandleId),
    /// Непрозрачный box значения (§3): распаковки нет.
    Any,
    /// Диапазон `a..b` / `a..=b` (§12.4).
    Range,
    /// Значение-функция `fn(T…) -> R` (§11): замыкание или связанный action.
    Fn(Box<FnSig>),
    /// `future<R>` (§13): исход async-функции (`future<void>` — без значения).
    Future(Box<ResultType>),
    /// Capability `Owner::Cap` (§8.5): владелец и вычисляемые поля.
    Cap(CapId),
}

/// Закрытый перечень intrinsics `okkama-rs` (§14.2): действия объектов std,
/// чьё состояние держит рантайм (`async/*`, параллельные `map` и другие).
pub const INTRINSICS: [&str; 99] = [
    "okkama.map.ParallelMapWorkers.bound",
    "okkama.map.ParallelMapWorkers.close",
    "okkama.timeout.Within.outcome",
    "okkama.timeout.Before.outcome",
    "okkama.scope.FutureScope.outcome",
    "okkama.lock.Lock.new",
    "okkama.lock.Lock.guard",
    "okkama.lock.Lock.locked",
    "okkama.lock.LockGuard.closed",
    "okkama.lock.LockGuard.close",
    "okkama.semaphore.Semaphore.permit",
    "okkama.semaphore.Semaphore.permits",
    "okkama.semaphore.Permit.closed",
    "okkama.semaphore.Permit.close",
    "okkama.barrier.Barrier.wait",
    "okkama.barrier.Barrier.state",
    "okkama.barrier.Barrier.abort",
    "okkama.barrier.Barrier.reset",
    "okkama.barrier.BarrierState.parties",
    "okkama.barrier.BarrierState.waiters",
    "okkama.barrier.BarrierState.generation",
    "okkama.barrier.BarrierState.broken",
    "okkama.array.ordering",
    "okkama.test.ok",
    "okkama.test.is",
    "okkama.test.isnt",
    "okkama.test.close",
    "okkama.test.text",
    "okkama.test.bytes",
    "okkama.float.floor",
    "okkama.float.ceil",
    "okkama.float.round",
    "okkama.float.trunc",
    "okkama.float.exp",
    "okkama.float.ln",
    "okkama.float.log2",
    "okkama.float.log10",
    "okkama.float.sin",
    "okkama.float.cos",
    "okkama.float.tan",
    "okkama.float.atan2",
    "okkama.float.finite",
    "okkama.float.nan",
    "okkama.float.min",
    "okkama.float.max",
    "okkama.float.clamp",
    "okkama.int.min",
    "okkama.int.max",
    "okkama.int.clamp",
    "okkama.test.fail",
    "okkama.test.skip",
    "okkama.test.case",
    "okkama.test.case_end",
    "okkama.channel.Channel.new_capacity",
    "okkama.channel.Channel.sending",
    "okkama.channel.Channel.receiving",
    "okkama.channel.Sending.send",
    "okkama.channel.Sending.close",
    "okkama.channel.Receiving.item",
    "okkama.channel.SelectedReceiving.new_receivers",
    "okkama.channel.SelectedReceiving.item",
    "okkama.channel.Receiving.close",
    "okkama.event.Event.new",
    "okkama.event.Event.new_ready",
    "okkama.event.Event.wait",
    "okkama.event.Event.set",
    "okkama.event.Event.ready",
    "okkama.atomic.Atomic.new_value",
    "okkama.atomic.Atomic.value",
    "okkama.atomic.Atomic.replace",
    "okkama.atomic.Atomic.compare_and_replace",
    "okkama.atomic.Atomic.closed",
    "okkama.atomic.Atomic.close",
    "okkama.cancellation.Cancellation.new",
    "okkama.cancellation.Cancellation.cancelling",
    "okkama.cancellation.Cancellation.cancel",
    "okkama.cancellation.CancellationToken.requested",
    "okkama.cancellation.CancellationToken.check",
    "okkama.cancellation.CancellationToken.wait",
    "okkama.scope.FutureGroup.new",
    "okkama.scope.FutureGroup.start",
    "okkama.scope.FutureGroup.active",
    "okkama.scope.FutureGroup.cancel",
    "okkama.scope.FutureGroup.wait",
    "okkama.scope.DiscardingFutureGroup.new",
    "okkama.scope.DiscardingFutureGroup.start",
    "okkama.scope.DiscardingFutureGroup.active",
    "okkama.scope.DiscardingFutureGroup.cancel",
    "okkama.scope.DiscardingFutureGroup.wait",
    "okkama.collect.AllFutures.results",
    "okkama.collect.Raced.winner",
    "okkama.collect.FirstSuccessful.outcome",
    "okkama.collect.FutureCompletions.remaining_count",
    "okkama.collect.FutureCompletions.completion",
    "okkama.channel.Sending.new",
    "okkama.channel.Receiving.new",
    "okkama.cancellation.CancellationToken.new",
    // #1475: a call through a role or a bound action on an unfinished object
    // is refused before its arguments (`lowering::ctx::OBJECT_READY`).
    "okkama.object.ready",
    "okkama.closure.ready",
];

/// Наблюдение и отмена Future (§13.2).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum FutOp {
    Cancel,
    Done,
    Cancelled,
}

impl FutOp {
    pub fn mnemonic(self) -> &'static str {
        match self {
            FutOp::Cancel => "fut.cancel",
            FutOp::Done => "fut.done",
            FutOp::Cancelled => "fut.cancelled",
        }
    }
}

/// Сигнатура значения-функции: параметры и результат (типы точные).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FnSig {
    pub params: Vec<Type>,
    pub result: ResultType,
}

impl Type {
    /// Подходит ли тип к `target`, отличаясь от него только местами `never`
    /// нетегированных пустых коллекций: `array<array<never>>` к
    /// `array<array<int>>` (#297). Такое значение перетегируется без затрат.
    pub fn fits_untagged(&self, target: &Type) -> bool {
        match (self, target) {
            _ if self == target => true,
            (Type::Never, _) => true,
            (Type::Array(a), Type::Array(b)) => a.fits_untagged(b),
            (Type::Map(k1, v1), Type::Map(k2, v2)) => k1.fits_untagged(k2) && v1.fits_untagged(v2),
            _ => false,
        }
    }

    /// Общий тип двух значений, к которому оба подходят перетегированием.
    pub fn unify_untagged(&self, other: &Type) -> Option<Type> {
        if self.fits_untagged(other) {
            return Some(other.clone());
        }
        if other.fits_untagged(self) {
            return Some(self.clone());
        }
        match (self, other) {
            (Type::Array(a), Type::Array(b)) => Some(Type::Array(Box::new(a.unify_untagged(b)?))),
            (Type::Map(k1, v1), Type::Map(k2, v2)) => Some(Type::Map(
                Box::new(k1.unify_untagged(k2)?),
                Box::new(v1.unify_untagged(v2)?),
            )),
            _ => None,
        }
    }

    /// Тип значения после погашения обязательства `^C` → `C`.
    pub fn taken(&self) -> Type {
        match self {
            Type::Successor(object) => Type::Object(*object),
            other => other.clone(),
        }
    }

    /// Линейный служебный сборщик (`builder`, `mbuilder`).
    pub fn is_builder(&self) -> bool {
        matches!(self, Type::Builder(_) | Type::MapBuilder(..))
    }

    /// Допустимый тип ключа словаря; пригодность объекта (поля — скаляры,
    /// enum, такие же объекты) проверяет анализ (#212).
    pub fn is_map_key(&self) -> bool {
        matches!(
            self,
            Type::Int
                | Type::Bool
                | Type::Byte
                | Type::Char
                | Type::Float
                | Type::Rat
                | Type::Str
                | Type::Enum(_)
                | Type::Object(_)
                | Type::Variant(_)
        )
    }
}

/// Результат функции: значение или `void`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ResultType {
    Value(Type),
    Void,
}

pub use okkama_runtime_core::IntValue;

/// Модуль программы. Импорты пока сохраняются как ссылки без загрузки файлов.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub name: String,
    /// `v1.0.0`; пусто — модуль без версии.
    pub version: String,
    pub imports: Vec<Import>,
    pub enums: Vec<Enum>,
    pub roles: Vec<Role>,
    pub objects: Vec<Object>,
    /// Варианты — enum с payload (#290).
    pub variants: Vec<Variant>,
    /// Native objects (`native object H`, §14.1).
    pub handles: Vec<Handle>,
    /// Caps объектов (§8.5).
    pub caps: Vec<Cap>,
    /// Значения `const` модуля, построенные при запуске (#153).
    pub globals: Vec<Global>,
    /// Тестовый профиль (§15): тесты корневого модуля (имя и функция);
    /// `None` — production-модуль.
    pub tests: Option<Vec<(String, FuncId)>>,
    pub functions: Vec<Function>,
    /// Индекс функции-точки входа в `functions`.
    pub entry: Option<FuncId>,
    /// Every `...` stub site of the program (#1402), lowered or not: file and one-based line, warned of at launch.
    pub unimplemented: Vec<(String, u32)>,
    pub span: Span,
    pub debug: DebugInfo,
}

/// Отладочные сведения модуля: исходник каждой функции — для мест ошибок
/// исполнения. Это не часть программы: печать OIR и движки их не читают.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DebugInfo {
    /// Исходники модулей программы по номеру модуля (`None` — неизвестен).
    pub sources: Vec<Option<std::sync::Arc<SourceFile>>>,
    /// Номер модуля в `sources` для каждой функции `functions` (пусто — неизвестны).
    pub function_modules: Vec<usize>,
    /// Первый модуль корня (файлов программы); модули до него — импорты.
    pub first_root: usize,
    /// The build is for a debugger (#1863): each value keeps a register of its own.
    pub debugger: bool,
    /// What the program's own names stand for, for each function of `functions` (#1864); empty in an ordinary build.
    /// [`InstKind::Scope`] says which of them a place sees.
    pub bindings: Vec<Vec<Binding>>,
}

/// A name of the source and the value it has from some place on. The bindings a place sees are a list: the last one and, through
/// `outer`, those before it. A name that gets another value, and one that joins the values of two branches, has a
/// new binding with the same `name_id`; the last of them holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub name: String,
    pub role: BindingRole,
    pub value: ValueId,
    /// The same for all bindings of one declaration, and different for two declarations of one name.
    pub name_id: u32,
    pub outer: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingRole {
    /// `self`.
    Receiver,
    /// A parameter, a `let`, a name of a pattern or a loop, or a name an anonymous action took from around it.
    Local,
    /// A field of the object a constructor makes. It has its value when the bool `bound` is true.
    Field { bound: ValueId },
    /// The new value of a field in a successor; `self` has the old one.
    Next,
}

/// A name a stopped program shows, and where its value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Variable<'m> {
    pub name: &'m str,
    pub role: BindingRole,
    /// Its value; in a build for a debugger this is the register too.
    pub value: ValueId,
    pub ty: &'m Type,
}

impl Module {
    /// Исходник функции `func`, если он известен.
    pub fn source_of(&self, func: FuncId) -> Option<&SourceFile> {
        let module = *self.debug.function_modules.get(func.0)?;
        self.debug.sources.get(module)?.as_deref()
    }

    /// Функция `func` из файла самой программы, а не из импорта.
    pub fn in_root(&self, func: FuncId) -> bool {
        self.debug
            .function_modules
            .get(func.0)
            .is_some_and(|module| *module >= self.debug.first_root)
    }

    /// The names the instruction `pc` of `func` sees, in the order of their declarations (#1864), in a build for a debugger. A name
    /// whose value is not there on every way to `pc` is left out.
    pub fn variables(&self, func: FuncId, pc: u32) -> Vec<Variable<'_>> {
        let function = &self.functions[func.0];
        let Some(bindings) = self.debug.bindings.get(func.0) else { return Vec::new() };
        let mut index = pc as usize;
        let Some((id, block)) = function.blocks.iter().enumerate().find(|(_, block)| {
            let inside = index <= block.insts.len();
            if !inside {
                index -= block.insts.len() + 1;
            }
            inside
        }) else { return Vec::new() };
        let scope = block.insts[..index].iter().rev().find_map(|inst| match inst.kind {
            InstKind::Scope(scope) => Some(scope),
            _ => None,
        });
        let (Ok(definitions), Ok(dominators)) = (cfg::definitions(function), cfg::Dominators::compute(function)) else {
            return Vec::new();
        };
        let at = cfg::UsePoint::Inst(BlockId(id), index);
        let mut found: std::collections::BTreeMap<u32, Variable<'_>> = Default::default();
        let mut missing = std::collections::BTreeSet::new();
        let mut next = scope.flatten();
        while let Some(binding) = next.map(|index| &bindings[index as usize]) {
            next = binding.outer;
            if found.contains_key(&binding.name_id) || missing.contains(&binding.name_id) {
                continue;
            }
            let there = |value: ValueId| definitions.get(value.0).is_some_and(|definition| dominators.visible(*definition, at));
            let bound = match binding.role {
                BindingRole::Field { bound } => there(bound),
                _ => true,
            };
            if bound && there(binding.value) {
                found.insert(binding.name_id, Variable {
                    name: &binding.name,
                    role: binding.role,
                    value: binding.value,
                    ty: &function.values[binding.value.0],
                });
            } else {
                missing.insert(binding.name_id);
            }
        }
        found.into_values().collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub path: String,
    pub alias: Option<String>,
    pub take: Vec<String>,
    pub span: Span,
}

/// Объявление объекта (§8.1): поля в порядке объявления.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub name: String,
    pub fields: Vec<Field>,
    /// Таблицы свидетельства ролей, которые объект делает (`does`).
    pub does: Vec<Witness>,
    /// Функция `destroy`: `[destroy C]`, `(self) -> void` (§7).
    pub destroy: Option<FuncId>,
    /// The fields its `order` action compares, when it does nothing else (#1932): sorting then compares them
    /// without calling it. Empty for every other object.
    pub order: Vec<OrderKey>,
    /// Системный объект рантайма (`NativeFailure`, §9): значения создаёт
    /// только рантайм, класс даёт backend; actions — чтения полей.
    pub builtin: bool,
    pub span: Span,
}

impl Object {
    /// Поля системного `NativeFailure`, все `str`, в этом порядке.
    pub const NATIVE_FAILURE_FIELDS: [&'static str; 4] = ["domain", "code", "operation", "message"];

    pub fn is_native_failure(&self) -> bool {
        self.builtin && self.name == "NativeFailure"
    }
}

/// One field an object is ordered by (#1932).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrderKey {
    pub field: usize,
    /// The greatest value comes first.
    pub descending: bool,
}

/// Реализация роли объектом: функция для каждого слота роли по порядку.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Witness {
    pub role: RoleId,
    pub slots: Vec<FuncId>,
}

/// Объявление роли: слоты — сигнатуры actions в порядке объявления.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Role {
    pub name: String,
    pub methods: Vec<RoleMethod>,
    /// Системная роль (`Error`), доступная без импорта.
    pub builtin: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleMethod {
    pub name: String,
    pub params: Vec<Type>,
    pub result: ResultType,
}

impl Role {
    /// Системная роль `Error` с действием `text() -> str`.
    pub fn is_error(&self) -> bool {
        self.builtin && self.name == "Error"
    }

    /// Имя слота: `name`, а у перегруженного имени — `name#k` по порядку;
    /// `None`, если такого слота у роли нет (повреждённый модуль, #1064).
    pub fn slot_name(&self, slot: usize) -> Option<String> {
        let method = self.methods.get(slot)?;
        let same: Vec<usize> = (0..self.methods.len())
            .filter(|index| self.methods[*index].name == method.name)
            .collect();
        if same.len() == 1 {
            Some(method.name.clone())
        } else {
            let position = same.iter().position(|index| *index == slot).unwrap_or(0);
            Some(format!("{}#{position}", method.name))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub ty: Type,
    /// Функция `[default C.f]`, вычисляющая значение по умолчанию.
    pub default: Option<FuncId>,
    /// Слот `once let` (#491): `Maybe` значения, посчитанного один раз.
    /// Не участвует в `==`, хэше, `debug.Dump` и сохранении; наследник получает `none`.
    pub once: bool,
}

impl Module {
    pub fn object(&self, id: ObjectId) -> Option<&Object> {
        self.objects.get(id.0)
    }

    pub fn role(&self, id: RoleId) -> Option<&Role> {
        self.roles.get(id.0)
    }

    pub fn enum_decl(&self, id: EnumId) -> Option<&Enum> {
        self.enums.get(id.0)
    }

    pub fn handle(&self, id: HandleId) -> Option<&Handle> {
        self.handles.get(id.0)
    }

    pub fn cap(&self, id: CapId) -> Option<&Cap> {
        self.caps.get(id.0)
    }

    pub fn variant(&self, id: VariantId) -> Option<&Variant> {
        self.variants.get(id.0)
    }

    /// Вариант и номер случая, раскладка которого — `object`.
    pub fn variant_case(&self, object: ObjectId) -> Option<(VariantId, usize)> {
        self.variants.iter().enumerate().find_map(|(id, variant)| {
            let case = variant.cases.iter().position(|(_, case)| *case == object)?;
            Some((VariantId(id), case))
        })
    }

    /// Делает ли объект роль (по объявлению `does`).
    pub fn does(&self, object: ObjectId, role: RoleId) -> bool {
        self.object(object)
            .is_some_and(|object| object.does.iter().any(|witness| witness.role == role))
    }

    /// Можно ли бросить значение этого типа: объект, делающий `Error`, или роль `Error`.
    pub fn throwable(&self, ty: &Type) -> bool {
        match ty {
            Type::Object(object) => self.object(*object).is_some_and(|declared| {
                declared
                    .does
                    .iter()
                    .any(|witness| self.role(witness.role).is_some_and(Role::is_error))
            }),
            Type::Role(role) => self.role(*role).is_some_and(Role::is_error),
            Type::Variant(id) => self.variant(*id).is_some_and(|variant| {
                variant
                    .cases
                    .iter()
                    .all(|(_, case)| self.throwable(&Type::Object(*case)))
            }),
            _ => false,
        }
    }

    pub fn function(&self, id: FuncId) -> Option<&Function> {
        self.functions.get(id.0)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectId(pub usize);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RoleId(pub usize);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EnumId(pub usize);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HandleId(pub usize);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VariantId(pub usize);

/// Вариант — enum с payload (#290): значение — ровно один из случаев. У
/// каждого случая своя раскладка — объект модуля, поля которого — payload
/// этого случая, и только они: ни тега, ни полей других случаев. Создание,
/// номер случая и чтение payload — инструкции `variant.new`, `variant.tag`,
/// `variant.get`; как хранить значение, решает бэкенд.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variant {
    pub name: String,
    /// Случаи в порядке объявления: имя и объект раскладки.
    pub cases: Vec<(String, ObjectId)>,
    pub span: Span,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapId(pub usize);

/// `cap Owner::Name`: поля — функции над владельцем (`[method Owner]`),
/// каждое чтение вычисляет заново.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cap {
    pub name: String,
    pub owner: ObjectId,
    pub fields: Vec<(String, FuncId)>,
    pub span: Span,
}

/// `const` модуля (#153): массив или словарь, который движок строит один
/// раз при запуске программы функцией `init` без параметров и разделяет.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Global {
    pub ty: Type,
    pub init: FuncId,
}

/// Native object модуля: только имя; значения создаёт и читает рантайм.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handle {
    pub name: String,
    pub span: Span,
}

/// Объявление enum (§3): case в порядке объявления — это и их порядок (R06).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enum {
    pub name: String,
    pub cases: Vec<String>,
    pub span: Span,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FuncId(pub usize);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ValueId(pub usize);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub usize);

/// Атрибуты функции (§5.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Attr {
    Entry,
    /// Action объекта; первый параметр — `self`.
    Method(ObjectId),
    /// Конструктор: может выполнять `obj.new`.
    Ctor(ObjectId),
    /// Successor-действие: результат `^C`, может выполнять `obj.next`.
    Successor(ObjectId),
    /// Default поля объекта с данным индексом.
    Default(ObjectId, usize),
    /// Блок `destroy` объекта: вызывает только рантайм при закрытии региона.
    Destroy(ObjectId),
    /// `native`: тела нет, функцию с этим символом даёт рантайм backend
    /// (`runtime/stdio::stdout_write`, §14.1). Отказ provider — throwing.
    Extern(String),
    /// `hidden` (#365): вызов разрешён только функциям того же владельца.
    Hidden,
    /// #1112: this function's body was inlined here, recorded for listings. Since #1203 the verifier
    /// checks each copied instruction's origin, rather than granting rights to the whole caller.
    Inlined(FuncId),
    /// Intrinsic (§14.2): тела нет, его даёт рантайм. `objects` — объекты
    /// модуля, которые рантайм создаёт (результаты, Error std); `helpers` —
    /// функции программы, которые рантайм вызывает (действия значений
    /// receiver: `limit.seconds()`, `clock.wait(…)`).
    Intrinsic {
        name: String,
        objects: Vec<ObjectId>,
        helpers: Vec<FuncId>,
    },
    /// Async-функция (§13.1): `call` даёт холодный `future<R>`, тело
    /// исполняется при первом `await` (или `fut.spawn`).
    Async,
    /// Тело анонимного action (§11.1): первые `captures` параметров —
    /// захваты; `owner` — объект, в чьём action оно написано (читает его поля).
    Lambda {
        captures: usize,
        owner: Option<ObjectId>,
    },
}

impl Function {
    pub fn is_async(&self) -> bool {
        self.attrs.contains(&Attr::Async)
    }

    /// Место инструкции `pc` в нумерации, общей с Sparrow: инструкции блоков
    /// по порядку, терминатор блока — после его инструкций.
    pub fn span_at(&self, pc: u32) -> Option<Span> {
        let mut rest = pc as usize;
        for block in &self.blocks {
            match rest.cmp(&block.insts.len()) {
                std::cmp::Ordering::Less => return Some(block.insts[rest].span),
                std::cmp::Ordering::Equal => return Some(block.term.span),
                std::cmp::Ordering::Greater => rest -= block.insts.len() + 1,
            }
        }
        None
    }

    /// The statements a debugger can stop before, in the order of their instructions (#1863). Empty in an ordinary build.
    pub fn points(&self) -> Vec<Point> {
        let mut points = Vec::new();
        let mut pc = 0;
        for block in &self.blocks {
            for (at, inst) in block.insts.iter().enumerate() {
                if let InstKind::Point { inlined } = inst.kind {
                    points.push(Point { pc: pc + at as u32, span: inst.span, inlined });
                }
            }
            pc += block.insts.len() as u32 + 1;
        }
        points
    }

    /// Результат `call` функции: у async — `future<R>`.
    pub fn call_result(&self) -> ResultType {
        if self.is_async() {
            ResultType::Value(Type::Future(Box::new(self.result.clone())))
        } else {
            self.result.clone()
        }
    }

    /// Объект, которому принадлежит функция (метод, конструктор, successor, default).
    pub fn owner(&self) -> Option<ObjectId> {
        self.attrs.iter().find_map(|attr| match attr {
            Attr::Method(object)
            | Attr::Ctor(object)
            | Attr::Successor(object)
            | Attr::Default(object, _)
            | Attr::Destroy(object) => Some(*object),
            Attr::Lambda { owner, .. } => *owner,
            Attr::Entry
            | Attr::Hidden
            | Attr::Inlined(_)
            | Attr::Extern(_)
            | Attr::Async
            | Attr::Intrinsic { .. } => None,
        })
    }

    /// Имя intrinsic и объекты, которые рантайм создаёт.
    pub fn intrinsic(&self) -> Option<(&str, &[ObjectId])> {
        self.attrs.iter().find_map(|attr| match attr {
            Attr::Intrinsic { name, objects, .. } => Some((name.as_str(), objects.as_slice())),
            _ => None,
        })
    }

    /// Функции программы, которые вызывает intrinsic (пусто у остальных).
    pub fn intrinsic_helpers(&self) -> &[FuncId] {
        self.attrs
            .iter()
            .find_map(|attr| match attr {
                Attr::Intrinsic { helpers, .. } => Some(helpers.as_slice()),
                _ => None,
            })
            .unwrap_or(&[])
    }

    /// Символ рантайма, если функция — `native`.
    pub fn extern_symbol(&self) -> Option<&str> {
        self.attrs.iter().find_map(|attr| match attr {
            Attr::Extern(symbol) => Some(symbol.as_str()),
            _ => None,
        })
    }

    pub fn is_hidden(&self) -> bool {
        self.attrs.contains(&Attr::Hidden)
    }
}

/// Функция в форме SSA.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function {
    /// Символ без `@`, например `main` или `Purse.total`.
    pub symbol: String,
    /// Значения-параметры; определены на входе блока 0.
    pub params: Vec<ValueId>,
    pub result: ResultType,
    pub attrs: Vec<Attr>,
    /// Тип каждого значения функции по индексу `ValueId`.
    pub values: Vec<Type>,
    /// Блок 0 — вход функции.
    pub blocks: Vec<Block>,
    pub span: Span,
}

/// A statement a debugger can stop before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    /// Its instruction, numbered as in [`Function::span_at`].
    pub pc: u32,
    /// The statement in the source of the function.
    pub span: Span,
    /// As in [`InstKind::Point`].
    pub inlined: u32,
}

impl Function {
    pub fn value_type(&self, value: ValueId) -> Option<&Type> {
        self.values.get(value.0)
    }
}

/// #587 (OIR-2 §7.3): a channel's capabilities own the fresh messages it buffers, so `Channel<T>`, `Sending<T>`
/// and `Receiving<T>` carry `T` as if it were a field. Pairs (object, carried type) read off the channel
/// intrinsics' signatures; the runtime's `descriptor_flags` applies the same rule.
pub(crate) fn channel_carriers(module: &Module) -> Vec<(usize, Type)> {
    let mut carried = Vec::new();
    for function in &module.functions {
        let Some((name, _)) = function.intrinsic() else { continue };
        let param = |index: usize| function.params.get(index).and_then(|value| function.values.get(value.0));
        let result = match &function.result {
            ResultType::Value(ty) => Some(ty),
            ResultType::Void => None,
        };
        match (name, param(0)) {
            ("okkama.channel.Sending.send", Some(Type::Object(holder))) => {
                carried.extend(param(1).map(|message| (holder.0, message.clone())));
            }
            ("okkama.channel.Receiving.item", Some(Type::Object(holder))) => {
                carried.extend(result.map(|message| (holder.0, message.clone())));
            }
            ("okkama.channel.SelectedReceiving.item", Some(Type::Object(selector))) => {
                if let (Some(receivers), Some(Type::Object(item))) =
                    (module.objects[selector.0].fields.first(), result)
                    && let Type::Array(receiver) = &receivers.ty
                    && let Type::Object(receiver) = receiver.as_ref()
                    && let Some(payload) = module.objects[item.0].fields.get(1)
                {
                    carried.push((receiver.0, payload.ty.clone()));
                }
            }
            ("okkama.channel.Channel.sending" | "okkama.channel.Channel.receiving", Some(Type::Object(channel))) => {
                if let Some(Type::Object(endpoint)) = result {
                    carried.push((channel.0, Type::Object(*endpoint)));
                    carried.push((endpoint.0, Type::Object(*channel)));
                }
            }
            _ => {}
        }
    }
    carried
}

/// Базовый блок: параметры, инструкции и обязательный терминатор.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub params: Vec<ValueId>,
    /// Цель отказа любой инструкции блока (§6.2): аргументы определены до
    /// начала блока, значение `failure` добавляется последним параметром цели.
    pub unwind: Option<Target>,
    pub insts: Vec<Inst>,
    pub term: Terminator,
}

/// Переход к блоку с аргументами для его параметров.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub block: BlockId,
    pub args: Vec<ValueId>,
}

impl Target {
    pub fn new(block: BlockId) -> Self {
        Self {
            block,
            args: Vec::new(),
        }
    }
}

/// Инструкция с местоположением исходной конструкции.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inst {
    /// Определяемое значение; у инструкций без результата — `None`.
    pub result: Option<ValueId>,
    pub kind: InstKind,
    pub span: Span,
    /// #1203: the function whose body `inline` copied this instruction from. It has that function's rights in the
    /// verifier (`obj.new` of a constructor, `obj.next` of a successor, `obj.get` of the object's functions); the
    /// receiving function's own instructions do not. Not printed: a listing is the same with or without inlining.
    pub origin: Option<FuncId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Constant {
    Int(IntValue),
    Bool(bool),
    Byte(u8),
    /// Биты конечного binary64 (`f64::to_bits`): так константа сравнима.
    Float(u64),
    Char(char),
    Str(String),
}

impl Constant {
    pub fn ty(&self) -> Type {
        match self {
            Constant::Int(_) => Type::Int,
            Constant::Bool(_) => Type::Bool,
            Constant::Byte(_) => Type::Byte,
            Constant::Float(_) => Type::Float,
            Constant::Char(_) => Type::Char,
            Constant::Str(_) => Type::Str,
        }
    }
}

/// Операции над `float` (§16.2): неконечный результат, делитель 0 — trap.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum FloatOp {
    Add,
    Sub,
    Mul,
    Div,
    /// Остаток со знаком делимого (`fmod`), как `%` над `int`: `-2.5 % 2.0`
    /// — `-0.5`, `2.5 % -2.0` — `0.5`.
    Mod,
    Pow,
    Neg,
    Abs,
    Sqrt,
}

impl FloatOp {
    pub fn mnemonic(self) -> &'static str {
        match self {
            FloatOp::Add => "float.add",
            FloatOp::Sub => "float.sub",
            FloatOp::Mul => "float.mul",
            FloatOp::Div => "float.div",
            FloatOp::Mod => "float.mod",
            FloatOp::Pow => "float.pow",
            FloatOp::Neg => "float.neg",
            FloatOp::Abs => "float.abs",
            FloatOp::Sqrt => "float.sqrt",
        }
    }

    /// Число операндов.
    pub fn arity(self) -> usize {
        match self {
            FloatOp::Neg | FloatOp::Abs | FloatOp::Sqrt => 1,
            _ => 2,
        }
    }
}

/// Операции над `rat` (§16.2): `new` — из двух `int` (знаменатель 0 — trap),
/// остальные — над `rat`; делитель 0 — trap.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum RatOp {
    New,
    Add,
    Sub,
    Mul,
    Div,
    /// Остаток со знаком делимого: `a - b * trunc(a / b)`, `(-7/3) % (1/2)` — `-1/3`.
    Mod,
    Neg,
    Abs,
}

impl RatOp {
    pub fn mnemonic(self) -> &'static str {
        match self {
            RatOp::New => "rat.new",
            RatOp::Add => "rat.add",
            RatOp::Sub => "rat.sub",
            RatOp::Mul => "rat.mul",
            RatOp::Div => "rat.div",
            RatOp::Mod => "rat.mod",
            RatOp::Neg => "rat.neg",
            RatOp::Abs => "rat.abs",
        }
    }

    pub fn arity(self) -> usize {
        match self {
            RatOp::Neg | RatOp::Abs => 1,
            _ => 2,
        }
    }
}

/// Текст `float` по правилу Go `strconv.FormatFloat(x, 'g', -1, 64)` (D-032):
/// кратчайшие цифры, экспонента при порядке < -4 или ≥ 6 (`1e+06`, `2.5e-07`),
/// знак нуля сохраняется (`-0`).
pub fn format_float(value: f64) -> String {
    okkama_runtime_core::float::text(value)
}

/// Битовые действия над словом `int` (signed-64) или `byte` (8 бит), §16.2.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BitOp {
    BitCount,
    LeadingZeros,
    TrailingZeros,
    /// Поворот на счётчик `int` в `0..ширина-1`.
    RotateLeft,
    RotateRight,
    ReverseBits,
    SwapBytes,
}

impl BitOp {
    pub fn name(self) -> &'static str {
        match self {
            BitOp::BitCount => "bit_count",
            BitOp::LeadingZeros => "leading_zeros",
            BitOp::TrailingZeros => "trailing_zeros",
            BitOp::RotateLeft => "rotl",
            BitOp::RotateRight => "rotr",
            BitOp::ReverseBits => "reverse_bits",
            BitOp::SwapBytes => "swap_bytes",
        }
    }

    /// Действие Okkama с этим смыслом (`rotate_left`, а не `rotl`).
    pub fn from_action(name: &str) -> Option<Self> {
        Some(match name {
            "bit_count" => BitOp::BitCount,
            "leading_zeros" => BitOp::LeadingZeros,
            "trailing_zeros" => BitOp::TrailingZeros,
            "rotate_left" => BitOp::RotateLeft,
            "rotate_right" => BitOp::RotateRight,
            "reverse_bits" => BitOp::ReverseBits,
            "swap_bytes" => BitOp::SwapBytes,
            _ => return None,
        })
    }

    /// Результат — число битов (`int`), а не слово исходного типа.
    pub fn counts(self) -> bool {
        matches!(
            self,
            BitOp::BitCount | BitOp::LeadingZeros | BitOp::TrailingZeros
        )
    }

    pub fn rotates(self) -> bool {
        matches!(self, BitOp::RotateLeft | BitOp::RotateRight)
    }
}

/// Бинарные операции над `int` (§16.2).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum IntBinaryOp {
    Add,
    Sub,
    Mul,
    /// Остаток усечённого деления (знак делимого, как `%` Go; D-031).
    Mod,
    /// The quotient truncated toward zero: `(a / b).int()` without the `rat` (#1686).
    Div,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Ushr,
}

impl IntBinaryOp {
    pub fn mnemonic(self) -> &'static str {
        match self {
            IntBinaryOp::Add => "int.add",
            IntBinaryOp::Sub => "int.sub",
            IntBinaryOp::Mul => "int.mul",
            IntBinaryOp::Mod => "int.mod",
            IntBinaryOp::Div => "int.div",
            IntBinaryOp::And => "int.and",
            IntBinaryOp::Or => "int.or",
            IntBinaryOp::Xor => "int.xor",
            IntBinaryOp::Shl => "int.shl",
            IntBinaryOp::Shr => "int.shr",
            IntBinaryOp::Ushr => "int.ushr",
        }
    }

    /// Мнемоника той же операции над `byte` (`byte.and`, `byte.shl`, …).
    pub fn byte_mnemonic(self) -> String {
        self.mnemonic().replacen("int.", "byte.", 1)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum IntUnaryOp {
    Neg,
    /// Побитовая инверсия слова signed-64.
    Not,
}

impl IntUnaryOp {
    pub fn mnemonic(self) -> &'static str {
        match self {
            IntUnaryOp::Neg => "int.neg",
            IntUnaryOp::Not => "int.not",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum CompareOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CompareOp {
    pub fn suffix(self) -> &'static str {
        match self {
            CompareOp::Eq => "eq",
            CompareOp::Ne => "ne",
            CompareOp::Lt => "lt",
            CompareOp::Le => "le",
            CompareOp::Gt => "gt",
            CompareOp::Ge => "ge",
        }
    }

    pub fn is_equality(self) -> bool {
        matches!(self, CompareOp::Eq | CompareOp::Ne)
    }
}

/// Операции инструкций (§16).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstKind {
    Const(Constant),
    /// Значение `globals[index]` модуля (#153).
    Global(usize),
    IntBinary {
        op: IntBinaryOp,
        left: ValueId,
        right: ValueId,
    },
    IntUnary {
        op: IntUnaryOp,
        operand: ValueId,
    },
    IntCompare {
        op: CompareOp,
        left: ValueId,
        right: ValueId,
    },
    BoolNot(ValueId),
    /// Только `Eq` и `Ne`.
    BoolCompare {
        op: CompareOp,
        left: ValueId,
        right: ValueId,
    },
    StrConcat {
        left: ValueId,
        right: ValueId,
    },
    /// `a + b + c …` над строками (#1177): части вычислены слева направо, результат
    /// выделяется один раз. Не меньше трёх частей (две — `StrConcat`).
    StrConcatN(Vec<ValueId>),
    /// String equality and ordering: `Eq`, `Ne`, `Lt`, `Le`, `Gt` and `Ge`.
    StrCompare {
        op: CompareOp,
        left: ValueId,
        right: ValueId,
    },
    /// Новый объект: значения всех полей в порядке объявления.
    ObjNew {
        object: ObjectId,
        fields: Vec<ValueId>,
    },
    /// Связать поле объекта, чей `self` ушёл значением до конца конструктора
    /// (§11.3): только в конструкторе этого объекта.
    ObjInit {
        object: ValueId,
        field: usize,
        value: ValueId,
    },
    /// Слот `once let` (#491): `Maybe` значения; `none`, пока оно не посчитано.
    OnceLoad {
        object: ValueId,
        field: usize,
    },
    /// Запомнить значение `once let` (#491) в слоте `field` уже построенного
    /// объекта; `value` — `Maybe.some` значения.
    OnceStore {
        object: ValueId,
        field: usize,
        value: ValueId,
    },
    /// Чтение поля по индексу.
    ObjGet {
        object: ValueId,
        field: usize,
    },
    /// Создание объекта не завершено (#271): его скрытое поле `$pending`
    /// ещё не связано (ранний `self`) или не `false`. В отличие от `obj.get` —
    /// в любой функции: место вызова проверяет получателя до аргументов
    /// (§11.4).
    ObjPending {
        object: ValueId,
        field: usize,
    },
    /// Новый объект из полей `object` с заменами (successor).
    ObjNext {
        object: ValueId,
        updates: Vec<(usize, ValueId)>,
    },
    /// Прямой вызов функции модуля; у void-функции нет результата.
    Call {
        func: FuncId,
        args: Vec<ValueId>,
    },
    /// Погасить обязательство `^C` и получить значение `C`.
    SuccTake(ValueId),
    /// #790: hand a successor Future on: `Future<^C>` becomes `Future<C>` at an argument, field or result
    /// boundary. The same Future object: its outcome is the `C` reference either way (`^C` and `C` share a
    /// representation); the verifier admits only exactly this pair of types.
    FutureHandoff(ValueId),
    /// Преобразование из таблицы §16.1; целевой тип — тип результата.
    Cvt(ValueId),
    /// Конкретный объект → ограниченная ссылка роли (роль — тип результата).
    RoleWrap(ValueId),
    /// `any.box`: значение в непрозрачный box `any`.
    AnyBox(ValueId),
    /// `fn.closure @f [%c…]`: значение-функция из `@f` и снимка захватов —
    /// лямбды (`[lambda]`) или action объекта с захваченным receiver
    /// (`fn.bind`).
    FnClosure {
        func: FuncId,
        captures: Vec<ValueId>,
    },
    /// `call.fn %f(%a…)`.
    CallFn {
        callee: ValueId,
        args: Vec<ValueId>,
    },
    /// `cap.make %owner` (§8.5): capability владельца; тип — у результата.
    CapMake(ValueId),
    /// `call.cap %k, #N()`: recompute the cap field at index N.
    CallCap {
        cap: ValueId,
        field: usize,
    },
    /// `await %fu` (§13.1): только в `[async]`; результат — `R` future<R>.
    Await(ValueId),
    /// Unique temporary Future: consume its cache into the awaiting scope.
    AwaitTake(ValueId),
    /// `fut.spawn %fu`: запустить сейчас; результат — тот же Future.
    FutSpawn(ValueId),
    /// `worker.spawn %f(%a…)` (§18.1): синхронный action в отдельном
    /// процессе-воркере; результат — `future<R>` типа `%f`. `direct` — `%f`
    /// сам вход воркера (`spawn Worker(…).action(…)`); иначе `%f` — значение
    /// action, созданное `worker.bind`.
    WorkerSpawn {
        entry: ValueId,
        args: Vec<ValueId>,
        direct: bool,
    },
    /// `worker.bind %action, %entry, [%field…]`: bound action, которое
    /// `worker.spawn` исполнит в воркере: вход `%entry` заново конструирует
    /// receiver из значений его полей.
    WorkerBind {
        action: ValueId,
        entry: ValueId,
        fields: Vec<ValueId>,
    },
    /// `fut.cancel` / `fut.done` / `fut.cancelled` (§13.2).
    Fut {
        op: FutOp,
        future: ValueId,
    },
    /// Произвольное значение типа результата: заглушка поля на пути, где оно
    /// не связано; читать его можно только под проверкой признака связывания.
    Undef,
    /// Значение варианта (тип — из результата, #290): случай `case`, поля —
    /// по порядку полей его объекта.
    VariantNew {
        case: usize,
        fields: Vec<ValueId>,
    },
    /// Номер активного случая варианта (`int`).
    VariantTag(ValueId),
    /// Поле `field` случая `case`. Другой активный случай — ошибка программы:
    /// поле не читается.
    VariantGet {
        value: ValueId,
        case: usize,
        field: usize,
    },
    /// Объект случая → значение его варианта (тип — из результата).
    VariantOf(ValueId),
    /// Ссылка роли → ссылка другой роли (тип — из результата); если исходное
    /// значение её не делает — программная ошибка с текстом `message` (§9).
    RoleNarrow {
        value: ValueId,
        message: String,
    },
    /// Вызов слота роли на ограниченной ссылке.
    CallRole {
        receiver: ValueId,
        slot: usize,
        args: Vec<ValueId>,
    },
    /// `new` с причиной `handled`, если это новый типизированный отказ (§6.3).
    FailCaused {
        new: ValueId,
        handled: ValueId,
    },
    /// Массив из значений; тип элемента — из типа результата.
    ArrayNew(Vec<ValueId>),
    ArrayLen(ValueId),
    /// Элемент по индексу; вне границ — программная ошибка.
    ArrayGet {
        array: ValueId,
        index: ValueId,
    },
    /// `[start, end)` без clamp; нарушение границ — программная ошибка.
    ArraySlice {
        array: ValueId,
        start: ValueId,
        end: ValueId,
    },
    /// A copy of `array` with element `index` replaced by `value` (#250);
    /// out of bounds is a program error, as for `ArrayGet`.
    ArrayReplace {
        array: ValueId,
        index: ValueId,
        value: ValueId,
    },
    /// A copy of `array` without element `index` (#251); out of bounds is a
    /// program error, as for `ArrayGet`.
    ArrayRemove {
        array: ValueId,
        index: ValueId,
    },
    /// `a + b + ...` над массивами одного типа: результат выделяется один раз
    /// под сумму длин частей (цепочка `+` — одна инструкция).
    ArrayConcat(Vec<ValueId>),
    /// `a - b - ...`: элементы `array`, не равные ни одному элементу
    /// `removed`, в исходном порядке; одно выделение.
    ArrayDifference {
        array: ValueId,
        removed: Vec<ValueId>,
    },
    /// Склейка `array<str>` через разделитель.
    ArrayJoin {
        array: ValueId,
        separator: ValueId,
    },
    /// `array<never>` → `array<T>` (тип — из результата).
    Retag(ValueId),
    /// Пустой сборщик; тип элемента — из типа результата.
    BuilderNew,
    /// Пустой сборщик с местом под `count` элементов (#1171): подсказка, когда длина результата
    /// известна заранее (`map`); рантайм ограничивает её.
    BuilderSized(ValueId),
    BuilderPush {
        builder: ValueId,
        value: ValueId,
    },
    BuilderAppend {
        builder: ValueId,
        array: ValueId,
    },
    /// Целые `start..end` (`..=` при `inclusive`); `start > end` — программная ошибка.
    BuilderAppendRange {
        builder: ValueId,
        start: ValueId,
        end: ValueId,
        inclusive: bool,
    },
    BuilderFinish(ValueId),
    /// Строковая операция §12.5; операнды — по виду.
    Str {
        op: StrOp,
        args: Vec<ValueId>,
    },
    /// Глубокое равенство одинаковых статических типов (§16.3), `Eq` или `Ne`.
    ValCompare {
        op: CompareOp,
        left: ValueId,
        right: ValueId,
    },
    /// `abs()` и `sign()` целого.
    IntAbs(ValueId),
    IntSign(ValueId),
    /// Битовые операции над `byte`: `and or xor` двух `byte`; `shl shr ushr`
    /// со счётчиком `int` в 0..7 (иначе программная ошибка).
    ByteBinary {
        op: IntBinaryOp,
        left: ValueId,
        right: ValueId,
    },
    ByteNot(ValueId),
    /// `int → byte`: вне 0..255 — программная ошибка; `context` — префикс
    /// диагностики (`@byte() argument 3`), как у Perl.
    ByteFrom {
        value: ValueId,
        context: Option<String>,
    },
    ByteCompare {
        op: CompareOp,
        left: ValueId,
        right: ValueId,
    },
    /// Char equality and ordering: `Eq`, `Ne`, `Lt`, `Le`, `Gt` and `Ge`
    /// (`c.order(d)` lowers to `char.lt`), as `StrCompare`.
    CharCompare {
        op: CompareOp,
        left: ValueId,
        right: ValueId,
    },
    /// A statement of the source begins here (#1863): a debugger can stop before it. Only a build for a debugger has
    /// them; the instruction does nothing, and its span is the statement's.
    Point {
        /// How many bodies of collection actions, such as `map`, the statement is inside: such a body runs in the
        /// function that calls the action and has no frame of its own.
        inlined: u32,
    },
    /// From here to the next one in this block the code sees this binding of [`DebugInfo::bindings`] and those before it
    /// (#1864). Only a build for a debugger has them; the instruction does nothing. What it names is not read: an
    /// operand would change what the steps after the lowering find out about the values.
    Scope(Option<u32>),
    /// Открыть регион области (§7).
    RegionEnter,
    /// Владеть свободными идентичностями, достижимыми из `value`.
    RegionAdopt {
        region: ValueId,
        value: ValueId,
    },
    /// Передать владение: идентичности, достижимые из `value` и
    /// принадлежащие `from`, переходят к `to` (поле строящегося объекта
    /// принадлежит корню конструктора, а не вложенной области).
    RegionTransfer {
        from: ValueId,
        to: ValueId,
        value: ValueId,
    },
    /// Учитывать свободные идентичности `value` без владения: если их не
    /// примет вызванное действие, регион уничтожит их при закрытии.
    RegionTrack {
        region: ValueId,
        value: ValueId,
    },
    /// Закрыть регион: уничтожить его идентичности (кроме достижимых из
    /// `keep` — они освобождаются); первый отказ destroy — основной.
    RegionLeave {
        region: ValueId,
        keep: Option<ValueId>,
    },
    /// Закрыть регион на пути отказа: Error из `failure` освобождается,
    /// отказы destroy становятся вторичными.
    RegionUnwind {
        region: ValueId,
        failure: ValueId,
    },
    /// `region.leave` в async-функции программы с `async destroy` (#154):
    /// точка приостановки — async destroy ожидаются по порядку, отмена до
    /// конца закрытия не доставляется.
    RegionSettle {
        region: ValueId,
        keep: Option<ValueId>,
    },
    /// `region.unwind` в async-функции: то же на пути отказа.
    RegionSettleUnwind {
        region: ValueId,
        failure: ValueId,
    },
    /// #909 2b: a resource whose identity never leaves this scope (static): no region walk adopts it.
    ResourcePin {
        value: ValueId,
    },
    /// Destroy a pinned resource at its scope's exit, once; a destroy failure is raised.
    ResourceLeave {
        value: ValueId,
    },
    /// The same on the failure path; the result is `failure` with the destroy's failure as secondary.
    ResourceUnwind {
        value: ValueId,
        failure: ValueId,
    },
    /// #329: `resource.leave` of a static resource with an async destroy, in an async function: a suspension point
    /// that awaits the destroy shielded, as `region.settle` does; a destroy failure is raised.
    ResourceSettle {
        value: ValueId,
    },
    /// The same on the failure path; the result is `failure` with the destroy's failure as secondary.
    ResourceSettleUnwind {
        value: ValueId,
        failure: ValueId,
    },
    /// Отказ cleanup `cleanup` при идущем отказе `primary`: вторичный.
    FailSecondary {
        primary: ValueId,
        cleanup: ValueId,
    },
    /// Case enum по индексу в объявлении.
    EnumCase {
        ty: EnumId,
        case: usize,
    },
    /// Только `Eq` и `Ne`; операнды — один enum.
    EnumCompare {
        op: CompareOp,
        left: ValueId,
        right: ValueId,
    },
    /// Операция над `float` (операнды — по `op.arity()`).
    Float {
        op: FloatOp,
        args: Vec<ValueId>,
    },
    FloatCompare {
        op: CompareOp,
        left: ValueId,
        right: ValueId,
    },
    /// Знак `float`: `int` −1, 0 или 1.
    FloatSign(ValueId),
    /// Операция над `rat` (операнды — по `op.arity()`).
    Rat {
        op: RatOp,
        args: Vec<ValueId>,
    },
    RatCompare {
        op: CompareOp,
        left: ValueId,
        right: ValueId,
    },
    /// Знак `rat`: `int` −1, 0 или 1.
    RatSign(ValueId),
    /// Числитель (`denominator == false`) или знаменатель `rat` — `int` (#743).
    RatPart {
        value: ValueId,
        denominator: bool,
    },
    /// `range.new %a, %b, inclusive|exclusive`; начало больше конца — trap.
    RangeNew {
        start: ValueId,
        end: ValueId,
        inclusive: bool,
    },
    /// `range.start` / `range.end` (эксклюзивная верхняя граница).
    RangePart {
        range: ValueId,
        end: bool,
    },
    /// Битовое действие над `int` (`byte == false`) или `byte`; `count` —
    /// счётчик поворота.
    Bits {
        op: BitOp,
        byte: bool,
        value: ValueId,
        count: Option<ValueId>,
    },
    /// Словарь из пар; при повторе ключа побеждает последнее значение (R04).
    MapNew(Vec<(ValueId, ValueId)>),
    MapLen(ValueId),
    MapHas {
        map: ValueId,
        key: ValueId,
    },
    /// Значение по ключу; отсутствующий ключ — программная ошибка.
    MapGet {
        map: ValueId,
        key: ValueId,
    },
    /// Ключи в естественном порядке типа ключа (R06).
    MapKeys(ValueId),
    /// Значения в порядке ключей.
    MapValues(ValueId),
    /// `map<never,never>` → `map<K,V>` (тип — из результата).
    MapRetag(ValueId),
    /// `a + b + ...` над словарями одного типа; при повторе ключа побеждает
    /// значение более правой части.
    MapMerge(Vec<ValueId>),
    /// `a - b - ...`: записи `map`, ключей которых нет ни в одной из `removed`.
    MapDifference {
        map: ValueId,
        removed: Vec<ValueId>,
    },
    MapBuilderNew,
    /// `mbuilder.from m`: a builder that begins with the entries of `m`; `m` keeps its own (#1852).
    MapBuilderFrom(ValueId),
    MapBuilderPut {
        builder: ValueId,
        key: ValueId,
        value: ValueId,
    },
    /// Entry `entry` (from 0) of a map literal with guards (#1569): a key
    /// already in the builder fails the literal, as `map.new` does (#954).
    MapBuilderInsert {
        builder: ValueId,
        key: ValueId,
        value: ValueId,
        entry: u32,
    },
    MapBuilderFinish(ValueId),
}

/// Строковые операции (§12.5): семантика Perl-интерпретатора по code points.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum StrOp {
    /// `length()`: число code points.
    Len,
    /// `slice(start, end)` по code points, без clamp.
    Slice,
    /// `split(separator)`: буквальный; пустой разделитель — по code points.
    Split,
    /// `replace(target, replacement)`: все непересекающиеся вхождения.
    Replace,
    ReplaceFirst,
    /// `trim()`: крайние пробельные символы `\s` Perl.
    Trim,
    /// `chomp()`: один завершающий CRLF, LF или CR.
    Chomp,
    /// Строгий UTF-8 строки: `array<byte>` (строка как `ByteSource`, §15).
    Utf8,
    /// `find(part)`/`find_last(part)`: индекс code point или -1 (#210).
    Find,
    FindLast,
    StartsWith,
    EndsWith,
    TrimStart,
    TrimEnd,
    /// Unicode-регистр.
    Lower,
    Upper,
    /// `repeat(count)`: отрицательное число — ошибка.
    Repeat,
    Format,
    /// `characters()`: `array<char>` (#231).
    Characters,
}

impl StrOp {
    pub fn mnemonic(self) -> &'static str {
        match self {
            StrOp::Len => "str.len",
            StrOp::Slice => "str.slice",
            StrOp::Split => "str.split",
            StrOp::Replace => "str.replace",
            StrOp::ReplaceFirst => "str.replace_first",
            StrOp::Trim => "str.trim",
            StrOp::Chomp => "str.chomp",
            StrOp::Utf8 => "str.utf8",
            StrOp::Find => "str.find",
            StrOp::FindLast => "str.find_last",
            StrOp::StartsWith => "str.starts_with",
            StrOp::EndsWith => "str.ends_with",
            StrOp::TrimStart => "str.trim_start",
            StrOp::TrimEnd => "str.trim_end",
            StrOp::Lower => "str.lower",
            StrOp::Upper => "str.upper",
            StrOp::Repeat => "str.repeat",
            StrOp::Format => "str.format",
            StrOp::Characters => "str.characters",
        }
    }

    /// Число операндов, включая строку-receiver.
    pub fn arity(self) -> usize {
        match self {
            StrOp::Len
            | StrOp::Trim
            | StrOp::Chomp
            | StrOp::Utf8
            | StrOp::TrimStart
            | StrOp::TrimEnd
            | StrOp::Lower
            | StrOp::Upper
            | StrOp::Characters => 1,
            StrOp::Split
            | StrOp::Find
            | StrOp::FindLast
            | StrOp::StartsWith
            | StrOp::EndsWith
            | StrOp::Repeat
            | StrOp::Format => 2,
            StrOp::Slice | StrOp::Replace | StrOp::ReplaceFirst => 3,
        }
    }
}

/// The operands of an instruction, once for both borrows (#1006): `$iter` is
/// `iter` or `iter_mut`, `$m` turns a reference into the element (`*v` or `v`).
macro_rules! instruction_operands {
    ($kind:expr, $iter:ident, $m:ident) => {
            match $kind {
                InstKind::Const(_) => Vec::new(),
                InstKind::IntBinary { left, right, .. }
                | InstKind::IntCompare { left, right, .. }
                | InstKind::BoolCompare { left, right, .. }
                | InstKind::StrConcat { left, right }
                | InstKind::StrCompare { left, right, .. } => vec![$m!(left), $m!(right)],
                InstKind::IntUnary { operand, .. }
                | InstKind::BoolNot(operand)
                | InstKind::SuccTake(operand)
                | InstKind::FutureHandoff(operand)
                | InstKind::Cvt(operand)
                | InstKind::RoleWrap(operand)
                | InstKind::AnyBox(operand)
                | InstKind::RoleNarrow { value: operand, .. }
                | InstKind::VariantTag(operand)
                | InstKind::VariantOf(operand)
                | InstKind::VariantGet { value: operand, .. }
                | InstKind::ObjGet {
                    object: operand, ..
                }
                | InstKind::ObjPending {
                    object: operand, ..
                }
                | InstKind::OnceLoad {
                    object: operand, ..
                } => vec![$m!(operand)],
                InstKind::VariantNew { fields, .. } => fields.$iter().map(|v| $m!(v)).collect(),
                InstKind::CallRole { receiver, args, .. } => {
                    std::iter::once($m!(receiver)).chain(args.$iter().map(|v| $m!(v))).collect()
                }
                InstKind::FailCaused { new, handled } => vec![$m!(new), $m!(handled)],
                InstKind::ArrayNew(values) => values.$iter().map(|v| $m!(v)).collect(),
                InstKind::ArrayLen(value)
                | InstKind::Retag(value)
                | InstKind::BuilderFinish(value)
                | InstKind::IntAbs(value)
                | InstKind::IntSign(value) => vec![$m!(value)],
                InstKind::ArrayGet { array, index } => vec![$m!(array), $m!(index)],
                InstKind::ArraySlice { array, start, end } => vec![$m!(array), $m!(start), $m!(end)],
                InstKind::ArrayReplace { array, index, value } => vec![$m!(array), $m!(index), $m!(value)],
                InstKind::ArrayRemove { array, index } => vec![$m!(array), $m!(index)],
                InstKind::ArrayJoin { array, separator } => vec![$m!(array), $m!(separator)],
                InstKind::ArrayConcat(parts) | InstKind::MapMerge(parts) | InstKind::StrConcatN(parts) => {
                    parts.$iter().map(|v| $m!(v)).collect()
                }
                InstKind::ArrayDifference { array: base, removed }
                | InstKind::MapDifference { map: base, removed } => {
                    std::iter::once($m!(base)).chain(removed.$iter().map(|v| $m!(v))).collect()
                }
                InstKind::BuilderNew => Vec::new(),
                InstKind::BuilderSized(count) => vec![$m!(count)],
                InstKind::BuilderPush { builder, value } => vec![$m!(builder), $m!(value)],
                InstKind::BuilderAppend { builder, array } => vec![$m!(builder), $m!(array)],
                InstKind::BuilderAppendRange {
                    builder,
                    start,
                    end,
                    ..
                } => vec![$m!(builder), $m!(start), $m!(end)],
                InstKind::Str { args, .. } => args.$iter().map(|v| $m!(v)).collect(),
                InstKind::ValCompare { left, right, .. } => vec![$m!(left), $m!(right)],
                InstKind::ObjNew { fields, .. } => fields.$iter().map(|v| $m!(v)).collect(),
                InstKind::ObjNext { object, updates } => std::iter::once($m!(object))
                    .chain(updates.$iter().map(|(_, value)| $m!(value)))
                    .collect(),
                InstKind::Call { args, .. } => args.$iter().map(|v| $m!(v)).collect(),
                InstKind::ByteBinary { left, right, .. }
                | InstKind::ByteCompare { left, right, .. }
                | InstKind::CharCompare { left, right, .. }
                | InstKind::FloatCompare { left, right, .. }
                | InstKind::RatCompare { left, right, .. }
                | InstKind::EnumCompare { left, right, .. } => vec![$m!(left), $m!(right)],
                InstKind::Float { args, .. } => args.$iter().map(|v| $m!(v)).collect(),
                InstKind::FloatSign(value) => vec![$m!(value)],
                InstKind::Rat { args, .. } => args.$iter().map(|v| $m!(v)).collect(),
                InstKind::RatSign(value) | InstKind::RatPart { value, .. } => vec![$m!(value)],
                InstKind::RangeNew { start, end, .. } => vec![$m!(start), $m!(end)],
                InstKind::FnClosure { captures, .. } => captures.$iter().map(|v| $m!(v)).collect(),
                InstKind::Await(future) | InstKind::AwaitTake(future) | InstKind::FutSpawn(future) | InstKind::Fut { future, .. } => {
                    vec![$m!(future)]
                }
                InstKind::CapMake(owner) | InstKind::CallCap { cap: owner, .. } => vec![$m!(owner)],
                InstKind::ObjInit { object, value, .. } | InstKind::OnceStore { object, value, .. } => vec![$m!(object), $m!(value)],
                InstKind::CallFn { callee, args }
                | InstKind::WorkerSpawn {
                    entry: callee,
                    args,
                    ..
                } => std::iter::once($m!(callee)).chain(args.$iter().map(|v| $m!(v))).collect(),
                InstKind::WorkerBind {
                    action,
                    entry,
                    fields,
                } => [$m!(action), $m!(entry)]
                    .into_iter()
                    .chain(fields.$iter().map(|v| $m!(v)))
                    .collect(),
                InstKind::RangePart { range, .. } => vec![$m!(range)],
                InstKind::EnumCase { .. } | InstKind::Global(_) | InstKind::Point { .. } | InstKind::Scope(_)
                | InstKind::RegionEnter | InstKind::Undef => Vec::new(),
                InstKind::RegionAdopt { region, value } | InstKind::RegionTrack { region, value } => {
                    vec![$m!(region), $m!(value)]
                }
                InstKind::RegionTransfer { from, to, value } => vec![$m!(from), $m!(to), $m!(value)],
                InstKind::RegionLeave { region, keep } | InstKind::RegionSettle { region, keep } => {
                    std::iter::once($m!(region)).chain(keep.$iter().map(|v| $m!(v))).collect()
                }
                InstKind::RegionUnwind { region, failure }
                | InstKind::RegionSettleUnwind { region, failure } => vec![$m!(region), $m!(failure)],
                InstKind::FailSecondary { primary, cleanup } => vec![$m!(primary), $m!(cleanup)],
                InstKind::ResourcePin { value } | InstKind::ResourceLeave { value } | InstKind::ResourceSettle { value } => {
                    vec![$m!(value)]
                }
                InstKind::ResourceUnwind { value, failure } | InstKind::ResourceSettleUnwind { value, failure } => {
                    vec![$m!(value), $m!(failure)]
                }
                InstKind::ByteNot(value) | InstKind::ByteFrom { value, .. } => vec![$m!(value)],
                InstKind::Bits { value, count, .. } => {
                    std::iter::once($m!(value)).chain(count.$iter().map(|v| $m!(v))).collect()
                }
                InstKind::MapNew(entries) => entries.$iter().flat_map(|(k, v)| [$m!(k), $m!(v)]).collect(),
                InstKind::MapLen(value)
                | InstKind::MapKeys(value)
                | InstKind::MapValues(value)
                | InstKind::MapRetag(value)
                | InstKind::MapBuilderFrom(value)
                | InstKind::MapBuilderFinish(value) => vec![$m!(value)],
                InstKind::MapHas { map, key } | InstKind::MapGet { map, key } => vec![$m!(map), $m!(key)],
                InstKind::MapBuilderNew => Vec::new(),
                InstKind::MapBuilderPut {
                    builder,
                    key,
                    value,
                }
                | InstKind::MapBuilderInsert {
                    builder,
                    key,
                    value,
                    ..
                } => vec![$m!(builder), $m!(key), $m!(value)],
            }
    };
}

macro_rules! copied {
    ($value:expr) => {
        *$value
    };
}

macro_rules! borrowed {
    ($value:expr) => {
        $value
    };
}

impl InstKind {
    /// Значения, которые читает инструкция, в порядке операндов.
    pub fn operands(&self) -> Vec<ValueId> {
        instruction_operands!(self, iter, copied)
    }

    pub fn operands_mut(&mut self) -> Vec<&mut ValueId> {
        instruction_operands!(self, iter_mut, borrowed)
    }
}

/// Терминатор блока с местоположением.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terminator {
    pub kind: TermKind,
    pub span: Span,
}

/// Коды программных ошибок `trap` (§5.3).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TrapCode {
    /// Не выполнен `confirm` без `else`.
    Confirm,
    /// Начало диапазона больше конца.
    Range,
    /// `first()`/`last()` пустого массива.
    Empty,
    /// Поле не связано после тела конструктора.
    Unbound,
    /// Действие вызвано у объекта, чьё создание не завершено (§11.4, #271).
    Pending,
}

impl TrapCode {
    pub fn name(self) -> &'static str {
        match self {
            TrapCode::Confirm => "confirm",
            TrapCode::Range => "range",
            TrapCode::Empty => "empty",
            TrapCode::Unbound => "unbound",
            TrapCode::Pending => "pending",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TermKind {
    Br(Target),
    Cond {
        condition: ValueId,
        then_target: Target,
        else_target: Target,
    },
    Ret(Option<ValueId>),
    /// Неперехватываемый отказ с точной строкой.
    Panic(ValueId),
    Trap {
        code: TrapCode,
        message: String,
    },
    Unreachable,
    /// Поднять типизированный отказ: объект или роль, делающие `Error`.
    Throw(ValueId),
    /// Продолжить распространение отказа `failure`.
    Raise(ValueId),
    /// Выбор catch (§6.4): при совпадении `handler` получает пойманное
    /// значение последним аргументом, иначе управление идёт в `next`.
    Catch {
        failure: ValueId,
        ty: CatchType,
        handler: Target,
        next: Target,
    },
    /// `xs[i] else fallback`: `found` получает элемент последним аргументом.
    ArrayLookup {
        array: ValueId,
        index: ValueId,
        found: Target,
        missing: Target,
    },
    /// `m[k] else fallback`: `found` получает значение последним аргументом.
    MapLookup {
        map: ValueId,
        key: ValueId,
        found: Target,
        missing: Target,
    },
}

/// Тип в `catch`: конкретный объект, делающий `Error`, или роль `Error`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum CatchType {
    Object(ObjectId),
    Role(RoleId),
    /// Значение error enum с payload: любой его случай (#290).
    Variant(VariantId),
}

impl CatchType {
    pub fn ty(self) -> Type {
        match self {
            CatchType::Object(object) => Type::Object(object),
            CatchType::Role(role) => Type::Role(role),
            CatchType::Variant(id) => Type::Variant(id),
        }
    }
}

/// The targets of a terminator, once for both borrows (#1003): the default
/// binding mode makes each arm `&Target` or `&mut Target`.
macro_rules! terminator_targets {
    ($kind:expr) => {
        match $kind {
            TermKind::Br(target) => vec![target],
            TermKind::Cond {
                then_target,
                else_target,
                ..
            } => vec![then_target, else_target],
            TermKind::Catch { handler, next, .. } => vec![handler, next],
            TermKind::ArrayLookup { found, missing, .. }
            | TermKind::MapLookup { found, missing, .. } => vec![found, missing],
            TermKind::Ret(_)
            | TermKind::Panic(_)
            | TermKind::Trap { .. }
            | TermKind::Unreachable
            | TermKind::Throw(_)
            | TermKind::Raise(_) => Vec::new(),
        }
    };
}

/// The operands of a terminator, once for both borrows (#1003), as
/// `instruction_operands`: `$m` turns a reference into the element.
macro_rules! terminator_operands {
    ($kind:expr, $m:ident) => {
        match $kind {
            TermKind::Cond { condition, .. } => vec![$m!(condition)],
            TermKind::Ret(Some(value))
            | TermKind::Panic(value)
            | TermKind::Throw(value)
            | TermKind::Raise(value)
            | TermKind::Catch { failure: value, .. } => vec![$m!(value)],
            TermKind::ArrayLookup { array, index, .. } => vec![$m!(array), $m!(index)],
            TermKind::MapLookup { map, key, .. } => vec![$m!(map), $m!(key)],
            TermKind::Br(_)
            | TermKind::Ret(None)
            | TermKind::Trap { .. }
            | TermKind::Unreachable => Vec::new(),
        }
    };
}

impl TermKind {
    pub fn targets(&self) -> Vec<&Target> {
        terminator_targets!(self)
    }

    pub fn targets_mut(&mut self) -> Vec<&mut Target> {
        terminator_targets!(self)
    }

    /// Значения, которые читает терминатор, кроме аргументов переходов.
    pub fn operands(&self) -> Vec<ValueId> {
        terminator_operands!(self, copied)
    }

    pub fn operands_mut(&mut self) -> Vec<&mut ValueId> {
        terminator_operands!(self, borrowed)
    }

    /// Терминатор передаёт отказ (в цель unwind блока или из функции).
    pub fn fails(&self) -> bool {
        matches!(
            self,
            TermKind::Panic(_)
                | TermKind::Trap { .. }
                | TermKind::Unreachable
                | TermKind::Throw(_)
                | TermKind::Raise(_)
        )
    }
}
