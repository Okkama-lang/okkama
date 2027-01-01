//! Проверка тел: имена, типы, вызовы, управление потоком.
//!
//! [`Checker`] обходит одно тело и строит его THIR. Каждая конструкция даёт
//! [`Expr`]: значение типа `ty`, отсутствие значения (`ty: None`) или уход
//! управления (`diverges`). Ошибка сообщается один раз и превращает значение
//! в `Ty::Error`, с которым дальнейшие проверки молчат, — так находятся все
//! независимые ошибки тела, а не только первая.
//!
//! Код после ухода управления проверяется так же, как живой, но его типы не
//! участвуют в слиянии ветвей.

mod builtin;
mod delegation;

pub use builtin::{BlockForm, BuiltinAction, BuiltinPage, builtin_names, builtin_type_page};
mod call;
pub(crate) mod keyed;
mod collections;
mod comparable;
pub use comparable::Summaries as ComparabilitySummaries;
mod consts;
mod expected;
mod expr;
mod frame;
mod generics;
mod interpolation;
mod membership;
mod regex;
mod selection; // #1599
mod stmt;
pub(crate) use stmt::strip_grouping;
mod variants;

use std::collections::HashMap;

use super::registry::{CtorShape, Registry};
use super::thir::{
    Block, Body, BodyOwner, Coercion, Expr, ExprKind, Local, LocalId, Stmt, StmtKind,
};
use super::ty::{ObjectId, ParamId, Ty};
use crate::source::Span;
use crate::syntax::ast;
use expected::{Expected, ExpectedTy};

/// Вид тела: от него зависят `self`, `return`, связывание полей.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Entry,
    Method,
    Successor,
    Ctor,
    Default,
    Destroy,
    CapField,
    Closure,
    Test,
    /// Инициализатор `const` модуля (#153).
    Const,
}

/// Активный цикл: цель `next`/`last` и типы значений `last`.
#[derive(Clone, Debug)]
pub(super) struct LoopCtx {
    /// Тело `map`/`filter`/`reduce`: `next`/`last` запрещены.
    pub functional: bool,
    /// Значение цикла используется (`loop` в позиции значения).
    pub want: bool,
    /// Типы значений `last value` (по порядку).
    pub exits: Vec<Ty>,
    /// Цикл имеет `last` без значения или выход по исчерпанию.
    pub plain_exit: bool,
    /// Bare `last` сохраняет накопленное значение (`for`), а не запрещён (`loop`).
    pub bare_last_ok: bool,
    /// Ожидаемый тип значения цикла: граница значений `last`.
    pub expected: ExpectedTy,
    /// How many `defer`s enclosed the loop when it began: `next`/`last` cannot leave a `defer` for it.
    pub deferred: usize,
}

/// Видимые снаружи локальные для тела анонимного действия.
#[derive(Clone, Debug, Default)]
pub(super) struct Outer {
    /// Имя → (локальная внешнего тела, тип).
    pub visible: HashMap<String, (LocalId, Ty)>,
    /// Names the enclosing body sees only through its own outer bodies and
    /// has not captured yet: the enclosing body captures one when this body
    /// first uses it (#1077), so nothing unused is captured and captures
    /// keep the order of first use.
    pub inherited: HashMap<String, Ty>,
    pub self_ty: Option<Ty>,
    /// Constant bindings cross closures without runtime captures.
    pub constants: HashMap<String, (Ty, keyed::Key)>,
}

/// A capture whose outer local does not exist yet: the enclosing body
/// creates it after this body is checked ([`Checker::resolve_captures`]).
pub(super) const PENDING_CAPTURE: LocalId = LocalId(usize::MAX);

pub(super) struct Checker<'r, 'a> {
    pub reg: &'r mut Registry<'a>,
    pub module: usize,
    pub kind: Kind,
    pub object: Option<ObjectId>,
    /// Видимые параметры типа (generic-объявление).
    pub generics: Vec<(String, ParamId)>,
    /// What visible type parameters stand for: a parameter's default value,
    /// checked at a call of a generic object's member, names the object's
    /// parameters and gets the call's type arguments (#1294). Empty elsewhere.
    pub bound: Vec<(ParamId, Ty)>,
    /// Тип `self` (объект с параметрами как аргументами).
    pub self_ty: Option<Ty>,
    /// Объявленный результат тела; `None` — `void`.
    pub result: Option<Ty>,
    pub is_async: bool,
    pub locals: Vec<Local>,
    /// Source uses of each active shorthand binding (#1570).
    element_uses: Vec<usize>,
    pub scopes: Vec<HashMap<String, LocalId>>,
    pub loops: Vec<LoopCtx>,
    pub index_receivers: Vec<Expr>, // #1599
    /// A lexical receiver available through the lazy `$index_receiver` capture.
    pub inherited_index_receiver: bool,
    /// The `defer` expressions being checked around the current point (#1246); an anonymous action inside one is a
    /// checker of its own and starts at zero.
    pub deferred: usize,
    /// Глубина тел `catch`: `throw;` допустим только внутри.
    pub catch_depth: usize,
    /// Текст ошибки `role.narrow` для текущей границы (`let x is R = …`).
    pub narrow_message: Option<String>,
    /// The guard of a `for` (#1576), checked as the condition of the `if` it becomes: its errors say
    /// `For guard`, not `If condition`.
    pub for_guard: Option<Span>,
    /// Внешнее тело анонимного действия.
    pub outer: Option<Outer>,
    /// (outer local, inner local) in the order of first use in the body;
    /// the outer local is [`PENDING_CAPTURE`] for a name from
    /// [`Outer::inherited`], named in `pending_captures`.
    pub captures: Vec<(LocalId, LocalId)>,
    /// Index into `captures` and the name of each pending capture.
    pub pending_captures: Vec<(usize, String)>,
    /// Поля, которые тело shorthand-конструктора читает по имени.
    pub shorthand_fields: Vec<usize>,
    /// Тело поля внешнего cap: поля владельца читаются как `Owner::field`.
    pub cap_external: bool,
    /// Scopes below this index are hidden: a parameter's default value is
    /// checked at the call without the caller's locals (#149).
    pub barrier: Option<usize>,
    /// The `try?` being checked is the operand of a fallback (`try? x else y`):
    /// with no successful path its type may come from the fallback (#307).
    pub open_try: bool,
    /// Locals bound by `once let`: another `once let` may read them (#491).
    pub once_locals: Vec<LocalId>,
    /// The scope depth of the action body's own statements: a `once let`
    /// stands there, not in a nested block (#491).
    pub body_scope: Option<usize>,
    /// Local declarations evaluated immediately before the current statement:
    /// regex groups (#1546), the cap source and preceding bindings (#1803).
    pub before: Vec<Stmt>,
    /// [`Body::statements`].
    statements: Vec<(Span, Span)>,
    /// The names of every regex group of the body so far, for the message where one is out of sight.
    pub group_names: Vec<String>,
    /// The variables of groups: no source can rebind them, and the match does.
    pub group_locals: Vec<LocalId>,
    /// Resolved by binding identity so ordinary lexical shadowing still applies.
    pub constant_values: HashMap<LocalId, (Ty, keyed::Key)>,
    /// The matches of the body so far, for the messages where one stands for its text.
    matches: Vec<regex::Found>,
}

/// Validate family declarations before any speculative default checking.
pub(super) fn check_key_declarations(reg: &mut Registry<'_>) {
    for object in 0..reg.objects.len() {
        keyed::check_keys(reg, ObjectId(object));
    }
}

/// Проверить все тела программы: зависимости раньше корня, в порядке исходника.
pub(super) fn check_bodies(reg: &mut Registry<'_>) -> Vec<Body> {
    let mut bodies = Vec::new();
    // Declarations first: their uses name the parameter best (#1295).
    reg.note_declared_value_uses();
    // Every constant, used or not, is computed once and reports its errors (#153).
    for id in 0..reg.consts.len() {
        let _ = consts::evaluate(reg, id);
    }
    for module in 0..reg.modules.len() {
        reg.set_module(module);
        let objects: Vec<ObjectId> = (0..reg.objects.len())
            .map(ObjectId)
            .filter(|id| reg.objects[id.0].module == module && reg.objects[id.0].decl.is_some())
            .collect();
        for object in objects {
            check_object(reg, object, &mut bodies);
        }
        for index in 0..reg.tests.len() {
            let test = reg.tests[index].clone();
            if test.module != module {
                continue;
            }
            let mut checker = Checker::new(reg, Kind::Test, None, None);
            checker.module = module;
            checker.reg.set_module(module);
            checker.is_async = test.is_async;
            let block = checker.body(test.body, &test.name);
            bodies.push(checker.finish(BodyOwner::Test(index), Vec::new(), block, test.span));
        }
        if module == reg.entry_module
            && let Some(entry) = reg.entry {
                let mut checker = Checker::new(reg, Kind::Entry, None, Some(Ty::Int));
                checker.is_async = entry.is_async;
                let block = checker.body(&entry.body, &entry.name.text);
                bodies.push(checker.finish(BodyOwner::Entry, Vec::new(), block, entry.span));
            }
    }
    Checker::new(reg, Kind::Entry, None, None).check_equality_arguments();
    reg.check_key_arguments();
    // Defaults that failed only at a call (#1294): said when nothing else is.
    let failures = std::mem::take(&mut reg.default_failures);
    if reg.errors.is_empty() {
        reg.errors.extend(failures);
    }
    bodies
}

/// Field types written as `has name = value;` (#967), inferred from the
/// initializer once every signature is known and before anything reads
/// field types. Compile-time only, with the ordinary checker: the
/// initializer is checked where it is declared (no constructor, no `self`,
/// no other field), so its type never depends on another inferred field and
/// the order of declarations does not matter. A type an annotation could
/// not write (an empty `[]` or `[:]` without an element type, a range, …)
/// is not inferred, and nothing widens to `any`; such a field is reported
/// at its name and needs its type written.
pub(super) fn infer_field_types(reg: &mut Registry<'_>) {
    let pending: Vec<(usize, usize)> = (0..reg.objects.len())
        .flat_map(|object| {
            let fields = &reg.objects[object].fields;
            (0..fields.len())
                .filter(move |field| fields[*field].inferred && fields[*field].default.is_some())
                .map(move |field| (object, field))
                .collect::<Vec<_>>()
        })
        .collect();
    if pending.is_empty() {
        return;
    }
    let module = reg.current_module();
    // An initializer may read constants: they are computed once, with their
    // own errors, as `check_bodies` would compute them first.
    for id in 0..reg.consts.len() {
        let _ = consts::evaluate(reg, id);
    }
    let mut found = Vec::new();
    for &(object, field) in &pending {
        let default = reg.objects[object].fields[field].default.expect("pending fields have an initializer");
        let marks = (reg.errors.len(), reg.warnings.len(), reg.key_uses.len(), reg.equality_uses.len());
        let mut checker = Checker::new(reg, Kind::Default, Some(ObjectId(object)), None);
        let value = checker.value(default, Expected::Free);
        let ty = Checker::ty_of(&value).taken();
        let diverges = value.diverges;
        let reported = reg.errors.len() > marks.0;
        // Inferred: the body is checked again against the type, with its
        // errors, by `check_object`; this run leaves no trace.
        let inferred = !reported && !diverges && value.ty.is_some() && writable(&ty);
        if inferred {
            reg.errors.truncate(marks.0);
            reg.warnings.truncate(marks.1);
            reg.key_uses.truncate(marks.2);
            reg.equality_uses.truncate(marks.3);
        }
        found.push((inferred, ty, diverges, reported, value.ty.is_some()));
    }
    for ((object, field), (inferred, ty, diverges, reported, has_value)) in pending.into_iter().zip(found) {
        if inferred {
            reg.objects[object].fields[field].ty = ty;
            continue;
        }
        // Not inferred: the field stays `Ty::Error` and its initializer is
        // not checked again (`check_object`), so each problem is said once.
        if reported && !diverges {
            continue;
        }
        let info = &reg.objects[object];
        let (name, owner, span) = (info.fields[field].name.clone(), info.name.clone(), info.fields[field].span);
        let why = if diverges || !has_value {
            "its initializer produces no value".to_string()
        } else if mentions_never(&ty) {
            "an empty [] or [:] in its initializer has no element type".to_string()
        } else {
            format!("its initializer has type {}, which a field type cannot name", reg.type_name_in(info.module, &ty))
        };
        reg.set_module(info.module);
        reg.error(span, format!("Field \"{name}\" of object \"{owner}\" needs a type: {why}; write \"has {name} is T = ...;\""));
    }
    reg.set_module(module);
}

/// A type a field annotation can write (#967): an inferred field type is one
/// of these, so inference adds no type a declaration could not have.
fn writable(ty: &Ty) -> bool {
    match ty {
        Ty::Int | Ty::Bool | Ty::Byte | Ty::Char | Ty::Float | Ty::Rat | Ty::Str | Ty::Any => true,
        Ty::Enum(_) | Ty::Handle(_) | Ty::Param(_) => true,
        Ty::Array(element) => writable(element),
        Ty::Map(key, value) => writable(key) && writable(value),
        Ty::Object(_, args) | Ty::Role(_, args) | Ty::Variant(_, args) | Ty::Cap(_, args, _) => args.iter().all(writable),
        Ty::Action(action) => action.params.iter().all(writable) && action.result.as_ref().is_none_or(writable),
        Ty::Future(Some(result)) => writable(result),
        Ty::Future(None) | Ty::Range | Ty::Successor(_) | Ty::Varargs(_) | Ty::Test | Ty::Never | Ty::Void | Ty::Error => false,
    }
}

/// `ty` has an untyped empty collection somewhere: `@never`, `%never:never`.
fn mentions_never(ty: &Ty) -> bool {
    match ty {
        Ty::Never => true,
        Ty::Array(element) => mentions_never(element),
        Ty::Map(key, value) => mentions_never(key) || mentions_never(value),
        Ty::Object(_, args) | Ty::Role(_, args) | Ty::Variant(_, args) | Ty::Cap(_, args, _) => args.iter().any(mentions_never),
        _ => false,
    }
}

/// Default values of parameters (#149), checked once where they are
/// declared: each call that leaves a parameter out checks its value again at
/// the call (so it is evaluated there) without repeating these errors.
fn check_param_defaults(reg: &mut Registry<'_>, object: ObjectId) {
    let mut defaults = Vec::new();
    for ctor in &reg.objects[object.0].ctors {
        if let CtorShape::Full { params, defaults: values, .. } = &ctor.shape {
            for ((_, ty), value) in params.iter().zip(values) {
                if let Some(value) = value {
                    defaults.push((*value, ty.clone()));
                }
            }
        }
    }
    for method in &reg.objects[object.0].methods {
        if let Some(decl) = method.decl {
            for ((_, ty), param) in method.params.iter().zip(&decl.params) {
                if let Some(value) = &param.default {
                    defaults.push((value, ty.clone()));
                }
            }
        }
    }
    for (value, ty) in defaults {
        let mut checker = Checker::new(reg, Kind::Default, Some(object), Some(ty.clone()));
        checker.self_ty = None;
        let checked = checker.value(value, Expected::Required(&ty));
        let checked = checker.coerce(checked, &ty, value.span, "Default value");
        let mut stmts = std::mem::take(&mut checker.before);
        stmts.push(Stmt { kind: StmtKind::Expr(checked), span: value.span });
        let body = Body {
            owner: BodyOwner::ParamDefault,
            module: checker.module,
            locals: std::mem::take(&mut checker.locals),
            params: Vec::new(),
            block: Block { stmts, span: value.span },
            statements: Vec::new(),
            returns_value: true,
            is_async: false,
            span: value.span,
        };
        reg.param_defaults.push(body);
    }
}

fn check_object(reg: &mut Registry<'_>, object: ObjectId, bodies: &mut Vec<Body>) {
    // Defaults: в области объявления, без локальных вызывающего (§10).
    for field in 0..reg.objects[object.0].fields.len() {
        let info = &reg.objects[object.0].fields[field];
        let (Some(default), ty) = (info.default, info.ty.clone()) else {
            continue;
        };
        // A field whose type could not be inferred has said why (#967).
        if info.inferred && ty.is_error() {
            continue;
        }
        let mut checker = Checker::new(reg, Kind::Default, Some(object), Some(ty.clone()));
        let value = checker.value(default, Expected::Required(&ty));
        let value = checker.coerce(value, &ty, default.span, "Field default");
        let block = Block {
            stmts: vec![Stmt {
                kind: StmtKind::Expr(value),
                span: default.span,
            }],
            span: default.span,
        };
        bodies.push(checker.finish(
            BodyOwner::Default { object, field },
            Vec::new(),
            block,
            default.span,
        ));
    }
    for ctor in 0..reg.objects[object.0].ctors.len() {
        let body = check_ctor(reg, object, ctor);
        bodies.push(body);
    }
    keyed::check_keys(reg, object);
    check_param_defaults(reg, object);
    for method in 0..reg.objects[object.0].methods.len() {
        let info = &reg.objects[object.0].methods[method];
        let Some(decl) = info.decl else {
            continue;
        };
        let (params, result, successor, is_async) = (
            info.params.clone(),
            info.result.clone(),
            info.successor,
            info.is_async,
        );
        let kind = if successor {
            Kind::Successor
        } else {
            Kind::Method
        };
        let mut checker = Checker::new(reg, kind, Some(object), result);
        checker.is_async = is_async;
        let mut locals = Vec::new();
        for ((_, ty), param) in params.iter().zip(&decl.params) {
            let local = checker.declare_param(&param.name, ty.clone(), param.variadic);
            locals.push(local);
        }
        if let Some((Some(binding), key)) = decl.keyed.as_deref() {
            if let Some(param) = decl.params.iter().find(|param| param.name.text == binding.text) {
                checker.error(param.name.span, "Variant parameter conflicts with the constant key binding");
            } else if let Some((ty, value)) = checker.reg.key_values.get(&(checker.module, key.span)).cloned() {
                let local = checker.declare(binding, ty.clone(), false);
                checker.constant_values.insert(local, (ty, value));
            }
        };
        // #1586: delegation becomes an ordinary checked body before lowering.
        let errors_before = checker.reg.errors.len();
        let delegated = decl.delegate.as_ref().map(|_| checker.delegation(decl, &params, successor));
        if checker.reg.errors.len() != errors_before {
            continue;
        }
        let body = delegated.as_ref().unwrap_or(&decl.body);
        let block = if successor {
            let out = checker.block(body, false, Expected::Free);
            checker.replacement_tail(&out, body);
            checker.block_of(out)
        } else {
            checker.body(body, &decl.name.text)
        };
        bodies.push(checker.finish(
            BodyOwner::Method { object, method },
            locals,
            block,
            decl.span,
        ));
    }
    if let Some(destroy) = reg.objects[object.0].destroy {
        let mut checker = Checker::new(reg, Kind::Destroy, Some(object), None);
        checker.is_async = destroy.is_async;
        let block = checker.body(&destroy.body, "destroy");
        bodies.push(checker.finish(
            BodyOwner::Destroy { object },
            Vec::new(),
            block,
            destroy.span,
        ));
    }
    for cap in 0..reg.objects[object.0].caps.len() {
        for field in 0..reg.objects[object.0].caps[cap].fields.len() {
            let (name, ty, body) = reg.objects[object.0].caps[cap].fields[field].clone();
            let external = reg.objects[object.0].caps[cap].external;
            let mut checker = Checker::new(reg, Kind::CapField, Some(object), Some(ty));
            checker.cap_external = external;
            let block = checker.body(body, &name);
            bodies.push(checker.finish(
                BodyOwner::CapField { object, cap, field },
                Vec::new(),
                block,
                body.span,
            ));
        }
    }
}

fn check_ctor(reg: &mut Registry<'_>, object: ObjectId, ctor: usize) -> Body {
    let info = &reg.objects[object.0].ctors[ctor];
    let span = info.span;
    let shape = info.shape.clone();
    let self_ty = reg.self_type(object);
    let mut checker = Checker::new(reg, Kind::Ctor, Some(object), Some(self_ty));
    let mut locals = Vec::new();
    let body = match shape {
        CtorShape::Full {
            params,
            names,
            variadic,
            body,
            ..
        } => {
            let count = params.len();
            for (index, ((_, ty), name)) in params.into_iter().zip(names).enumerate() {
                let local = checker.declare_param(name, ty, variadic && index + 1 == count);
                locals.push(local);
            }
            Some(body)
        }
        CtorShape::Shorthand { fields, body } => {
            // В теле shorthand поля списка читаются по имени (§11.3).
            let named: Vec<(String, Ty)> = fields
                .iter()
                .map(|field| {
                    let info = &checker.reg.objects[object.0].fields[*field];
                    (info.name.clone(), info.ty.clone())
                })
                .collect();
            for (name, ty) in named {
                let name = ast::Name { text: name, span };
                locals.push(checker.declare_param(&name, ty, false));
            }
            checker.shorthand_fields = fields;
            body
        }
    };
    let block = match body {
        Some(body) => {
            let out = checker.block(body, false, Expected::Free);
            checker.block_of(out)
        }
        None => Block {
            stmts: Vec::new(),
            span,
        },
    };
    checker.finish(BodyOwner::Ctor { object, ctor }, locals, block, span)
}

impl<'r, 'a> Checker<'r, 'a> {
    pub fn new(
        reg: &'r mut Registry<'a>,
        kind: Kind,
        object: Option<ObjectId>,
        result: Option<Ty>,
    ) -> Self {
        let module = match object {
            Some(object) => reg.objects[object.0].module,
            None => reg.entry_module,
        };
        reg.set_module(module);
        let generics = object
            .map(|object| reg.object_scope(object))
            .unwrap_or_default();
        let self_ty = object.map(|object| reg.self_type(object));
        Checker {
            reg,
            module,
            kind,
            object,
            generics,
            bound: Vec::new(),
            self_ty,
            result,
            is_async: false,
            locals: Vec::new(),
            element_uses: Vec::new(),
            scopes: vec![HashMap::new()],
            loops: Vec::new(),
            index_receivers: Vec::new(),
            inherited_index_receiver: false,
            deferred: 0,
            catch_depth: 0,
            narrow_message: None,
            for_guard: None,
            outer: None,
            captures: Vec::new(),
            pending_captures: Vec::new(),
            shorthand_fields: Vec::new(),
            cap_external: false,
            barrier: None,
            open_try: false,
            once_locals: Vec::new(),
            body_scope: None,
            before: Vec::new(),
            statements: Vec::new(),
            group_names: Vec::new(),
            group_locals: Vec::new(),
            constant_values: HashMap::new(),
            matches: Vec::new(),
        }
    }

    /// A type written in the body, with the visible type parameters and what
    /// they stand for (#1294).
    pub(super) fn resolve_type(&mut self, ty: &ast::TypeExpr) -> Ty {
        let generics = self.generics.clone();
        let resolved = self.reg.resolve(ty, &generics).subst(&self.bound);
        if !self.bound.is_empty() {
            self.reg.note_equality_instance(&resolved, ty.span);
        }
        resolved
    }

    pub fn finish(mut self, owner: BodyOwner, params: Vec<LocalId>, mut block: Block, span: Span) -> Body {
        // A body that is one expression has no statement before which its groups would stand.
        block.stmts.splice(0..0, std::mem::take(&mut self.before));
        for local in &self.group_locals {
            self.locals[local.0].rebindable = true;
        }
        if self.is_async
            && let Some(cell) = self.reg.standard.cell
        {
            // A cell stays in synchronous code (#152): one error per async body.
            // A captured local has no place of its own here (#1499): its first use is shown.
            let local = self.locals.iter().find(|local| local.ty.holds_object(cell)).map(|local| local.span);
            let used = || super::thir::first_expr(&block, &|expr| expr.ty.as_ref().is_some_and(|ty| ty.holds_object(cell)));
            if let Some(at) = local.filter(|span| !span.is_empty()).or_else(used).or(local) {
                self.error(at, "A Cell cannot be used in an async action: a cell stays in synchronous code; share state between tasks with Atomic");
            }
        }
        if !self.generics.is_empty() {
            self.note_value_uses(&owner, &block);
        }
        let returns_value =
            self.result.is_some() && !matches!(self.kind, Kind::Successor | Kind::Ctor);
        let body = Body {
            owner,
            module: self.module,
            locals: self.locals,
            params,
            block,
            statements: self.statements,
            returns_value,
            is_async: self.is_async,
            span,
        };
        if self.kind != Kind::Closure {
            frame::check(self.reg, &body, self.self_ty.as_ref());
        }
        super::flow::check(self.reg, &body);
        body
    }

    /// The type parameters this body uses as values (#1295): a local, or any
    /// expression, whose type has one outside `Future<…>` and an action
    /// type's result. `void` cannot be inferred for them.
    fn note_value_uses(&mut self, owner: &BodyOwner, block: &Block) {
        let module = self.module;
        let place = match owner {
            BodyOwner::Method { object, method } => {
                let method = &self.reg.objects[object.0].methods[*method];
                format!("action \"{}\"", method.decl.map_or(method.name.as_str(), |decl| decl.name.text.as_str()))
            }
            BodyOwner::Ctor { .. } => "the constructor".to_string(),
            BodyOwner::Default { object, field } => {
                format!("the default of field \"{}\"", self.reg.objects[object.0].fields[*field].name)
            }
            BodyOwner::Destroy { .. } => "destroy".to_string(),
            BodyOwner::CapField { object, cap, field } => {
                let cap = &self.reg.objects[object.0].caps[*cap];
                format!("view field \"{}::{}\"", cap.name, cap.fields[*field].0)
            }
            BodyOwner::Closure => "an anonymous action".to_string(),
            BodyOwner::Entry | BodyOwner::Test(_) | BodyOwner::ParamDefault => "a body".to_string(),
        };
        let locals: Vec<(String, Ty)> = self
            .locals
            .iter()
            .filter(|local| !local.name.starts_with('$'))
            .map(|local| (local.name.clone(), local.ty.clone()))
            .collect();
        for (name, ty) in locals {
            self.reg.note_value_uses(&ty, false, &|reg| {
                format!("local \"{name}\" in {place} has type {}", reg.type_name_in(module, &ty))
            });
        }
        fn typed(expr: &Expr, types: &mut Vec<Ty>) {
            if let Some(ty) = &expr.ty {
                let mut found = Vec::new();
                ty.value_params(&mut found);
                if !found.is_empty() && !types.contains(ty) {
                    types.push(ty.clone());
                }
            }
            super::thir::each_child(expr, &mut |child| typed(child, types));
        }
        let mut types = Vec::new();
        super::thir::each_block_expr(block, &mut |expr| typed(expr, &mut types));
        for ty in types {
            self.reg.note_value_uses(&ty, false, &|reg| {
                format!("an expression in {place} has type {}", reg.type_name_in(module, &ty))
            });
        }
    }

    // ----- опора на std (#1336) -----

    /// A builtin form of this module rests on the standard declarations `ty` names (#1336): the role an
    /// operator or `for` goes through, a builtin's `Order` or `Cursor`. An import of one is then used, though
    /// the file never names it; declarations outside [`super::registry::Standard`] are not recorded.
    pub fn rely(&mut self, ty: &Ty) {
        let standard = self.reg.standard.declarations();
        let mut found = Vec::new();
        named_declarations(ty, &mut found);
        for decl in found.into_iter().filter(|decl| standard.contains(decl)) {
            self.reg.relied.insert((self.module, decl));
        }
    }

    // ----- ошибки -----

    pub fn error(&mut self, span: Span, message: impl Into<String>) {
        self.reg.set_module(self.module);
        self.reg.error(span, message);
    }

    pub fn warn(&mut self, span: Span, message: impl Into<String>) {
        self.reg.set_module(self.module);
        self.reg.warn(span, message);
    }

    /// The name of `ty` in this module's diagnostics (#338).
    pub fn type_name(&self, ty: &Ty) -> String {
        self.reg.type_name_in(self.module, ty)
    }

    // ----- конструкторы выражений -----

    pub fn typed(kind: ExprKind, ty: Ty, span: Span) -> Expr {
        Expr {
            kind,
            ty: Some(ty),
            diverges: false,
            span,
        }
    }

    pub fn unit(kind: ExprKind, span: Span) -> Expr {
        Expr {
            kind,
            ty: None,
            diverges: false,
            span,
        }
    }

    pub fn diverged(kind: ExprKind, span: Span) -> Expr {
        Expr {
            kind,
            ty: Some(Ty::Never),
            diverges: true,
            span,
        }
    }

    /// Значение в потребляющей позиции (receiver, `throw`, распаковка, …):
    /// обязательство `^C` гасится явным `Take`.
    pub fn consume(value: Expr) -> Expr {
        match &value.ty {
            Some(Ty::Successor(inner)) if !value.diverges => {
                let ty = (**inner).clone();
                let span = value.span;
                Self::typed(
                    ExprKind::Coerce {
                        coercion: Coercion::Take,
                        value: Box::new(value),
                    },
                    ty,
                    span,
                )
            }
            _ => value,
        }
    }

    /// Значение после уже сообщённой ошибки.
    pub fn poisoned(span: Span) -> Expr {
        Self::typed(ExprKind::Unreachable, Ty::Error, span)
    }

    /// A call that failed to type-check, which still consumes its checked arguments for the flow checks (#790):
    /// its error is the only one, with no must-use cascade for the obligations it was given.
    pub(super) fn poisoned_call(span: Span, values: Vec<Expr>) -> Expr {
        if values.is_empty() {
            return Self::poisoned(span);
        }
        let parts = values
            .into_iter()
            .map(|value| {
                let span = value.span;
                super::thir::ArrayPart::Value(Self::typed(
                    ExprKind::Coerce { coercion: Coercion::Take, value: Box::new(value) },
                    Ty::Error,
                    span,
                ))
            })
            .collect();
        Self::typed(ExprKind::Array(parts), Ty::Error, span)
    }

    /// Тип значения выражения (`Error` — нет значения после ошибки).
    pub fn ty_of(expr: &Expr) -> Ty {
        expr.ty.clone().unwrap_or(Ty::Error)
    }

    // ----- локальные -----

    pub fn rebindable(&self, ty: &Ty) -> bool {
        match ty.taken() {
            Ty::Object(object, _) => self.reg.objects[object.0]
                .methods
                .iter()
                .any(|method| method.successor),
            _ => false,
        }
    }

    fn new_local(&mut self, name: &ast::Name, ty: Ty, variadic: bool) -> LocalId {
        let rebindable = self.rebindable(&ty);
        self.locals.push(Local {
            name: name.text.clone(),
            ty,
            rebindable,
            variadic,
            cap_shorthand: false,
            span: name.span,
            module: self.module,
        });
        LocalId(self.locals.len() - 1)
    }

    pub fn declare_param(&mut self, name: &ast::Name, ty: Ty, variadic: bool) -> LocalId {
        let ty = match (variadic, ty) {
            (true, Ty::Array(element)) => Ty::Varargs(element),
            (_, ty) => ty,
        };
        self.declare(name, ty, variadic)
    }

    /// Новая привязка в текущей области.
    pub fn declare(&mut self, name: &ast::Name, mut ty: Ty, variadic: bool) -> LocalId {
        if ty.depth_up_to(crate::analysis::ty::MAX_TYPE_DEPTH) > crate::analysis::ty::MAX_TYPE_DEPTH {
            self.error(
                name.span,
                format!(
                    "Type of \"{}\" is nested deeper than {} levels",
                    name.text,
                    crate::analysis::ty::MAX_TYPE_DEPTH
                ),
            );
            ty = Ty::Error;
        }
        if self
            .scopes
            .last()
            .is_some_and(|scope| scope.contains_key(&name.text))
        {
            self.error(
                name.span,
                format!(
                    "Variable \"{}\" is already defined in this scope",
                    name.text
                ),
            );
        }
        let local = self.new_local(name, ty, variadic);
        self.scopes
            .last_mut()
            .expect("statements run inside a scope")
            .insert(name.text.clone(), local);
        local
    }

    pub fn constant_binding(&self, name: &str) -> Option<(Ty, keyed::Key)> {
        for scope in self.scopes[self.barrier.unwrap_or(0)..].iter().rev() {
            if let Some(local) = scope.get(name) { return self.constant_values.get(local).cloned(); }
        }
        if self.barrier.is_some() { return None; }
        self.outer.as_ref()?.constants.get(name).cloned()
    }

    /// Probe visibility without allocating a closure capture.
    pub fn has_local(&self, name: &str) -> bool {
        self.scopes[self.barrier.unwrap_or(0)..].iter().rev().any(|scope| scope.contains_key(name))
            || (self.barrier.is_none() && self.outer.as_ref().is_some_and(|outer|
                outer.visible.contains_key(name) || outer.inherited.contains_key(name)
                    || outer.constants.contains_key(name)))
    }

    /// Локальная по имени; во внешнем теле анонимного действия — захват.
    pub fn local(&mut self, name: &str) -> Option<LocalId> {
        let visible = self.barrier.unwrap_or(0);
        if let Some(local) = self.scopes[visible..]
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).copied())
        {
            return Some(local);
        }
        if self.barrier.is_some() {
            return None;
        }
        let outer = self.outer.as_ref()?;
        let (outer_local, ty) = match outer.visible.get(name) {
            Some((local, ty)) => (Some(*local), ty.clone()),
            None => (None, outer.inherited.get(name)?.clone()),
        };
        if let Some(outer_local) = outer_local
            && let Some((_, inner)) = self.captures.iter().find(|(outer, _)| *outer == outer_local)
        {
            return Some(*inner);
        }
        if outer_local.is_none()
            && let Some((index, _)) = self.pending_captures.iter().find(|(_, pending)| pending == name)
        {
            return Some(self.captures[*index].1);
        }
        let inner = self.new_local(
            &ast::Name {
                text: name.to_string(),
                span: Span::empty(0),
            },
            ty,
            false,
        );
        self.scopes[0].insert(name.to_string(), inner);
        if outer_local.is_none() {
            self.pending_captures.push((self.captures.len(), name.to_string()));
        }
        self.captures.push((outer_local.unwrap_or(PENDING_CAPTURE), inner));
        Some(inner)
    }

    pub fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    pub fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    /// What an anonymous action written here sees: the locals in scope, and
    /// the names of the outer bodies this body has not captured yet. Those
    /// are captured only when the nested action uses them
    /// ([`Self::resolve_captures`], #1077): a body captures exactly the
    /// names it (or an action inside it) uses, in the order of first use.
    /// Scopes below a barrier (a default value, #149) stay hidden.
    pub fn outer_view(&self) -> (HashMap<String, (LocalId, Ty)>, HashMap<String, Ty>) {
        let mut visible: HashMap<String, (LocalId, Ty)> = HashMap::new();
        for scope in &self.scopes[self.barrier.unwrap_or(0)..] {
            for (name, local) in scope {
                visible.insert(name.clone(), (*local, self.locals[local.0].ty.clone()));
            }
        }
        let mut inherited = HashMap::new();
        if self.barrier.is_none()
            && let Some(outer) = &self.outer
        {
            let names = outer.visible.iter().map(|(name, (_, ty))| (name, ty)).chain(outer.inherited.iter());
            for (name, ty) in names {
                if !visible.contains_key(name) {
                    inherited.insert(name.clone(), ty.clone());
                }
            }
        }
        (visible, inherited)
    }

    /// The nested action's captures of names this body had not captured:
    /// capture each here now, in the nested action's order, and point the
    /// nested capture at the new local.
    pub fn resolve_captures(&mut self, captures: &mut [(LocalId, LocalId)], pending: Vec<(usize, String)>) {
        for (index, name) in pending {
            let local = self
                .local(&name)
                .expect("a pending capture names a local the enclosing body can see");
            captures[index].0 = local;
        }
    }

    // ----- границы типов -----

    /// Значение в позиции с ожидаемым типом: явная граница (§12.1, §6.2).
    pub fn coerce(&mut self, value: Expr, expected: &Ty, span: Span, what: &str) -> Expr {
        let Some(actual) = value.ty.clone() else {
            if value.diverges {
                return value;
            }
            self.error(span, "Expression does not produce a value");
            return Self::poisoned(span);
        };
        match self.try_coerce(value, expected, what) {
            Ok(value) => value,
            Err(value) => {
                self.mismatch(&actual, expected, span, what);
                Self::poisoned_call(span, vec![*value])
            }
        }
    }

    /// Граница без сообщения: `Err` — значение не пересекает границу.
    pub fn try_coerce(
        &mut self,
        value: Expr,
        expected: &Ty,
        what: &str,
    ) -> Result<Expr, Box<Expr>> {
        let Some(actual) = value.ty.clone() else {
            return if value.diverges {
                Ok(value)
            } else {
                Err(Box::new(value))
            };
        };
        if value.diverges || actual.is_error() || expected.is_error() || actual == *expected {
            return Ok(value);
        }
        if self.reg.standard.cell.is_some_and(|cell| actual.holds_object(cell))
            && matches!(expected.taken(), Ty::Any | Ty::Role(..))
        {
            self.error(value.span, "A Cell cannot be hidden in any or a role: a cell stays in synchronous code; share state between tasks with Atomic");
            return Ok(Self::poisoned_call(value.span, vec![value]));
        }
        let wrap = |coercion: Coercion, value: Expr, ty: Ty| {
            let span = value.span;
            Self::typed(
                ExprKind::Coerce {
                    coercion,
                    value: Box::new(value),
                },
                ty,
                span,
            )
        };
        if actual.taken() == *expected {
            return Ok(wrap(Coercion::Take, value, expected.clone()));
        }
        // #790: a successor Future handed on where its plain Future is expected (one way, same result type).
        if actual.future_handoff(expected).is_some() {
            return Ok(wrap(Coercion::Handoff, value, expected.clone()));
        }
        let taken = actual.taken();
        // An untagged `[]`/`[:]`, at any depth, takes the collection type (#297).
        let retaggable = matches!((&taken, expected), (Ty::Array(_), Ty::Array(_)) | (Ty::Map(..), Ty::Map(..)))
            && taken.fits_untagged(expected);
        let convertible = retaggable
            || match expected {
                Ty::Role(..) => match taken {
                    Ty::Role(..) => self.narrowing(&taken, expected, what).is_some(),
                    _ => self.reg.assignable(&taken, expected),
                },
                Ty::Any => self.reg.assignable(&taken, &Ty::Any),
                Ty::Successor(target) => {
                    actual.is_successor() && self.reg.assignable(&taken, target)
                }
                _ => false,
            };
        if !convertible {
            return Err(Box::new(value));
        }
        if let Ty::Successor(_) = expected {
            return Ok(wrap(Coercion::RoleWrap, value, expected.clone()));
        }
        let value = if actual.is_successor() {
            wrap(Coercion::Take, value, taken.clone())
        } else {
            value
        };
        if retaggable {
            return Ok(wrap(Coercion::Retag, value, expected.clone()));
        }
        Ok(match expected {
            Ty::Role(..) => match taken {
                Ty::Role(..) => {
                    let message = self
                        .narrowing(&taken, expected, what)
                        .expect("checked as convertible");
                    wrap(Coercion::RoleNarrow { message }, value, expected.clone())
                }
                _ => wrap(Coercion::RoleWrap, value, expected.clone()),
            },
            _ => wrap(Coercion::Box, value, Ty::Any),
        })
    }

    /// Пустой нетипизированный литерал одной стороны получает тип
    /// типизированной коллекции другой стороны той же формы.
    pub fn retag_operands(&mut self, lhs: Expr, rhs: Expr) -> (Expr, Expr) {
        let (left, right) = (Self::ty_of(&lhs).taken(), Self::ty_of(&rhs).taken());
        let retag =
            |this: &mut Self, value: Expr, target: &Ty| match this.try_coerce(value, target, "") {
                Ok(value) => value,
                Err(value) => *value,
            };
        // Both sides meet at the type each fits by retagging (#297):
        // `[[1]] == [[]]` compares two @@int.
        match left.unify_untagged(&right) {
            Some(joined) if joined != left || joined != right => {
                let lhs = if left == joined { lhs } else { retag(self, lhs, &joined) };
                let rhs = if right == joined { rhs } else { retag(self, rhs, &joined) };
                (lhs, rhs)
            }
            _ => (lhs, rhs),
        }
    }

    /// Роль → роль сужением (§12.1): текст ошибки проверки во время исполнения.
    fn narrowing(&self, source: &Ty, target: &Ty, what: &str) -> Option<String> {
        self.reg.narrows(source, target).then(|| {
            self.narrow_message.clone().unwrap_or_else(|| {
                format!(
                    "{what} must be {}, got {}",
                    self.type_name(target),
                    self.type_name(source)
                )
            })
        })
    }

    pub fn mismatch(&mut self, actual: &Ty, expected: &Ty, span: Span, what: &str) {
        if actual.is_error() || expected.is_error() {
            return;
        }
        let message = format!(
            "{what} must be {}, got {}",
            self.type_name(expected),
            self.type_name(actual)
        );
        if let Some((hint, mended)) = self.text_wanted(span, expected) {
            self.reg.set_module(self.module);
            self.reg.error_fixed(span, format!("{message}. {hint}"), span, mended);
            return;
        }
        self.error(span, message);
    }

    /// Точный тип без границ (условия, индексы, операнды builtins).
    pub fn expect(&mut self, value: &Expr, expected: &Ty, span: Span, what: &str) -> bool {
        match &value.ty {
            Some(actual) if actual.taken() == *expected => true,
            Some(actual) if actual.is_error() || value.diverges => false,
            Some(actual) => {
                let actual = actual.clone();
                self.mismatch(&actual, expected, span, what);
                false
            }
            None if value.diverges => false,
            None => {
                self.error(span, "Expression does not produce a value");
                false
            }
        }
    }

    // ----- слияние ветвей -----

    /// Тип значения ветвей `if`/`match`/`try`/индекса с fallback: ветви,
    /// ушедшие из потока, не участвуют; `[]`/`[:]` получают тип типизированной
    /// ветви той же коллекции.
    pub fn join(&mut self, arms: &[&Expr], want: bool, span: Span) -> (Option<Ty>, bool) {
        let live: Vec<&&Expr> = arms.iter().filter(|arm| !arm.diverges).collect();
        if live.is_empty() {
            return (Some(Ty::Never), true);
        }
        if !want || live.iter().any(|arm| arm.ty.is_none()) {
            return (None, false);
        }
        let types: Vec<Ty> = live.iter().map(|arm| Self::ty_of(arm)).collect();
        if types.iter().any(Ty::is_error) {
            return (Some(Ty::Error), false);
        }
        // Collection branches meet at the type each fits by retagging (#297);
        // lowering retags the arms.
        if let Some(joined) = Ty::unify_all(&types) {
            return (Some(joined), false);
        }
        // No common type: name the first branch that does not meet the ones
        // before it, not the first branch alone — `[[]]` fits both `[[1]]` and
        // `[["x"]]`, which still conflict with each other (#982).
        let (joined, other) = expr::conflict(&types);
        let message = format!(
            "Branches produce different types: {} and {}",
            self.type_name(&joined),
            self.type_name(&other)
        );
        self.error(span, message);
        (Some(Ty::Error), false)
    }

    // ----- тела и блоки -----

    /// Тело действия: значение последнего оператора — результат.
    pub fn body(&mut self, block: &ast::Block, name: &str) -> Block {
        let result = self.result.clone();
        let want = result.is_some();
        self.body_scope = Some(self.scopes.len() + 1);
        let out = self.block(block, want, Expected::required(result.as_ref()));
        let tail_span = block.stmts.last().map_or(block.span, |stmt| stmt.span);
        let mut thir = self.block_of(out.clone());
        match (&out.ty, &result) {
            _ if out.diverges => {}
            (Some(_), Some(ty)) => {
                // Результат — граница типа действия: последний оператор приводится.
                if let Some(last) = thir.stmts.pop() {
                    let value = match last.kind {
                        StmtKind::Expr(value) => value,
                        StmtKind::Let { local, value, once } => {
                            // `let` последним: значение — значение привязки.
                            thir.stmts.push(Stmt {
                                kind: StmtKind::Let { local, value, once },
                                span: last.span,
                            });
                            let ty = self.locals[local.0].ty.clone();
                            Self::typed(ExprKind::Local(local), ty, last.span)
                        }
                        other => {
                            thir.stmts.push(Stmt {
                                kind: other,
                                span: last.span,
                            });
                            return thir;
                        }
                    };
                    let value = self.coerce(value, ty, tail_span, "Action result");
                    thir.stmts.push(Stmt {
                        kind: StmtKind::Expr(value),
                        span: last.span,
                    });
                }
            }
            (None, Some(ty)) => match self.missing_cases(&out) {
                // A last `match` that leaves enum cases out names them (#291).
                Some((span, message)) => self.error(span, message),
                // One over a value in error has already said why.
                None if Self::tail_match(&out).is_some_and(|(matched, _)| Self::ty_of(&matched.subject).is_error()) => {}
                None => {
                    let message = format!(
                        "Action \"{name}\" must produce a return value of type {}.",
                        self.type_name(ty)
                    );
                    self.error(block.span, message);
                }
            },
            (_, None) => {}
        }
        thir
    }

    /// Последнее значение тела successor отбрасывается; значение типа результата
    /// выглядит как замена successor — та же ошибка, что у `return value;`.
    fn replacement_tail(&mut self, out: &Expr, block: &ast::Block) {
        let (Some(Ty::Successor(target)), Some(actual)) = (&self.result, &out.ty) else {
            return;
        };
        if out.diverges || actual.is_error() || actual.is_successor() {
            return;
        }
        if self.reg.assignable(actual, target) {
            let span = block.stmts.last().map_or(block.span, |stmt| stmt.span);
            self.error(
                span,
                "A successor action cannot return a replacement value; its final expression would be discarded",
            );
        }
    }

    /// Блок как выражение; `expected` — тип, которого ждут от значения.
    pub fn block(&mut self, block: &ast::Block, want: bool, expected: Expected<'_>) -> Expr {
        self.push_scope();
        let out = self.stmts(&block.stmts, want, expected, block.span);
        self.pop_scope();
        out
    }

    /// THIR-блок из результата [`Checker::block`].
    pub fn block_of(&self, expr: Expr) -> Block {
        match expr.kind {
            ExprKind::Block(block) => block,
            _ => Block {
                stmts: vec![Stmt {
                    span: expr.span,
                    kind: StmtKind::Expr(expr),
                }],
                span: Span::empty(0),
            },
        }
    }

    fn stmts(
        &mut self,
        stmts: &[ast::Stmt],
        want: bool,
        expected: Expected<'_>,
        span: Span,
    ) -> Expr {
        let mut out: Vec<Stmt> = Vec::new();
        let mut ty = None;
        let mut diverged = false;
        let enclosing = std::mem::take(&mut self.before);
        for (index, stmt) in stmts.iter().enumerate() {
            let last = index + 1 == stmts.len();
            let (mut checked, mut value) =
                self.stmt(stmt, want && last, if last { expected } else { Expected::Free });
            // Ожидаемый тип блока — граница его последнего значения: ветви
            // `if`/`match`/`try` приводятся к нему каждая (§6.5). Под
            // подсказкой значение сохраняет свой тип (#1553).
            if let (true, Expected::Required(target), Some(actual)) = (want && last, expected, value.ty.clone())
                && !value.diverges && actual != *target && !actual.is_error()
                    && let StmtKind::Expr(expr) = checked.kind {
                        checked.kind = match self.try_coerce(expr, target, "Value") {
                            Ok(coerced) => {
                                value.ty = Some(target.clone());
                                StmtKind::Expr(coerced)
                            }
                            Err(original) => StmtKind::Expr(*original),
                        };
                    }
            if !diverged {
                if value.diverges {
                    diverged = true;
                } else if last {
                    ty = value.ty;
                }
            }
            self.statements.push((self.before.first().unwrap_or(&checked).span, stmt.span));
            out.append(&mut self.before);
            out.push(checked);
        }
        self.before = enclosing;
        Expr {
            kind: ExprKind::Block(Block { stmts: out, span }),
            ty: if diverged { Some(Ty::Never) } else { ty },
            diverges: diverged,
            span,
        }
    }
}

/// Every object, role and enum `ty` names, its arguments included (#1336).
fn named_declarations(ty: &Ty, found: &mut Vec<super::registry::TypeRef>) {
    use super::registry::TypeRef;
    match ty {
        Ty::Object(id, args) | Ty::Cap(id, args, _) => {
            found.push(TypeRef::Object(*id));
            args.iter().for_each(|arg| named_declarations(arg, found));
        }
        Ty::Role(id, args) => {
            found.push(TypeRef::Role(*id));
            args.iter().for_each(|arg| named_declarations(arg, found));
        }
        Ty::Enum(id) => found.push(TypeRef::Enum(*id)),
        Ty::Variant(id, args) => {
            found.push(TypeRef::Enum(*id));
            args.iter().for_each(|arg| named_declarations(arg, found));
        }
        Ty::Array(inner) | Ty::Successor(inner) | Ty::Varargs(inner) => named_declarations(inner, found),
        Ty::Map(key, value) => {
            named_declarations(key, found);
            named_declarations(value, found);
        }
        Ty::Future(Some(inner)) => named_declarations(inner, found),
        _ => {}
    }
}
