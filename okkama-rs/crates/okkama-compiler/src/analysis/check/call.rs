//! Вызовы: конструкторы, actions объектов и ролей, natives, action-значения,
//! доступ к членам, проекции и анонимные действия.
//!
//! Аргументы вычисляются один раз, слева направо. Если имя и форма вызова
//! однозначно определяют сигнатуру, её типы параметров — ожидаемые типы
//! аргументов (вывод generic-конструирования, тег `[]`); иначе аргументы
//! проверяются сами по себе, а перегрузка выбирается по ним (§11.8).

use std::collections::{HashMap, HashSet};

use super::expected::Expected;
use super::stmt::strip_grouping;
use super::{Checker, Kind, Outer};
use crate::analysis::SemanticError;
use crate::analysis::registry::{CtorShape, TypeRef};
use crate::analysis::thir::{BodyOwner, Callee, CastTarget, Expr, ExprKind};
use crate::analysis::ty::{ActionTy, ObjectId, ParamId, RoleId, Ty};
use crate::source::Span;
use crate::syntax::ast;

/// Проверенный аргумент вызова.
#[derive(Clone, Debug)]
pub(super) struct Arg {
    pub name: Option<String>,
    pub value: Expr,
    pub span: Span,
}

/// Проверенные аргументы: значения и финальная распаковка `xs...`.
#[derive(Clone, Debug, Default)]
pub(super) struct CallArgs {
    pub values: Vec<Arg>,
    pub spread: Option<(Expr, Span)>,
    pub diverges: bool,
}

impl CallArgs {
    /// The checked argument values, the spread last.
    pub(super) fn into_values(self) -> Vec<Expr> {
        self.values.into_iter().map(|arg| arg.value).chain(self.spread.map(|(value, _)| value)).collect()
    }
}

/// Сигнатура для выбора перегрузки (типы уже подставлены).
#[derive(Clone, Debug)]
pub(super) struct Shape {
    pub params: Vec<(String, Ty)>,
    /// Последний параметр — variadic-хвост (`@T`).
    pub variadic: bool,
    /// Where each parameter's default value is declared (#149); empty when
    /// no parameter has one.
    pub defaults: Vec<Option<DefaultRef>>,
}

/// A call's arguments in parameter order, as `ExprKind::Call` holds them.
#[derive(Default)]
pub(super) struct Arranged {
    pub args: Vec<Expr>,
    /// The order they run in, when it is not parameter order (#1434).
    pub order: Option<Box<[usize]>>,
    /// Those that are expanded default values (#1642).
    pub defaulted: Box<[usize]>,
}

/// A parameter's default value: the action or constructor declaring it.
#[derive(Clone, Debug)]
pub(super) struct DefaultRef {
    pub object: ObjectId,
    pub ctor: bool,
    pub member: usize,
    pub param: usize,
    /// The declaring object's type parameters and what they stand for at
    /// this call: a default may name them (`c is Maybe<T> = Maybe<T>.none`,
    /// #1294).
    pub env: Vec<(ParamId, Ty)>,
}

/// #1805: bind a call against one candidate before testing its types.
/// Slot i holds the source position of parameter i, or None for a default.
/// Reporting failure by argument index keeps speculative candidates silent.
fn bindings<'a>(
    params: &[(String, Ty)],
    names: impl Iterator<Item = Option<&'a str>>,
    has_default: impl Fn(usize) -> bool,
) -> Result<Vec<Option<usize>>, BindError> {
    let mut slots = vec![None; params.len()];
    for (position, name) in names.enumerate() {
        let index = match name {
            None if position < slots.len() => position,
            None => return Err(BindError::Extra(position)),
            Some(name) => params.iter().position(|(param, _)| param == name)
                .ok_or(BindError::Unknown(position))?,
        };
        if slots[index].replace(position).is_some() {
            return Err(BindError::Duplicate(position));
        }
    }
    for (index, slot) in slots.iter().enumerate() {
        if slot.is_none() && !has_default(index) {
            return Err(BindError::Missing(index));
        }
    }
    Ok(slots)
}

enum BindError {
    Extra(usize),
    Unknown(usize),
    Duplicate(usize),
    Missing(usize),
}

fn mixed_arguments(args: &[ast::Argument]) -> bool {
    args.first().is_some_and(|arg| arg.name.is_none()) && args.iter().any(|arg| arg.name.is_some())
}

impl Shape {
    fn bind(&self, args: &[ast::Argument]) -> Result<Vec<Option<usize>>, BindError> {
        bindings(
            &self.params,
            args.iter().map(|arg| arg.name.as_ref().map(|name| name.text.as_str())),
            |index| self.has_default(index),
        )
    }

    fn has_default(&self, param: usize) -> bool {
        self.defaults.get(param).is_some_and(Option::is_some)
    }

    /// Whether the argument at `index` is an item of the variadic tail.
    fn in_tail(&self, index: usize, name: Option<&str>) -> bool {
        name.is_none() && self.variadic && index + 1 >= self.params.len()
    }
}

impl CallArgs {
    pub(super) fn slots(
        &self,
        params: &[(String, Ty)],
        has_default: impl Fn(usize) -> bool,
    ) -> Option<Vec<Option<usize>>> {
        bindings(params, self.values.iter().map(|arg| arg.name.as_deref()), has_default).ok()
    }

    pub fn named(&self) -> bool {
        self.values.iter().any(|arg| arg.name.is_some())
    }

    pub fn names(&self) -> HashSet<String> {
        self.values
            .iter()
            .filter_map(|arg| arg.name.clone())
            .collect()
    }
}

impl Checker<'_, '_> {
    // ----- аргументы -----

    /// Validate a mixed list only if every eligible candidate refuses the
    /// binding. Parameter names and positional collisions are candidate-local.
    fn mixed_binding_error<'a>(
        args: &[ast::Argument],
        shapes: impl Iterator<Item = &'a Shape>,
        span: Span,
    ) -> Option<(Span, String)> {
        if !mixed_arguments(args) {
            return None;
        }
        let mut failure = None;
        let mut furthest = 0;
        for shape in shapes.filter(|shape| !shape.variadic) {
            let error = shape.bind(args).err()?;
            let position = match error {
                BindError::Extra(i) | BindError::Unknown(i) | BindError::Duplicate(i) => i,
                BindError::Missing(_) => args.len(),
            };
            if position >= furthest {
                failure = Some((shape, error));
                furthest = position;
            }
        }
        let (shape, error) = failure?;
        Some(match error {
            BindError::Missing(i) => (span, format!("Missing argument \"{}\"", shape.params[i].0)),
            BindError::Extra(i) => (args[i].span, "Extra positional argument".into()),
            BindError::Unknown(i) => {
                let name = args[i].name.as_ref()?;
                (name.span, format!("Unknown argument \"{}\"", name.text))
            }
            BindError::Duplicate(i) => {
                let name = args[i].name.as_ref()?;
                (name.span, format!("Duplicate argument \"{}\"", name.text))
            }
        })
    }

    fn mixed_type_span(&self, call: &CallArgs, shapes: &[Shape], span: Span) -> Span {
        if !call.named() || call.values[0].name.is_some() {
            return span;
        }
        let mut positions = shapes.iter().filter(|shape| !shape.variadic).filter_map(|shape| {
            let slots = call.slots(&shape.params, |i| shape.has_default(i))?;
            slots.into_iter().enumerate().filter_map(|(i, position)| {
                let arg = position?;
                let ty = Self::ty_of(&call.values[arg].value).taken();
                (!self.reg.assignable(&ty, &shape.params[i].1)).then_some(arg)
            }).min()
        });
        match positions.next() {
            Some(index) if positions.all(|other| other == index) => call.values[index].span,
            _ => span,
        }
    }

    /// Аргументы слева направо; `expected` — типы параметров, если сигнатура
    /// уже известна. Распаковка допустима только последней.
    pub(super) fn call_arguments(
        &mut self,
        args: &[ast::Argument],
        expected: Option<&Shape>,
    ) -> CallArgs {
        let mut call = CallArgs::default();
        let mut seen: HashSet<String> = HashSet::new();
        for (index, arg) in args.iter().enumerate() {
            if let Some(name) = &arg.name
                && !seen.insert(name.text.clone()) {
                    self.error(name.span, format!("Duplicate argument \"{}\"", name.text));
                }
            if let ast::ExprKind::Unpack { operand, .. } = &strip_grouping(&arg.value).kind {
                if index + 1 != args.len() || arg.name.is_some() {
                    self.error(
                        arg.value.span,
                        "Unpack is allowed only as the final positional argument of a variadic call",
                    );
                }
                let value = self.unpacked(operand, arg.value.span);
                call.diverges |= value.diverges;
                call.spread = Some((value, arg.value.span));
                continue;
            }
            let name = arg.name.as_ref().map(|name| name.text.as_str());
            let param = expected.and_then(|shape| param_hint(shape, index, name));
            // A `...string` tail converts the finished value through its
            // `string()`, so it does not type the computation (#1553).
            let converts = param == Some(Ty::Str) && expected.is_some_and(|shape| shape.in_tail(index, name));
            let boundary = match &param {
                Some(ty) if converts => Expected::Hint(ty),
                param => Expected::required(param.as_ref()),
            };
            let value = self.value(&arg.value, boundary);
            call.diverges |= value.diverges;
            call.values.push(Arg {
                name: arg.name.as_ref().map(|name| name.text.clone()),
                value,
                span: arg.value.span,
            });
        }
        call
    }

    /// Операнд `xs...`: массив или variadic-привязка; результат — новый массив.
    pub(super) fn unpacked(&mut self, operand: &ast::Expr, span: Span) -> Expr {
        // #1602: the cases of an enum spread only inside an array literal.
        if let Some(id) = self.enum_receiver(operand) {
            let name = self.reg.enums[id.0].name.clone();
            self.error(
                operand.span,
                format!("The cases of an enum spread only inside an array literal: [{name}...]"),
            );
            return Self::poisoned(span);
        }
        let value = match &strip_grouping(operand).kind {
            ast::ExprKind::Name(name) => match self.local(&name.text) {
                Some(local) if self.locals[local.0].variadic => {
                    let ty = self.locals[local.0].ty.clone();
                    Self::typed(ExprKind::Local(local), ty, operand.span)
                }
                _ => self.value(operand, Expected::Free),
            },
            _ => self.value(operand, Expected::Free),
        };
        let element = match Self::ty_of(&value).taken() {
            Ty::Array(element) | Ty::Varargs(element) => *element,
            Ty::Error => Ty::Error,
            _ => {
                self.error(
                    operand.span,
                    "Only arrays and variadic bindings can be unpacked with `...`",
                );
                Ty::Error
            }
        };
        let diverges = value.diverges;
        let mut out = Self::typed(
            ExprKind::Unpack(Box::new(Self::consume(value))),
            Ty::array(element),
            span,
        );
        out.diverges = diverges;
        out
    }

    /// Why `start` on a FutureGroup or its role refuses a void future
    /// (#1295): a group's children share one value type, and a group of
    /// void futures cannot be written.
    fn void_children(&self, module: usize, owner: &str, action: &str, call: &CallArgs) -> &'static str {
        let void = call.values.iter().any(|arg| Self::ty_of(&arg.value).taken() == Ty::Future(None));
        let group = matches!(owner, "FutureGroup" | "Supervising") && self.reg.modules[module].name == "async/scope";
        if void && group && action == "start" {
            "\nFutureGroup and FutureScope do not supervise void futures: their children share one value type (#1295); give the action a result, or bound it alone with Within or Before"
        } else {
            ""
        }
    }

    /// The argument types of a call for a message, the spread last as
    /// `@T...`: it is often the argument that did not fit (#959).
    pub(super) fn type_list(&self, call: &CallArgs) -> String {
        call.values
            .iter()
            .map(|arg| {
                let ty = self.type_name(&Self::ty_of(&arg.value).taken());
                match &arg.name {
                    Some(name) => format!("{name}: {ty}"),
                    None => ty,
                }
            })
            .chain(call.spread.iter().map(|(array, _)| {
                format!("{}...", self.type_name(&Self::ty_of(array).taken()))
            }))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The default value of a parameter a call leaves out (#149): its
    /// declared expression, checked here — so it is evaluated at each such
    /// call — but in the declaring module, with no local of the caller and
    /// no `self` visible. Errors in it are reported once, at the declaration.
    pub(super) fn param_default(&mut self, mut default: DefaultRef, ty: &Ty, span: Span) -> Expr {
        let info = &self.reg.objects[default.object.0];
        let module = info.module;
        let expr = if default.ctor {
            match &info.ctors[default.member].shape {
                CtorShape::Full { defaults, .. } => defaults.get(default.param).copied().flatten(),
                CtorShape::Shorthand { .. } => None,
            }
        } else {
            info.methods[default.member].decl.and_then(|decl| decl.params.get(default.param)?.default.as_ref())
        };
        let Some(expr) = expr else {
            return Self::poisoned(span);
        };
        let identity = (default.object, default.ctor, default.member, default.param);
        if self.reg.active_defaults.contains(&identity) {
            self.reg.error(expr.span, "Cyclic parameter default value");
            return Self::poisoned(span);
        }
        self.reg.active_defaults.push(identity);
        let reported = self.reg.errors.len();
        let saved_module = self.module;
        let saved_barrier = self.barrier.replace(self.scopes.len());
        let saved_object = self.object.take();
        let saved_self = self.self_ty.take();
        let saved_outer = self.outer.take();
        // The declaring object's type parameters are visible and stand for
        // this call's type arguments (#1294).
        let scope = self.reg.object_scope(default.object);
        let saved_generics = std::mem::replace(&mut self.generics, scope);
        let saved_bound = std::mem::replace(&mut self.bound, std::mem::take(&mut default.env));
        let saved_kind = std::mem::replace(&mut self.kind, Kind::Default);
        self.module = module;
        self.reg.set_module(module);
        self.push_scope();
        let value = self.value(expr, Expected::Required(ty));
        let value = self.coerce(value, ty, expr.span, "Default value");
        self.pop_scope();
        self.kind = saved_kind;
        self.bound = saved_bound;
        self.generics = saved_generics;
        self.outer = saved_outer;
        self.self_ty = saved_self;
        self.object = saved_object;
        self.barrier = saved_barrier;
        self.module = saved_module;
        self.reg.set_module(saved_module);
        self.reg.active_defaults.pop();
        let failed = self.reg.errors.drain(reported..).next();
        // A default that checks where it is declared may still fail at a
        // call (its value needs what the caller lacks: an async action to own
        // an async destroy). Such a call is an error, said at the call, so no
        // error type reaches lowering; it waits until the bodies are checked
        // and is said only if nothing else was, since the declaration or the
        // call's types report their own errors (#1294).
        if let Some(failed) = failed {
            if failed.message == "Cyclic parameter default value" {
                self.reg.errors.push(failed);
                return Self::poisoned(span);
            }
            let name = self.param_name(&default);
            self.reg.default_failures.push(SemanticError::invalid(
                self.module,
                span,
                format!("The default value of parameter \"{name}\" cannot be used in this call: {}", failed.message),
            ));
            return Self::poisoned(span);
        }
        value
    }

    /// The name of the parameter a default belongs to.
    fn param_name(&self, default: &DefaultRef) -> String {
        let info = &self.reg.objects[default.object.0];
        let params = if default.ctor {
            match &info.ctors[default.member].shape {
                CtorShape::Full { params, .. } => params.as_slice(),
                CtorShape::Shorthand { .. } => &[],
            }
        } else {
            info.methods[default.member].params.as_slice()
        };
        params.get(default.param).map_or_else(String::new, |(name, _)| name.clone())
    }

    /// Специфичность аргумента для параметра: точный тип > роль > `any`.
    fn rank(&self, actual: &Ty, param: &Ty) -> u8 {
        if actual.taken() == *param {
            3
        } else if mentions_any(param) {
            0
        } else if matches!(param, Ty::Role(..)) {
            1
        } else {
            2
        }
    }

    /// Подходит ли вызов сигнатуре; `Some(ranks)` — специфичность по позициям.
    pub(super) fn fits(&self, call: &CallArgs, shape: &Shape) -> Option<Vec<u8>> {
        self.fits_with(call, shape, false)
    }

    /// Whether a value of `ty` turns into text through its own `string()`
    /// when it reaches a `...string` tail (§18.4): scalars, and objects and
    /// roles whose `string()` answers a string.
    pub(super) fn textual(&self, ty: &Ty) -> bool {
        match ty.taken() {
            Ty::Str | Ty::Error | Ty::Never | Ty::Any => false,
            Ty::Object(object, _) => self.reg.objects[object.0]
                .methods
                .iter()
                .any(|method| !method.hidden && method.converts_to_text()),
            Ty::Role(role, _) => self.reg.roles[role.0]
                .methods
                .iter()
                .any(|method| method.converts_to_text()),
            Ty::Param(param) => match self.reg.params[param.0].bound.clone() {
                Some(bound @ Ty::Role(..)) => self.textual(&bound),
                _ => false,
            },
            other => self.builtin_text(&other),
        }
    }

    /// `value.string()` for a value a `...string` tail converts (§18.4).
    pub(super) fn text_of(&mut self, value: Expr, span: Span) -> Expr {
        let name = ast::Name { text: "string".to_string(), span };
        match Self::ty_of(&value).taken() {
            Ty::Object(object, type_args) => self.object_method(value, object, type_args, &name, &[], false, span),
            Ty::Role(role, role_args) => self.role_method(value, role, role_args, &name, &[], span),
            Ty::Param(param) => match self.reg.params[param.0].bound.clone() {
                Some(Ty::Role(role, role_args)) => self.role_method(value, role, role_args, &name, &[], span),
                _ => value,
            },
            _ => self.builtin_call(value, &name, &[], span),
        }
    }

    /// `fits`, and with `convert` a `...string` tail also takes values that
    /// turn into text (§18.4). Callers try without it first, so a signature
    /// that fits as written always wins over one that needs a conversion.
    pub(super) fn fits_with(&self, call: &CallArgs, shape: &Shape, convert: bool) -> Option<Vec<u8>> {
        let accepts = |actual: &Ty, param: &Ty| self.reg.assignable(&actual.taken(), param);
        let named = call.named();
        if !shape.variadic {
            // Trailing parameters with default values may be left out (#149).
            if call.spread.is_some()
                || call.values.len() > shape.params.len()
                || (call.values.len()..shape.params.len()).any(|index| !named && !shape.has_default(index))
            {
                return None;
            }
            let slots = if named {
                Some(call.slots(&shape.params, |index| shape.has_default(index))?)
            } else {
                None
            };
            // In a mixed call the same argument can occupy different slots
            // across candidates. Compare those ranks by source argument.
            let mixed = named && call.values[0].name.is_none();
            let mut ranks = if mixed { vec![0; call.values.len()] } else { Vec::new() };
            for (index, (_, param)) in shape.params.iter().enumerate() {
                let source = match &slots {
                    Some(slots) => slots[index],
                    None => (index < call.values.len()).then_some(index),
                };
                let Some(position) = source else {
                    if !shape.has_default(index) {
                        return None;
                    }
                    // A left-out parameter does not make a candidate more specific.
                    if !mixed {
                        ranks.push(3);
                    }
                    continue;
                };
                let actual = Self::ty_of(&call.values[position].value);
                if !accepts(&actual, param) {
                    return None;
                }
                if mixed {
                    ranks[position] = self.rank(&actual, param);
                } else {
                    ranks.push(self.rank(&actual, param));
                }
            }
            return Some(ranks);
        }
        let (fixed, tail) = shape.params.split_at(shape.params.len() - 1);
        let Ty::Array(element) = &tail[0].1 else {
            return None;
        };
        if named || call.values.len() < fixed.len() {
            return None;
        }
        let mut ranks = Vec::new();
        for ((_, param), arg) in fixed.iter().zip(&call.values) {
            let actual = Self::ty_of(&arg.value);
            if !accepts(&actual, param) {
                return None;
            }
            ranks.push(self.rank(&actual, param));
        }
        for arg in &call.values[fixed.len()..] {
            let actual = Self::ty_of(&arg.value);
            if accepts(&actual, element) {
                ranks.push(self.rank(&actual, element));
            } else if convert && **element == Ty::Str && self.textual(&actual) {
                ranks.push(0);
            } else {
                return None;
            }
        }
        if let Some((array, _)) = &call.spread {
            match Self::ty_of(array).taken() {
                Ty::Array(item) if *item == **element || *item == Ty::Never || item.is_error() => {}
                Ty::Error => {}
                _ => return None,
            }
        }
        Some(ranks)
    }

    /// Единственный самый специфичный кандидат (§11.8): `Ok(index)`,
    /// `Err(true)` — неоднозначно, `Err(false)` — никто не подходит.
    pub(super) fn select_overload(&self, call: &CallArgs, shapes: &[Shape]) -> Result<usize, bool> {
        Self::most_specific(self.fitting_overloads(call, shapes))
    }

    /// Кандидаты, поделившие первое место неоднозначного вызова: ни один
    /// другой подходящий не специфичнее их (#273). Только для сообщения.
    pub(super) fn tied(fitting: &[(usize, Vec<u8>)]) -> Vec<usize> {
        let dominates = |a: &[u8], b: &[u8]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x >= y) && a.iter().zip(b).any(|(x, y)| x > y)
        };
        fitting
            .iter()
            .filter(|(index, ranks)| {
                !fitting.iter().any(|(other, other_ranks)| other != index && dominates(other_ranks, ranks))
            })
            .map(|(index, _)| *index)
            .collect()
    }

    /// Подходящие сигнатуры вызова с рангами, как их выбирает `select_overload`.
    fn fitting_overloads(&self, call: &CallArgs, shapes: &[Shape]) -> Vec<(usize, Vec<u8>)> {
        let fitting_with = |convert: bool| -> Vec<(usize, Vec<u8>)> {
            shapes
                .iter()
                .enumerate()
                .filter_map(|(index, shape)| self.fits_with(call, shape, convert).map(|ranks| (index, ranks)))
                .collect()
        };
        // A conversion to text is the last resort (§18.4).
        let mut fitting = fitting_with(false);
        if fitting.is_empty() {
            fitting = fitting_with(true);
        }
        let fitting = Self::fixed_first(fitting, |index| shapes[index].variadic);
        Self::no_defaults_first(fitting, |index| {
            !shapes[index].variadic && shapes[index].params.len() > call.values.len()
        })
    }

    /// A candidate that takes the call's arguments without filling defaults beats one that needs
    /// its trailing defaults (#993, decided 2026-11-22): `f(a)` is chosen over `f(a, b = 1)` for
    /// `f(1)`, as C# and Kotlin choose. Among candidates of the same kind ranks decide as before.
    pub(super) fn no_defaults_first(
        fitting: Vec<(usize, Vec<u8>)>,
        needs_defaults: impl Fn(usize) -> bool,
    ) -> Vec<(usize, Vec<u8>)> {
        if fitting.iter().any(|(index, _)| !needs_defaults(*index)) {
            fitting.into_iter().filter(|(index, _)| !needs_defaults(*index)).collect()
        } else {
            fitting
        }
    }

    /// `Ambiguous call of … with (int, int): joined(int, any) and
    /// joined(any, int) fit equally well` (#273).
    /// A candidate as declared (#338): `count(amount is shop.Money)`,
    /// `greet(mark is string = …)`, `sum(items is ...int)`.
    pub(super) fn signature(&self, name: &str, shape: &Shape) -> String {
        let params: Vec<String> = shape
            .params
            .iter()
            .enumerate()
            .map(|(index, (param, ty))| {
                let ty = match ty {
                    Ty::Array(element) if shape.variadic && index + 1 == shape.params.len() => {
                        format!("...{}", self.type_name(element))
                    }
                    _ => self.type_name(ty),
                };
                let default = if shape.has_default(index) { " = …" } else { "" };
                format!("{param} is {ty}{default}")
            })
            .collect();
        format!("{name}({})", params.join(", "))
    }

    /// The candidates a call fits none of, as a line under the error: up to
    /// four in declaration order, then how many more.
    pub(super) fn available(&self, name: &str, shapes: &[&Shape]) -> String {
        const SHOWN: usize = 4;
        let mut list: Vec<String> = shapes
            .iter()
            .take(SHOWN)
            .map(|shape| self.signature(name, shape))
            .collect();
        if shapes.len() > SHOWN {
            list.push(format!("and {} more", shapes.len() - SHOWN));
        }
        format!("\nAvailable: {}", list.join("; "))
    }

    pub(super) fn ambiguity(&self, what: String, call: &CallArgs, name: &str, shapes: Vec<&Shape>) -> String {
        let candidates: Vec<String> = shapes
            .iter()
            .map(|shape| {
                let params: Vec<String> = shape
                    .params
                    .iter()
                    .enumerate()
                    .map(|(index, (_, ty))| match ty {
                        Ty::Array(element) if shape.variadic && index + 1 == shape.params.len() => {
                            format!("...{}", self.type_name(element))
                        }
                        _ => self.type_name(ty),
                    })
                    .collect();
                format!("{name}({})", params.join(", "))
            })
            .collect();
        let list = match candidates.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            Some((last, _)) => last.clone(),
            None => String::new(),
        };
        format!("{what} with ({}): {list} fit equally well", self.type_list(call))
    }

    /// Подошла фиксированная сигнатура — variadic-кандидаты не рассматриваются.
    pub(super) fn fixed_first(
        fitting: Vec<(usize, Vec<u8>)>,
        variadic: impl Fn(usize) -> bool,
    ) -> Vec<(usize, Vec<u8>)> {
        if fitting.iter().any(|(index, _)| !variadic(*index)) {
            fitting
                .into_iter()
                .filter(|(index, _)| !variadic(*index))
                .collect()
        } else {
            fitting
        }
    }

    /// Кандидат, не менее специфичный во всех позициях и строго более — хотя бы
    /// в одной, чем каждый другой.
    pub(super) fn most_specific(fitting: Vec<(usize, Vec<u8>)>) -> Result<usize, bool> {
        match fitting.as_slice() {
            [] => Err(false),
            [(index, _)] => Ok(*index),
            _ => {
                let dominates = |a: &[u8], b: &[u8]| {
                    a.len() == b.len()
                        && a.iter().zip(b).all(|(x, y)| x >= y)
                        && a.iter().zip(b).any(|(x, y)| x > y)
                };
                let best: Vec<usize> = fitting
                    .iter()
                    .filter(|(index, ranks)| {
                        fitting
                            .iter()
                            .filter(|(other, _)| other != index)
                            .all(|(_, other)| dominates(ranks, other))
                    })
                    .map(|(index, _)| *index)
                    .collect();
                match best.as_slice() {
                    [index] => Ok(*index),
                    _ => Err(true),
                }
            }
        }
    }

    /// Упорядочить аргументы по параметрам и привести их к типам параметров;
    /// variadic-хвост собирается узлом `Pack`. The second value is the order
    /// the arguments run in when it is not parameter order (#1434, owner
    /// 2026-12-12): named arguments as written, then left-out defaults in
    /// declaration order.
    pub(super) fn arrange(
        &mut self,
        call: CallArgs,
        shape: &Shape,
        what: &str,
        span: Span,
    ) -> Arranged {
        if shape.variadic && call.named() {
            let subject = what
                .strip_prefix("Action ")
                .map_or(what.to_string(), |rest| format!("action {rest}"));
            self.error(
                span,
                format!("Variadic {subject} does not accept named arguments"),
            );
            return Arranged::default();
        }
        let fixed_count = if shape.variadic {
            shape.params.len() - 1
        } else {
            shape.params.len()
        };
        let mut values = call.values;
        let rest = if shape.variadic {
            values.split_off(fixed_count.min(values.len()))
        } else {
            Vec::new()
        };
        // One slot per fixed parameter, with the argument's written position;
        // a left-out one takes its default (#149).
        let mut slots: Vec<Option<(usize, Arg)>> = (0..fixed_count).map(|_| None).collect();
        if values.iter().any(|arg| arg.name.is_some()) {
            let bound = bindings(
                &shape.params,
                values.iter().map(|arg| arg.name.as_deref()),
                |i| shape.has_default(i),
            );
            let Ok(bound) = bound else {
                // A duplicate diagnosed in call_arguments can reach a native.
                return Arranged::default();
            };
            let mut written: Vec<Option<Arg>> = values.into_iter().map(Some).collect();
            for (slot, position) in slots.iter_mut().zip(bound) {
                if let Some(position) = position {
                    *slot = written[position].take().map(|arg| (position, arg));
                }
            }
        } else {
            for (slot, (position, arg)) in slots.iter_mut().zip(values.into_iter().enumerate()) {
                *slot = Some((position, arg));
            }
        }
        let mut args = Vec::new();
        // Each argument's place in the evaluation order: explicit ones by
        // written position, then defaults by parameter (#1434).
        let mut runs: Vec<(bool, usize)> = Vec::new();
        let mut defaulted = Vec::new();
        for (index, (slot, (name, ty))) in slots.into_iter().zip(&shape.params[..fixed_count]).enumerate() {
            match slot {
                Some((position, arg)) => {
                    let what = format!("{what} argument \"{name}\"");
                    args.push(self.coerce(arg.value, ty, arg.span, &what));
                    runs.push((false, position));
                }
                None => {
                    if let Some(default) = shape.defaults.get(index).cloned().flatten() {
                        defaulted.push(args.len());
                        args.push(self.param_default(default, ty, span));
                        runs.push((true, index));
                    }
                }
            }
        }
        let mut order: Vec<usize> = (0..runs.len()).collect();
        order.sort_by_key(|&arg| runs[arg]);
        // A variadic tail is positional, so it comes last either way.
        if shape.variadic {
            order.push(runs.len());
        }
        let order = order
            .iter()
            .enumerate()
            .any(|(place, &arg)| place != arg)
            .then(|| order.into_boxed_slice());
        if shape.variadic {
            let element = match &shape.params[fixed_count].1 {
                Ty::Array(element) => (**element).clone(),
                _ => Ty::Error,
            };
            let mut items = Vec::new();
            for arg in rest {
                let actual = Self::ty_of(&arg.value);
                let value = if element == Ty::Str
                    && !self.reg.assignable(&actual.taken(), &Ty::Str)
                    && self.textual(&actual)
                {
                    self.text_of(arg.value, arg.span)
                } else {
                    arg.value
                };
                items.push(self.coerce(value, &element, arg.span, &format!("{what} argument")));
            }
            // A spread is not converted (§18.4): its elements must already be
            // the tail's element type. Overload fitting checks this, but a
            // sole constructor of the right shape reaches here after fitting
            // failed (#970), so the rule is stated where the Pack is built.
            let spread = match call.spread {
                Some((array, array_span)) => {
                    let fits = match Self::ty_of(&array).taken() {
                        Ty::Array(item) => *item == element || *item == Ty::Never || item.is_error(),
                        Ty::Error => true,
                        _ => element.is_error(),
                    };
                    if !fits && !element.is_error() && !array.diverges {
                        let message = format!(
                            "{what} takes ...{element}; a spread of {array} is not converted, so its elements must already be {element}",
                            element = self.type_name(&element),
                            array = self.type_name(&Self::ty_of(&array).taken()),
                        );
                        self.error(array_span, message);
                    }
                    Some(Box::new(array))
                }
                None => None,
            };
            args.push(Self::typed(
                ExprKind::Pack { items, spread },
                Ty::array(element),
                span,
            ));
        }
        Arranged { args, order, defaulted: defaulted.into_boxed_slice() }
    }

    fn call_result(
        callee: Callee,
        Arranged { args, order, defaulted }: Arranged,
        result: Option<Ty>,
        is_async: bool,
        span: Span,
        diverges: bool,
    ) -> Expr {
        let ty = if is_async {
            Some(Ty::Future(result.map(Box::new)))
        } else {
            result
        };
        Expr {
            kind: ExprKind::Call { callee, args, order, defaulted },
            ty,
            diverges,
            span,
        }
    }

    // ----- формы вызова -----

    pub(super) fn call(
        &mut self,
        callee: &ast::Expr,
        args: &[ast::Argument],
        span: Span,
        expected: Expected<'_>,
    ) -> Expr {
        if let Some(arg) = args.iter().skip_while(|arg| arg.name.is_none()).find(|arg| arg.name.is_none()) {
            self.error(arg.span, "Positional argument after a named argument");
            return Self::poisoned(span);
        }
        if let ast::ExprKind::Get { object, name } = &strip_grouping(callee).kind
            && let Some((id, explicit)) = self.variant_receiver(object) {
                return self.variant_construct(id, explicit, name, args, expected, span);
            }
        match &strip_grouping(callee).kind {
            // Примитивные приведения важнее одноимённых локальных привязок (§6.6.1).
            ast::ExprKind::Name(name)
                if matches!(
                    name.text.as_str(),
                    "int" | "string" | "byte" | "float" | "rat" | "char"
                ) =>
            {
                self.primitive_cast(&name.text, args, span)
            }
            ast::ExprKind::Name(name) => {
                match self.reg.find_type(self.module, &name.text) {
                    Some(TypeRef::Object(object)) => {
                        return self.construct(object, None, args, span, expected);
                    }
                    Some(TypeRef::Role(role)) => {
                        let message = format!(
                            "Role \"{}\" cannot be constructed",
                            self.reg.roles[role.0].name
                        );
                        self.error(span, message);
                        return Self::poisoned(span);
                    }
                    _ => {}
                }
                if let Some(local) = self.local(&name.text) {
                    let ty = self.locals[local.0].ty.clone();
                    let value = Self::typed(ExprKind::Local(local), ty, name.span);
                    return self.call_value(value, args, span);
                }
                if let Some(native) = self.reg.find_native(self.module, &name.text) {
                    return self.native_call(native, args, span);
                }
                // Поле с action-значением: `condition(item)`.
                let fields_visible =
                    matches!(self.kind, Kind::Method | Kind::Successor | Kind::Destroy)
                        || (self.kind == Kind::Closure && self.self_ty.is_some());
                if fields_visible
                    && let Some(field) = self.own_field(&name.text) {
                        let ty = self.field_type(field);
                        let value = Self::typed(ExprKind::Field(field), ty, name.span);
                        return self.call_value(value, args, span);
                    }
                if matches!(name.text.as_str(), "NativeFailure" | "Cancelled") {
                    self.error(span, format!("Source cannot construct \"{}\"", name.text));
                    return Self::poisoned(span);
                }
                self.error(name.span, format!("Undefined action \"{}\"", name.text));
                Self::poisoned(span)
            }
            ast::ExprKind::Get { object, name } => {
                if let Some(call) = self.fake_call(object, name, args, span, expected) {
                    return call;
                }
                // `ns.Object(...)` и `ns.native(...)`: имя пространства, не локальная.
                if let ast::ExprKind::Name(space) = &strip_grouping(object).kind
                    && !self.has_local(&space.text)
                        && self.reg.is_namespace(self.module, &space.text)
                    {
                        return self.qualified_call(&space.text, name, args, span, expected);
                    }
                self.method_call(object, name, args, span, expected)
            }
            _ => {
                let value = self.value(callee, Expected::Free);
                self.call_value(value, args, span)
            }
        }
    }

    /// `Role.fake()` — объект fake роли (тестовый режим).
    fn fake_call(
        &mut self,
        object: &ast::Expr,
        name: &ast::Name,
        args: &[ast::Argument],
        span: Span,
        expected: Expected<'_>,
    ) -> Option<Expr> {
        match &strip_grouping(object).kind {
            ast::ExprKind::Name(role_name)
                if name.text == "fake" && !self.has_local(&role_name.text) =>
            {
                let Some(TypeRef::Role(role)) = self.reg.find_type(self.module, &role_name.text)
                else {
                    return None;
                };
                let info = &self.reg.roles[role.0];
                let fake = crate::syntax::prune::fake_object_name(&info.name);
                let found = self.reg.modules[info.module].own.types.get(&fake).copied();
                // #1494: a role's fake is code of every build, not only of a test one.
                match found {
                    Some(TypeRef::Object(fake)) => Some(self.construct(fake, None, args, span, expected)),
                    _ => {
                        self.error(span, format!("Role \"{}\" has no fake", role_name.text));
                        Some(Self::poisoned(span))
                    }
                }
            }
            _ => None,
        }
    }

    fn qualified_call(
        &mut self,
        space: &str,
        name: &ast::Name,
        args: &[ast::Argument],
        span: Span,
        expected: Expected<'_>,
    ) -> Expr {
        match self.reg.find_qualified(self.module, space, &name.text) {
            Some(TypeRef::Object(object)) => {
                return self.construct(object, None, args, span, expected);
            }
            Some(_) => {
                self.error(
                    name.span,
                    format!("\"{space}.{}\" is not callable", name.text),
                );
                return Self::poisoned(span);
            }
            None => {}
        }
        if let Some(native) = self
            .reg
            .find_qualified_native(self.module, space, &name.text)
        {
            return self.native_call(native, args, span);
        }
        let message = self
            .reg
            .refused_qualified(self.module, space, &name.text)
            .unwrap_or_else(|| format!("Namespace \"{space}\" has no declaration \"{}\"", name.text));
        self.error(name.span, message);
        Self::poisoned(span)
    }

    /// Вызов `native`: аргументы приводятся к типам параметров (§5.3).
    fn native_call(&mut self, native: usize, args: &[ast::Argument], span: Span) -> Expr {
        let info = &self.reg.natives[native];
        let shape = Shape {
            params: info.params.clone(),
            variadic: info.variadic,
            defaults: Vec::new(),
        };
        let (result, is_async, name) = (info.result.clone(), info.is_async, info.name.clone());
        if let Some((at, message)) = Self::mixed_binding_error(args, std::iter::once(&shape), span) {
            self.error(at, message);
            return Self::poisoned(span);
        }
        let call = self.call_arguments(args, Some(&shape));
        let diverges = call.diverges;
        let arity_ok = if shape.variadic {
            call.values.len() + 1 >= shape.params.len()
        } else {
            call.values.len() == shape.params.len() && call.spread.is_none()
        };
        if !arity_ok {
            let message = format!(
                "Native action \"{name}\" expects {} argument(s), got {}",
                shape.params.len(),
                call.values.len()
            );
            self.error(span, message);
            return Self::poisoned(span);
        }
        if call.named() {
            let prefix = call.values.iter().take_while(|arg| arg.name.is_none()).count();
            let names = call.names();
            let missing = shape.params.iter().skip(prefix).find(|(param, _)| !names.contains(param));
            if let Some((param, _)) = missing {
                let message = format!("Native action \"{name}\" requires argument \"{param}\"");
                self.error(span, message);
                return Self::poisoned(span);
            }
        }
        let arranged = self.arrange(call, &shape, &format!("Native action \"{name}\""), span);
        Self::call_result(
            Callee::Native(native),
            arranged,
            result,
            is_async,
            span,
            diverges,
        )
    }

    /// Вызов action-значения: только позиционные аргументы, точная арность.
    fn call_value(&mut self, callee: Expr, args: &[ast::Argument], span: Span) -> Expr {
        // The obligation is on the value's type, so it follows the value
        // through aliases, collections, generic results and branches (#1473).
        let unbounded = matches!(&callee.ty, Some(Ty::Action(action)) if !action.written);
        if unbounded {
            self.error(
                span,
                "Bound action requires an exact action-type boundary before it can be called",
            );
            for arg in args {
                let _ = self.expr(&arg.value, true, Expected::Free);
            }
            return Self::poisoned(span);
        }
        let ty = Self::ty_of(&callee).taken();
        let Ty::Action(action) = ty else {
            if !ty.is_error() {
                let message = format!("Value of type {} is not callable", self.type_name(&ty));
                self.error(span, message);
            }
            for arg in args {
                let _ = self.expr(&arg.value, true, Expected::Free);
            }
            return Self::poisoned(span);
        };
        if args.iter().any(|arg| arg.name.is_some()) {
            self.error(span, "Action values take positional arguments only");
            return Self::poisoned(span);
        }
        let shape = Shape {
            params: action
                .params
                .iter()
                .enumerate()
                .map(|(index, ty)| (format!("{}", index + 1), ty.clone()))
                .collect(),
            variadic: false,
            defaults: Vec::new(),
        };
        let call = self.call_arguments(args, Some(&shape));
        if call.values.len() != shape.params.len() || call.spread.is_some() {
            let message = format!(
                "Action value expects {} argument(s), got {}",
                shape.params.len(),
                call.values.len()
            );
            self.error(span, message);
            return Self::poisoned(span);
        }
        let diverges = call.diverges || callee.diverges;
        // Positional only, so in parameter order.
        let Arranged { args, .. } = self.arrange(call, &shape, "Action value", span);
        let result = if action.is_async {
            Some(Ty::Future(action.result.clone().map(Box::new)))
        } else {
            action.result.clone()
        };
        Expr {
            kind: ExprKind::CallValue {
                callee: Box::new(callee),
                args,
            },
            ty: result,
            diverges,
            span,
        }
    }

    // ----- конструирование -----

    /// Формы конструкторов объекта (типы — после подстановки `env`).
    pub(super) fn ctor_shapes(
        &self,
        object: ObjectId,
        env: &[(ParamId, Ty)],
    ) -> Vec<(Shape, bool)> {
        let info = &self.reg.objects[object.0];
        info.ctors
            .iter()
            .enumerate()
            .map(|(member, ctor)| match &ctor.shape {
                CtorShape::Full {
                    params, variadic, defaults, ..
                } => (
                    Shape {
                        params: params
                            .iter()
                            .map(|(name, ty)| (name.clone(), ty.subst(env)))
                            .collect(),
                        variadic: *variadic,
                        defaults: defaults
                            .iter()
                            .enumerate()
                            .map(|(param, default)| {
                                default.map(|_| DefaultRef { object, ctor: true, member, param, env: env.to_vec() })
                            })
                            .collect(),
                    },
                    false,
                ),
                CtorShape::Shorthand { fields, .. } => (
                    Shape {
                        params: fields
                            .iter()
                            .map(|field| {
                                (
                                    info.fields[*field].name.clone(),
                                    info.fields[*field].ty.subst(env),
                                )
                            })
                            .collect(),
                        variadic: false,
                        defaults: Vec::new(),
                    },
                    true,
                ),
            })
            .collect()
    }

    /// Конструкторы для вызова: подходящие по форме (число аргументов, имена)
    /// и подходящие по типам со специфичностью по позициям (§11.3). Подошёл
    /// фиксированный или shorthand — variadic не рассматриваются; из именованных
    /// форм остаются те, где пропущено меньше полей shorthand (как Perl).
    pub(super) fn ctor_candidates(
        &self,
        object: ObjectId,
        shapes: &[(Shape, bool)],
        call: &CallArgs,
        env: &[(ParamId, Ty)],
        convert: bool,
    ) -> (Vec<usize>, Vec<(usize, Vec<u8>)>) {
        let info = &self.reg.objects[object.0];
        let named = call.named();
        let names = call.names();
        let mut by_shape = Vec::new();
        let mut typed = Vec::new();
        for (index, (shape, shorthand)) in shapes.iter().enumerate() {
            let ranks = if *shorthand {
                let CtorShape::Shorthand { fields, .. } = &info.ctors[index].shape else {
                    unreachable!("shorthand shapes come from shorthand constructors")
                };
                let allowed: HashSet<&str> = fields
                    .iter()
                    .map(|field| info.fields[*field].name.as_str())
                    .collect();
                let required = fields
                    .iter()
                    .filter(|field| info.fields[**field].default.is_none())
                    .all(|field| names.contains(&info.fields[*field].name));
                let fits = call.spread.is_none()
                    && call.values.iter().all(|arg| arg.name.is_some())
                    && names.iter().all(|name| allowed.contains(name.as_str()))
                    && required;
                if !fits {
                    continue;
                }
                // Типы проверяются только у переданных полей.
                let given = Shape {
                    params: fields
                        .iter()
                        .map(|field| &info.fields[*field])
                        .filter(|field| names.contains(&field.name))
                        .map(|field| (field.name.clone(), field.ty.subst(env)))
                        .collect(),
                    variadic: false,
                    defaults: Vec::new(),
                };
                self.fits(call, &given)
            } else if shape.variadic {
                if named || call.values.len() + 1 < shape.params.len() {
                    continue;
                }
                self.fits_with(call, shape, convert)
            } else {
                let fits = call.spread.is_none() && if named {
                    call.slots(&shape.params, |i| shape.has_default(i)).is_some()
                } else {
                    call.values.len() <= shape.params.len()
                        && (call.values.len()..shape.params.len()).all(|i| shape.has_default(i))
                };
                if !fits {
                    continue;
                }
                self.fits(call, shape)
            };
            by_shape.push(index);
            if let Some(ranks) = ranks {
                typed.push((index, ranks));
            }
        }
        let variadic = |index: usize| shapes[index].0.variadic;
        let typed = Self::fixed_first(typed, variadic);
        let typed = Self::no_defaults_first(typed, |index| {
            !shapes[index].0.variadic && shapes[index].0.params.len() > call.values.len()
        });
        let mut by_shape: Vec<(usize, Vec<u8>)> = by_shape
            .into_iter()
            .map(|index| (index, Vec::new()))
            .collect();
        by_shape = Self::fixed_first(by_shape, variadic);
        let omitted = |index: usize| match &info.ctors[index].shape {
            CtorShape::Shorthand { fields, .. } => fields
                .iter()
                .filter(|field| !names.contains(&info.fields[**field].name))
                .count(),
            CtorShape::Full { .. } => 0,
        };
        let fewest = |found: Vec<(usize, Vec<u8>)>| {
            if !named || found.len() < 2 {
                return found;
            }
            let least = found
                .iter()
                .map(|(index, _)| omitted(*index))
                .min()
                .unwrap_or(0);
            found
                .into_iter()
                .filter(|(index, _)| omitted(*index) == least)
                .collect::<Vec<_>>()
        };
        let by_shape = fewest(by_shape)
            .into_iter()
            .map(|(index, _)| index)
            .collect();
        (by_shape, fewest(typed))
    }

    /// `Object(args)`; `type_args` — известная специализация generic-объекта.
    pub(super) fn construct(
        &mut self,
        object: ObjectId,
        type_args: Option<Vec<Ty>>,
        args: &[ast::Argument],
        span: Span,
        expected: Expected<'_>,
    ) -> Expr {
        if self.reg.is_system_object(object) {
            let message = format!(
                "Source cannot construct \"{}\"",
                self.reg.objects[object.0].name
            );
            self.error(span, message);
            return Self::poisoned(span);
        }
        // A shorthand constructor takes named arguments only: a positional
        // call no full constructor accepts is reported before inference and
        // before the arguments are checked (#311).
        if let Some(message) = self.named_only(object, args) {
            let at = if args.iter().any(|arg| arg.name.is_some()) { args[0].span } else { span };
            self.error(at, message);
            return Self::poisoned(span);
        }
        let mixed = mixed_arguments(args);
        if mixed {
            let shapes = self.ctor_shapes(object, &[]);
            let full = shapes.iter().filter(|(_, shorthand)| !shorthand).map(|(shape, _)| shape);
            if let Some((at, message)) = Self::mixed_binding_error(args, full, span) {
                self.error(at, message);
                return Self::poisoned(span);
            }
        }
        let params = self.reg.objects[object.0].params.clone();
        // Известная из ожидаемого типа специализация задаёт типы аргументов.
        let type_args_given = type_args.clone();
        let known = type_args.or_else(|| {
            if params.is_empty() {
                Some(Vec::new())
            } else {
                self.expected_specialization(object, expected.ty())
            }
        });
        let hint = known.as_ref().and_then(|args_known| {
            let env: Vec<(ParamId, Ty)> = params
                .iter()
                .copied()
                .zip(args_known.iter().cloned())
                .collect();
            let shapes: Vec<(usize, Shape)> = self
                .ctor_shapes(object, &env)
                .into_iter()
                .filter(|(_, shorthand)| !mixed || !shorthand)
                .map(|(shape, _)| shape)
                .enumerate()
                .collect();
            self.unique_shape(&shapes, args)
        });
        let call = self.call_arguments(args, hint.as_ref());
        // Ожидаемый тип — подсказка аргументам; специализацию задают и он, и
        // фактические аргументы: противоречие — конфликт вывода (§6.5).
        let resolved = match (type_args_given, params.is_empty()) {
            (Some(args_known), _) => args_known,
            (None, true) => Vec::new(),
            (None, false) => match self.infer_specialization(object, &call, expected.ty(), span) {
                Some(args_inferred) => args_inferred,
                None => return Self::poisoned_call(span, call.into_values()),
            },
        };
        if !self.check_specialization(object, &resolved, span) {
            return Self::poisoned_call(span, call.into_values());
        }
        self.construct_values(object, resolved, call, span)
    }

    /// The diagnostic of a positional call that only a shorthand constructor
    /// could take: `Box(5)` for `Box(:v)` names `Box(v: …)`.
    fn named_only(&self, object: ObjectId, args: &[ast::Argument]) -> Option<String> {
        if args.is_empty() || args[0].name.is_some() {
            return None;
        }
        let info = &self.reg.objects[object.0];
        let positional = info.ctors.iter().any(|ctor| match &ctor.shape {
            CtorShape::Full { params, defaults, variadic, .. } => {
                let required = defaults.iter().filter(|default| default.is_none()).count();
                *variadic || (required..=params.len()).contains(&args.len())
            }
            CtorShape::Shorthand { .. } => false,
        });
        if positional {
            return None;
        }
        let shorthands: Vec<&Vec<usize>> = info
            .ctors
            .iter()
            .filter_map(|ctor| match &ctor.shape {
                CtorShape::Shorthand { fields, .. } => Some(fields),
                CtorShape::Full { .. } => None,
            })
            .collect();
        let fields = shorthands
            .iter()
            .find(|fields| fields.len() == args.len())
            .or(shorthands.first())?;
        let named: Vec<String> = fields.iter().map(|field| format!("{}: …", info.fields[*field].name)).collect();
        let name = self.type_name(&Ty::Object(object, Vec::new()));
        let suggestion = format!("{}({})", name, named.join(", "));
        // With a full constructor too, positional calls of other arities stay valid.
        Some(if shorthands.len() == info.ctors.len() {
            format!("Constructor of \"{}\" takes named arguments only: write {suggestion}", name)
        } else {
            format!(
                "No constructor of \"{}\" takes {} positional argument(s); the shorthand takes named ones: write {suggestion}",
                name,
                args.len()
            )
        })
    }

    /// The end of this body can await an async destroy (#154): an async body,
    /// or a constructor or field default of an object that has one itself.
    fn awaits_destroys(&self) -> bool {
        if self.is_async {
            return true;
        }
        let Some(owner) = self.object.filter(|_| matches!(self.kind, Kind::Ctor | Kind::Default)) else {
            return false;
        };
        let params = self.reg.objects[owner.0].params.iter().map(|param| Ty::Param(*param)).collect();
        self.reg.async_destroy(&Ty::Object(owner, params))
    }

    /// Конструирование по вычисленным аргументам.
    pub(super) fn construct_values(
        &mut self,
        object: ObjectId,
        type_args: Vec<Ty>,
        call: CallArgs,
        span: Span,
    ) -> Expr {
        let params = self.reg.objects[object.0].params.clone();
        let env: Vec<(ParamId, Ty)> = params
            .iter()
            .copied()
            .zip(type_args.iter().cloned())
            .collect();
        let shapes = self.ctor_shapes(object, &env);
        let object_ty = Ty::Object(object, type_args.clone());
        let name = self.type_name(&object_ty);
        if self.reg.async_destroy(&object_ty) && !self.awaits_destroys() {
            self.error(span, format!("{name} has an async destroy; own it in an async action"));
            return Self::poisoned(span);
        }
        let names = call.names();
        let (by_shape, mut typed) = self.ctor_candidates(object, &shapes, &call, &env, false);
        // A conversion to text is the last resort (§18.4).
        if typed.is_empty() {
            typed = self.ctor_candidates(object, &shapes, &call, &env, true).1;
        }
        // Типам не подошёл никто, а по форме — ровно один: его ошибку типа
        // точнее сообщит `arrange`.
        let chosen = if typed.is_empty() && by_shape.len() == 1 {
            Ok(by_shape[0])
        } else if typed.is_empty() {
            Err(false)
        } else {
            Self::most_specific(typed.clone())
        };
        let ctor = match chosen {
            Ok(ctor) => ctor,
            // A refused constructor was reported at its declaration; this call may be meant for it (#1463).
            Err(false) if self.reg.objects[object.0].ctors_refused => {
                return Self::poisoned_call(span, call.into_values());
            }
            Err(false) => {
                let declared = &name;
                let candidates: Vec<&Shape> = shapes.iter().map(|(shape, ..)| shape).collect();
                let message = format!(
                    "No constructor of \"{name}\" accepts ({}){}",
                    self.type_list(&call),
                    self.available(declared, &candidates)
                );
                self.error(span, message);
                return Self::poisoned_call(span, call.into_values());
            }
            Err(true) => {
                let tied: Vec<&Shape> = Self::tied(&typed).into_iter().map(|index| &shapes[index].0).collect();
                let message = self.ambiguity(format!("Ambiguous construction of \"{name}\""), &call, &name, tied);
                self.error(span, message);
                return Self::poisoned_call(span, call.into_values());
            }
        };
        let diverges = call.diverges;
        let (shape, shorthand) = shapes[ctor].clone();
        let (shape, given) = if shorthand {
            let info = &self.reg.objects[object.0];
            let mut given: Vec<usize> = names
                .iter()
                .map(|name| {
                    info.fields
                        .iter()
                        .position(|field| field.name == *name)
                        .expect("allowed")
                })
                .collect();
            given.sort_unstable();
            let params = given
                .iter()
                .map(|field| {
                    (
                        info.fields[*field].name.clone(),
                        info.fields[*field].ty.subst(&env),
                    )
                })
                .collect();
            (
                Shape {
                    params,
                    variadic: false,
                    defaults: Vec::new(),
                },
                given,
            )
        } else {
            (shape, Vec::new())
        };
        let Arranged { args, order, defaulted } = self.arrange(call, &shape, &format!("Constructor \"{name}\""), span);
        Expr {
            kind: ExprKind::Call {
                callee: Callee::Ctor {
                    object,
                    type_args,
                    ctor,
                    given,
                },
                args,
                order,
                defaulted,
            },
            ty: Some(object_ty),
            diverges,
            span,
        }
    }

    // ----- actions -----

    /// Формы действий объекта с данным именем (типы подставлены).
    fn method_shapes(&self, object: ObjectId, args: &[Ty], name: &str) -> Vec<(usize, Shape)> {
        let info = &self.reg.objects[object.0];
        let env: Vec<(ParamId, Ty)> = info
            .params
            .iter()
            .copied()
            .zip(args.iter().cloned())
            .collect();
        info.methods_named(name)
            .iter()
            .copied()
            .map(|index| {
                let method = &info.methods[index];
                (
                    index,
                    Shape {
                        params: method
                            .params
                            .iter()
                            .map(|(name, ty)| (name.clone(), ty.subst(&env)))
                            .collect(),
                        variadic: method.variadic,
                        defaults: method.decl.map_or_else(Vec::new, |decl| {
                            decl.params
                                .iter()
                                .enumerate()
                                .map(|(param, declared)| {
                                    declared.default.as_ref().map(|_| DefaultRef {
                                        object,
                                        ctor: false,
                                        member: index,
                                        param,
                                        env: env.clone(),
                                    })
                                })
                                .collect()
                        }),
                    },
                )
            })
            .collect()
    }

    fn role_shapes(&self, role: RoleId, args: &[Ty], name: &str) -> Vec<(usize, Shape)> {
        let info = &self.reg.roles[role.0];
        let env: Vec<(ParamId, Ty)> = info
            .params
            .iter()
            .copied()
            .zip(args.iter().cloned())
            .collect();
        info.methods
            .iter()
            .enumerate()
            .filter(|(_, method)| method.name == name)
            .map(|(index, method)| {
                (
                    index,
                    Shape {
                        params: method
                            .params
                            .iter()
                            .map(|(name, ty)| (name.clone(), ty.subst(&env)))
                            .collect(),
                        variadic: method.variadic,
                        defaults: Vec::new(),
                    },
                )
            })
            .collect()
    }

    /// Единственная форма по арности (или именам аргументов): её типы —
    /// ожидаемые типы аргументов.
    fn unique_shape(&self, shapes: &[(usize, Shape)], args: &[ast::Argument]) -> Option<Shape> {
        let named = args.iter().any(|arg| arg.name.is_some());
        let matching: Vec<&Shape> = shapes
            .iter()
            .map(|(_, shape)| shape)
            .filter(|shape| {
                // A parameter with a default value may be left out (#149).
                let required = (0..shape.params.len()).filter(|index| !shape.has_default(*index)).count();
                if named {
                    // A variadic signature takes positional calls only (§17.4).
                    !shape.variadic && shape.bind(args).is_ok()
                } else {
                    shape.variadic || (required..=shape.params.len()).contains(&args.len())
                }
            })
            .collect();
        if let [shape] = matching.as_slice() {
            return Some((*shape).clone());
        }
        // Several signatures fit the call's form. An array or map literal still
        // tells them apart, because only a parameter that takes a collection
        // can type it: `Pair([A(), B()])` beside `Pair(name is string)`, or
        // `Doc([A(), B()])` beside `Doc(items is ...Part)` (#501).
        let literals: Vec<(usize, &ast::Argument)> = args
            .iter()
            .enumerate()
            .filter(|(_, arg)| {
                matches!(
                    strip_grouping(&arg.value).kind,
                    ast::ExprKind::Array { .. } | ast::ExprKind::Map { .. }
                )
            })
            .collect();
        if literals.is_empty() {
            return None;
        }
        let narrowed: Vec<&Shape> = matching
            .into_iter()
            .filter(|shape| {
                literals.iter().all(|(index, arg)| {
                    param_hint(shape, *index, arg.name.as_ref().map(|name| name.text.as_str()))
                        .is_some_and(|ty| self.takes_literal(&ty, &arg.value))
                })
            })
            .collect();
        match narrowed.as_slice() {
            [shape] => Some((*shape).clone()),
            _ => None,
        }
    }

    /// Whether a parameter of type `ty` can take this array or map literal.
    fn takes_literal(&self, ty: &Ty, literal: &ast::Expr) -> bool {
        match (&strip_grouping(literal).kind, ty) {
            (ast::ExprKind::Array { .. }, Ty::Array(_)) => true,
            (ast::ExprKind::Array { .. }, Ty::Role(role, args)) => {
                args.len() == 1
                    && (Some(*role) == self.reg.standard.sequencing || Some(*role) == self.reg.standard.iterating)
            }
            (ast::ExprKind::Map { .. }, Ty::Map(..)) => true,
            _ => false,
        }
    }

    pub(super) fn method_call(
        &mut self,
        receiver: &ast::Expr,
        name: &ast::Name,
        args: &[ast::Argument],
        span: Span,
        expected: Expected<'_>,
    ) -> Expr {
        let on_self = matches!(strip_grouping(receiver).kind, ast::ExprKind::SelfValue);
        if on_self && self.kind == Kind::Ctor {
            self.error(
                receiver.span,
                "Cannot call actions on self before construction completes",
            );
            for arg in args {
                let _ = self.expr(&arg.value, true, Expected::Free);
            }
            return Self::poisoned(span);
        }
        // #1570: unpacked sources use the same checker as explicit blocks, once.
        let functional_name = matches!(name.text.as_str(), "map" | "filter" | "any" | "all" | "find" | "reduce");
        let element = if functional_name {
            args.iter().find_map(|arg| crate::syntax::limits::element_span(&arg.value))
                .or_else(|| args.iter().find_map(|arg| crate::syntax::limits::any_element_span(&arg.value)))
        } else {
            None
        };
        if matches!(name.text.as_str(), "map" | "filter")
            && matches!(strip_grouping(receiver).kind, ast::ExprKind::Unpack { .. })
            && let Some(element) = element
        {
            return self.shorthand_call(receiver, None, name, args, element, span, expected);
        }
        // `Enum.case(...)`, `Type.action(...)` — не значения.
        let target = self.value(receiver, Expected::Free);
        let target_ty = Self::ty_of(&target).taken();
        // #1570: an existing action keeps ordinary argument binding and diagnostics.
        let user_method = element.is_some()
            && match &target_ty {
                Ty::Object(object, types) => !self.method_shapes(*object, types, &name.text).is_empty(),
                Ty::Role(role, types) => !self.role_shapes(*role, types, &name.text).is_empty(),
                Ty::Param(param) => match &self.reg.params[param.0].bound {
                    Some(Ty::Role(role, types)) => !self.role_shapes(*role, types, &name.text).is_empty(),
                    _ => false,
                },
                _ => false,
            };
        let collection = !user_method && functional_name
            && (matches!(target_ty, Ty::Array(_) | Ty::Range | Ty::Map(..))
                || self.iterating_item(&target_ty).is_some());
        if collection
            && let Some(element) = element
        {
            if matches!(name.text.as_str(), "map" | "filter") {
                return self.shorthand_call(receiver, Some(target), name, args, element, span, expected);
            }
            if matches!(name.text.as_str(), "any" | "all" | "find" | "reduce") {
                let example = if name.text == "reduce" {
                    "numbers.reduce(0) -> sum, number { sum + number; }".to_string()
                } else {
                    format!("users.{}() -> user {{ user.active(); }}", name.text)
                };
                self.error(element, format!(
                    "Collection shorthand is supported only for filter and map; use an explicit block: {example}"
                ));
                return Self::poisoned(span);
            }
        }
        match target_ty.clone() {
            Ty::Variant(id, types) => self.variant_method(target, id, types, name, args, span),
            Ty::Object(object, type_args) => {
                self.object_method(target, object, type_args, name, args, on_self, span)
            }
            Ty::Role(role, role_args) => {
                self.role_method(target, role, role_args, name, args, span)
            }
            Ty::Param(param) => match self.reg.params[param.0].bound.clone() {
                Some(Ty::Role(role, role_args)) => {
                    self.role_method(target, role, role_args, name, args, span)
                }
                _ => {
                    let message = format!(
                        "Type parameter \"{}\" has no action \"{}\"; declare a role bound",
                        self.reg.params[param.0].name, name.text
                    );
                    self.error(name.span, message);
                    for arg in args {
                        let _ = self.expr(&arg.value, true, Expected::Free);
                    }
                    Self::poisoned(span)
                }
            },
            Ty::Error => {
                for arg in args {
                    let _ = self.expr(&arg.value, true, Expected::Free);
                }
                Self::poisoned(span)
            }
            Ty::Test => self.test_call(name, args, span),
            _ => self.builtin_call(target, name, args, span),
        }
    }

    // #1570: share shorthand validation while preserving the checked receiver.
    #[allow(clippy::too_many_arguments)]
    fn shorthand_call(
        &mut self,
        receiver: &ast::Expr,
        target: Option<Expr>,
        name: &ast::Name,
        args: &[ast::Argument],
        element: Span,
        span: Span,
        expected: Expected<'_>,
    ) -> Expr {
        if args.len() != 1 || args[0].name.is_some()
            || matches!(args[0].value.kind, ast::ExprKind::Unpack { .. })
        {
            self.error(element, "Collection shorthand requires exactly one positional expression; use an explicit functional block");
            return Self::poisoned(span);
        }
        let operation = ast::FunctionalOp::from_name(&name.text).expect("map or filter");
        let body = ast::Block {
            span: args[0].value.span,
            stmts: vec![ast::Stmt {
                span: args[0].value.span,
                kind: ast::StmtKind::Expr { expr: args[0].value.clone(), condition: None },
            }],
        };
        let binding = ast::Name { text: "$".into(), span: element };
        let source = match target {
            Some(target) => self.collection_source(target, receiver.span, true),
            None => self.source(receiver, true),
        };
        let Some(source) = source else {
            return Self::poisoned(span);
        };
        self.functional_checked(operation, source, &[], &[binding], &body, expected, span)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn object_method(
        &mut self,
        target: Expr,
        object: ObjectId,
        type_args: Vec<Ty>,
        name: &ast::Name,
        args: &[ast::Argument],
        on_self: bool,
        span: Span,
    ) -> Expr {
        if Some(object) != self.reg.standard.cell {
            self.check_cell_arguments(&type_args, span);
        }
        let object_name = self.type_name(&Ty::Object(object, type_args.clone()));
        let shapes = self.method_shapes(object, &type_args, &name.text);
        if shapes.is_empty() {
            if self.reg.keyed_families.contains_key(&(object, name.text.clone())) {
                let message = format!("Family {}.{} requires a static key: add `=>` before the key", object_name, name.text);
                let insertion = self.reg.modules[self.module].source.and_then(|source| source.text().get(name.span.end as usize..span.end as usize))
                    .and_then(|tail| crate::syntax::lexer::lex(tail).tokens.into_iter().find(|token| token.kind == crate::syntax::token::TokenKind::LeftParen)).map(|token| name.span.end + token.span.end);
                if let Some(at) = insertion {
                    self.reg.error_fixed(name.span, message, Span::new(at, at), "=> ".into());
                } else { self.error(name.span, message); }
                return Self::poisoned(span);
            }
            let message = format!("Object \"{object_name}\" has no action \"{}\"", name.text);
            if !self.other_regex_action(&Ty::Object(object, Vec::new()), name) {
                self.error(name.span, message);
            }
            for arg in args {
                let _ = self.expr(&arg.value, true, Expected::Free);
            }
            return Self::poisoned(span);
        }
        if let Some((at, message)) = Self::mixed_binding_error(args, shapes.iter().map(|(_, shape)| shape), span) {
            self.error(at, message);
            return Self::poisoned(span);
        }
        let display = self.reg.objects[object.0].methods[shapes[0].0].decl
            .and_then(|decl| decl.keyed.as_deref().map(|(_, key)| (decl.name.text.clone(), key)));
        let display_name = display.as_ref().and_then(|(family, key)| {
            let module = self.reg.objects[object.0].module;
            self.reg.action_key(module, key).map(|key| format!("{family}(=> {key})"))
        });
        let name = &ast::Name { text: display_name.unwrap_or_else(|| name.text.clone()), span: name.span };
        let hint = if display.is_some() { Some(shapes[0].1.clone()) } else { self.unique_shape(&shapes, args) };
        let call = self.call_arguments(args, hint.as_ref());
        let plain: Vec<Shape> = shapes.iter().map(|(_, shape)| shape.clone()).collect();
        let keyed = display.is_some();
        if keyed {
            let shape = &plain[0];
            let mut invalid = false;
            if !shape.variadic && let Some((_, at)) = &call.spread {
                self.error(*at, "Unpack requires a variadic parameter");
                invalid = true;
            }
            for (index, arg) in args.iter().enumerate() {
                if let Some(name) = &arg.name {
                    if !shape.params.iter().any(|(param, _)| param == &name.text) {
                        self.error(name.span, format!("Unknown argument \"{}\"", name.text));
                        invalid = true;
                    }
                } else if !shape.variadic && index >= shape.params.len() {
                    self.error(arg.value.span, "Extra positional argument");
                    invalid = true;
                }
            }
            let prefix = call.values.iter().take_while(|arg| arg.name.is_none()).count();
            let named = call.names();
            for (index, (param, _)) in shape.params.iter().enumerate() {
                let present = index < prefix || named.contains(param);
                if !present && !shape.has_default(index) && !(shape.variadic && index + 1 == shape.params.len()) {
                    self.error(name.span, format!("Missing required argument \"{param}\""));
                    invalid = true;
                }
            }
            if invalid { return Self::poisoned_call(span, call.into_values()); }
        }
        let chosen = match if keyed { Ok(0) } else { self.select_overload(&call, &plain) } {
            Ok(index) => index,
            Err(ambiguous) => {
                let message = if ambiguous {
                    let tied = Self::tied(&self.fitting_overloads(&call, &plain));
                    self.ambiguity(
                        format!("Ambiguous call of action \"{}\" on object \"{object_name}\"", name.text),
                        &call,
                        &name.text,
                        tied.into_iter().map(|index| &plain[index]).collect(),
                    )
                } else {
                    let info = &self.reg.objects[object.0];
                    format!(
                        "No action \"{}\" on object \"{object_name}\" accepts ({}){}{}",
                        name.text,
                        self.type_list(&call),
                        self.available(&name.text, &plain.iter().collect::<Vec<_>>()),
                        self.void_children(info.module, &info.name, &name.text, &call)
                    )
                };
                let at = if ambiguous { span } else { self.mixed_type_span(&call, &plain, span) };
                self.error(at, message);
                return Self::poisoned_call(span, call.into_values());
            }
        };
        let (method, shape) = shapes[chosen].clone();
        self.check_atomic_comparison(object, &type_args, &name.text, span);
        let info = &self.reg.objects[object.0].methods[method];
        if info.hidden && !(on_self && self.object == Some(object)) {
            let message = format!(
                "Action \"{}\" on object \"{object_name}\" is hidden",
                name.text
            );
            self.error(name.span, message);
            return Self::poisoned(span);
        }
        let env: Vec<(ParamId, Ty)> = self.reg.objects[object.0]
            .params
            .iter()
            .copied()
            .zip(type_args.iter().cloned())
            .collect();
        let result = Ty::subst_result(info.result.as_ref(), &env);
        let is_async = info.is_async;
        let diverges = call.diverges || target.diverges;
        let arranged = self.arrange(call, &shape, &format!("Action \"{}\"", name.text), span);
        // Вызов на receiver потребляет successor-результат.
        Self::call_result(
            Callee::Method {
                receiver: Box::new(Self::consume(target)),
                object,
                method,
            },
            arranged,
            result,
            is_async,
            span,
            diverges,
        )
    }

    /// Вызов слота роли на ограниченной ссылке: доступны только действия роли.
    pub(super) fn role_method(
        &mut self,
        target: Expr,
        role: RoleId,
        role_args: Vec<Ty>,
        name: &ast::Name,
        args: &[ast::Argument],
        span: Span,
    ) -> Expr {
        self.check_cell_arguments(&role_args, span);
        let role_name = self.type_name(&Ty::Role(role, role_args.clone()));
        let shapes = self.role_shapes(role, &role_args, &name.text);
        if shapes.is_empty() {
            let message = format!("Role \"{role_name}\" has no action \"{}\"", name.text);
            self.error(name.span, message);
            for arg in args {
                let _ = self.expr(&arg.value, true, Expected::Free);
            }
            return Self::poisoned(span);
        }
        if let Some((at, message)) = Self::mixed_binding_error(args, shapes.iter().map(|(_, shape)| shape), span) {
            self.error(at, message);
            return Self::poisoned(span);
        }
        let hint = self.unique_shape(&shapes, args);
        let call = self.call_arguments(args, hint.as_ref());
        let plain: Vec<Shape> = shapes.iter().map(|(_, shape)| shape.clone()).collect();
        let chosen = match self.select_overload(&call, &plain) {
            Ok(index) => index,
            Err(ambiguous) => {
                let message = if ambiguous {
                    let tied = Self::tied(&self.fitting_overloads(&call, &plain));
                    self.ambiguity(
                        format!("Ambiguous call of action \"{}\" on role \"{role_name}\"", name.text),
                        &call,
                        &name.text,
                        tied.into_iter().map(|index| &plain[index]).collect(),
                    )
                } else {
                    let info = &self.reg.roles[role.0];
                    format!(
                        "No action \"{}\" on role \"{role_name}\" accepts ({}){}{}",
                        name.text,
                        self.type_list(&call),
                        self.available(&name.text, &plain.iter().collect::<Vec<_>>()),
                        self.void_children(info.module, &info.name, &name.text, &call)
                    )
                };
                let at = if ambiguous { span } else { self.mixed_type_span(&call, &plain, span) };
                self.error(at, message);
                return Self::poisoned_call(span, call.into_values());
            }
        };
        let (slot, shape) = shapes[chosen].clone();
        let info = &self.reg.roles[role.0];
        let env: Vec<(ParamId, Ty)> = info
            .params
            .iter()
            .copied()
            .zip(role_args.iter().cloned())
            .collect();
        let result = Ty::subst_result(info.methods[slot].result.as_ref(), &env);
        let is_async = info.methods[slot].is_async;
        let diverges = call.diverges || target.diverges;
        let arranged = self.arrange(call, &shape, &format!("Action \"{}\"", name.text), span);
        // Значение `self` в позиции receiver роли: граница роли.
        let target = match Self::ty_of(&target).taken() {
            Ty::Role(..) => target,
            _ => {
                let to = Ty::Role(role, role_args.clone());
                self.coerce(target, &to, span, "Receiver")
            }
        };
        Self::call_result(
            Callee::Role {
                receiver: Box::new(Self::consume(target)),
                role,
                slot,
            },
            arranged,
            result,
            is_async,
            span,
            diverges,
        )
    }

    /// `test.ok(bool)`, `test.is(a, b)`, `test.isnt(a, b)`, `test.fail(string)`,
    /// `test.skip(string)` (§14); `test.close(float, float, float)`,
    /// `test.text(string, string)` and `test.bytes(@byte, @byte)` (#187).
    fn test_call(&mut self, name: &ast::Name, args: &[ast::Argument], span: Span) -> Expr {
        let params: Vec<Option<Ty>> = match name.text.as_str() {
            "ok" => vec![Some(Ty::Bool)],
            "is" | "isnt" => vec![None, None],
            "close" => vec![Some(Ty::Float), Some(Ty::Float), Some(Ty::Float)],
            "text" => vec![Some(Ty::Str), Some(Ty::Str)],
            "bytes" => vec![Some(Ty::array(Ty::Byte)), Some(Ty::array(Ty::Byte))],
            "fail" | "skip" | "case" => vec![Some(Ty::Str)],
            // Closes the sub-case `test.case { … }` opened (#809); only the
            // parser's reading of that form writes it.
            "case#end" => Vec::new(),
            other => {
                self.error(
                    name.span,
                    format!("Test capability has no action \"{other}\""),
                );
                return Self::poisoned(span);
            }
        };
        if args.len() != params.len() || args.iter().any(|arg| arg.name.is_some()) {
            let message = format!(
                "test.{}() takes {} positional argument(s)",
                name.text,
                params.len()
            );
            self.error(span, message);
            return Self::poisoned(span);
        }
        let mut values = Vec::new();
        for (arg, param) in args.iter().zip(&params) {
            let value = self.value(&arg.value, Expected::required(param.as_ref()));
            let value = match param {
                Some(ty) => self.coerce(
                    value,
                    ty,
                    arg.value.span,
                    &format!("test.{} argument", name.text),
                ),
                // An assertion argument consumes a successor like any call
                // argument; the intrinsic is specialized for its object (#275).
                None => Self::consume(value),
            };
            values.push(value);
        }
        // `is`/`isnt` compare their operands like `==` (#991): the same type after an untagged
        // literal takes its sibling's, or the call is refused here instead of aborting the run.
        if matches!(name.text.as_str(), "is" | "isnt")
            && let (Some(right), Some(left)) = (values.pop(), values.pop())
        {
            let (left, right) = self.retag_operands(left, right);
            let (lt, rt) = (Self::ty_of(&left).taken(), Self::ty_of(&right).taken());
            if lt != rt && !lt.is_error() && !rt.is_error() && !left.diverges && !right.diverges {
                let message = format!("Cannot compare {} and {}", self.type_name(&lt), self.type_name(&rt));
                self.error(span, message);
                return Self::poisoned(span);
            }
            if lt == rt && !lt.is_error() && !left.diverges && !right.diverges
                && !self.require_comparable(&lt, span)
            {
                return Self::poisoned(span);
            }
            values = vec![left, right];
        }
        let callee = Callee::Test(name.text.clone());
        // `test.case` answers whether its block runs (#809).
        if name.text == "case" {
            return Self::call_result(callee, Arranged { args: values, ..Arranged::default() }, Some(Ty::Bool), false, span, false);
        }
        Self::unit(ExprKind::Call { callee, args: values, order: None, defaulted: Box::default() }, span)
    }

    // ----- доступ к членам -----

    /// `receiver.name` без вызова: поле `self`, case enum, bound action.
    pub(super) fn get(
        &mut self,
        receiver: &ast::Expr,
        name: &ast::Name,
        span: Span,
        expected: Expected<'_>,
    ) -> Expr {
        if let ast::ExprKind::SelfValue = strip_grouping(receiver).kind {
            let available = matches!(
                self.kind,
                Kind::Method | Kind::Successor | Kind::Ctor | Kind::Destroy
            ) || (self.kind == Kind::Closure && self.self_ty.is_some());
            if !available {
                if self.kind == Kind::CapField {
                    self.error(receiver.span, "self is not available inside a view field");
                } else {
                    self.error(
                        receiver.span,
                        "`self` is available only inside object actions",
                    );
                }
                return Self::poisoned(span);
            }
            if let Some(field) = self.own_field(&name.text) {
                let ty = self.field_type(field);
                let kind = if self.kind == Kind::Ctor {
                    ExprKind::PendingField(field)
                } else {
                    ExprKind::Field(field)
                };
                return Self::typed(kind, ty, span);
            }
            if self.kind != Kind::Ctor {
                let target = self.self_expr_value(receiver.span);
                if let Some(bound) = self.bound_action(target, name, expected, true, span) {
                    return bound;
                }
            }
            self.no_field(name);
            return Self::poisoned(span);
        }
        if let Some((id, explicit)) = self.variant_receiver(receiver) {
            return self.variant_construct(id, explicit, name, &[], expected, span);
        }
        // `Light.red`: case enum, если имя не перекрыто локальной привязкой.
        if let Some(id) = self.enum_receiver(receiver) {
            let decl = &self.reg.enums[id.0];
            return match decl.cases.iter().position(|case| *case == name.text) {
                Some(case) => Self::typed(ExprKind::EnumCase { ty: id, case }, Ty::Enum(id), span),
                None => {
                    let message = format!("Enum \"{}\" has no case \"{}\"", decl.name, name.text);
                    self.error(name.span, message);
                    Self::poisoned(span)
                }
            };
        }
        if let ast::ExprKind::Name(space) = &strip_grouping(receiver).kind
            && !self.has_local(&space.text) {
                if let Some(id) = self.reg.find_qualified_const(self.module, &space.text, &name.text) {
                    return self.const_value(id, span);
                }
                if self.reg.is_namespace(self.module, &space.text) {
                    let message = self
                        .reg
                        .refused_qualified(self.module, &space.text, &name.text)
                        .unwrap_or_else(|| {
                            format!(
                                "\"{}.{}\" is not a value; call it or use it as a type",
                                space.text, name.text
                            )
                        });
                    self.error(span, message);
                    return Self::poisoned(span);
                }
                if self.reg.find_type(self.module, &space.text).is_some() {
                    let message =
                        format!("Type \"{}\" has no member \"{}\"", space.text, name.text);
                    self.error(span, message);
                    return Self::poisoned(span);
                }
            }
        let target = self.value(receiver, Expected::Free);
        let target_ty = Self::ty_of(&target).taken();
        match &target_ty {
            Ty::Object(object, _) => {
                let object = *object;
                if let Some(bound) = self.bound_action(target, name, expected, false, span) {
                    return bound;
                }
                if self.reg.objects[object.0]
                    .fields
                    .iter()
                    .any(|field| field.name == name.text)
                {
                    let message = format!(
                        "Field \"{}\" of object \"{}\" is private; call an action instead",
                        name.text,
                        self.type_name(&target_ty)
                    );
                    self.error(name.span, message);
                } else {
                    let message = format!(
                        "Object \"{}\" has no action \"{}\"",
                        self.type_name(&target_ty),
                        name.text
                    );
                    self.error(name.span, message);
                }
                Self::poisoned(span)
            }
            Ty::Role(role, role_args) => {
                let (role, role_args) = (*role, role_args.clone());
                let actions: Vec<(usize, ActionTy)> = self
                    .reg
                    .role_actions(&target_ty)
                    .into_iter()
                    .enumerate()
                    .filter(|(_, (action, _, _, variadic, _))| *action == name.text && !variadic)
                    .map(|(slot, (_, params, result, _, is_async))| {
                        (
                            slot,
                            ActionTy {
                                is_async,
                                params,
                                result,
                                written: true,
                            },
                        )
                    })
                    .filter(|(_, ty)| match expected.ty() {
                        Some(Ty::Action(want)) => ty == &**want,
                        _ => true,
                    })
                    .collect();
                match actions.as_slice() {
                    [(slot, ty)] => Self::typed(
                        ExprKind::BoundRoleAction {
                            receiver: Box::new(Self::consume(target)),
                            role,
                            slot: *slot,
                        },
                        Ty::Action(Box::new(ty.clone())),
                        span,
                    ),
                    [] => {
                        let message = format!(
                            "Role \"{}\" has no action \"{}\"",
                            self.type_name(&Ty::Role(role, role_args)),
                            name.text
                        );
                        self.error(name.span, message);
                        Self::poisoned(span)
                    }
                    _ => {
                        let message = format!(
                            "Bound action \"{}\" is overloaded; an exact action type must select one",
                            name.text
                        );
                        self.error(span, message);
                        Self::poisoned(span)
                    }
                }
            }
            Ty::Error => Self::poisoned(span),
            other => {
                let message = format!(
                    "Value of type {} has no member \"{}\"",
                    self.type_name(other),
                    name.text
                );
                self.error(name.span, message);
                Self::poisoned(span)
            }
        }
    }

    fn self_expr_value(&self, span: Span) -> Expr {
        let ty = self.self_ty.clone().expect("checked by the caller");
        Self::typed(ExprKind::SelfValue, ty, span)
    }

    /// `Color` или `ns.Color` как receiver case enum.
    pub(super) fn enum_receiver(
        &mut self,
        receiver: &ast::Expr,
    ) -> Option<crate::analysis::ty::EnumId> {
        match &strip_grouping(receiver).kind {
            ast::ExprKind::Name(name) if !self.has_local(&name.text) => {
                self.enum_named(&name.text)
            }
            ast::ExprKind::Get { object, name } => match &strip_grouping(object).kind {
                ast::ExprKind::Name(space) if !self.has_local(&space.text) => {
                    match self
                        .reg
                        .find_qualified(self.module, &space.text, &name.text)
                    {
                        Some(TypeRef::Enum(id)) => Some(id),
                        _ => None,
                    }
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// `receiver.action` как значение (§8.10.1): перегрузку выбирает
    /// ожидаемый тип action; приватные действия значениями не бывают.
    fn bound_action(
        &mut self,
        target: Expr,
        name: &ast::Name,
        expected: Expected<'_>,
        on_self: bool,
        span: Span,
    ) -> Option<Expr> {
        let Ty::Object(object, type_args) = Self::ty_of(&target).taken() else {
            return None;
        };
        let info = &self.reg.objects[object.0];
        let env: Vec<(ParamId, Ty)> = info
            .params
            .iter()
            .copied()
            .zip(type_args.iter().cloned())
            .collect();
        let candidates: Vec<(usize, ActionTy, bool)> = info
            .methods_named(&name.text)
            .iter().copied()
            .filter(|index| !info.methods[*index].successor && !info.methods[*index].variadic)
            .map(|index| {
                let method = &info.methods[index];
                (
                    index,
                    ActionTy {
                        is_async: method.is_async,
                        params: method.params.iter().map(|(_, ty)| ty.subst(&env)).collect(),
                        result: Ty::subst_result(method.result.as_ref(), &env),
                        // Written only when an action type is expected here (§18.5).
                        written: matches!(expected.ty(), Some(Ty::Action(want)) if want.written),
                    },
                    method.hidden,
                )
            })
            .collect();
        if candidates.is_empty() {
            return None;
        }
        let chosen: Vec<&(usize, ActionTy, bool)> = match expected.ty() {
            Some(Ty::Action(want)) => candidates
                .iter()
                .filter(|(_, ty, _)| ty == &**want)
                .collect(),
            _ => candidates.iter().collect(),
        };
        let (method, ty, hidden) = match chosen.as_slice() {
            [one] => (*one).clone(),
            [] => {
                let message = format!(
                    "No action \"{}\" matches the expected action type",
                    name.text
                );
                self.error(span, message);
                return Some(Self::poisoned(span));
            }
            _ => {
                let message = format!(
                    "Bound action \"{}\" is overloaded; an exact action type must select one",
                    name.text
                );
                self.error(span, message);
                return Some(Self::poisoned(span));
            }
        };
        if hidden && !on_self {
            let message = format!("Hidden action \"{}\" cannot be used as a value", name.text);
            self.error(name.span, message);
            return Some(Self::poisoned(span));
        }
        self.check_atomic_comparison(object, &type_args, &name.text, span);
        Some(Self::typed(
            ExprKind::BoundAction {
                receiver: Box::new(Self::consume(target)),
                object,
                method,
            },
            Ty::Action(Box::new(ty)),
            span,
        ))
    }

    // ----- анонимные действия -----

    /// `(a is int) is int { … }`: значение с захваченными привязками (§8.10.2).
    pub(super) fn closure(
        &mut self,
        is_async: bool,
        params: &[ast::Param],
        result: &ast::ActionResult,
        body: &ast::Block,
        span: Span,
    ) -> Expr {
        let mut param_types = Vec::new();
        for param in params {
            if param.variadic {
                self.error(
                    param.span,
                    "Anonymous actions cannot declare variadic parameters",
                );
            }
            param_types.push(self.resolve_type(&param.ty));
        }
        let result_ty = match result {
            ast::ActionResult::Void(_) => None,
            ast::ActionResult::Type(ty) => Some(self.resolve_type(ty)),
        };
        let (mut visible, mut inherited) = self.outer_view();
        let has_index_receiver = !self.index_receivers.is_empty() || self.inherited_index_receiver;
        if let Some(receiver) = self.index_receivers.last() {
            let ExprKind::Local(local) = receiver.kind else { unreachable!("bound subscript receiver") };
            // This alias cannot be written in source or collide with generated locals.
            // local()/resolve_captures() capture it lazily, including across nested actions.
            visible.insert("$index_receiver".into(), (local, Self::ty_of(receiver)));
            inherited.remove("$index_receiver");
        }
        let mut constants = HashMap::new();
        for name in visible.keys().chain(inherited.keys()) {
            if let Some(value) = self.constant_binding(name) { constants.insert(name.clone(), value); }
        }
        let outer = Outer {
            constants,
            visible,
            inherited,
            self_ty: if matches!(
                self.kind,
                Kind::Method | Kind::Successor | Kind::Destroy | Kind::Closure
            ) {
                self.self_ty.clone()
            } else {
                None
            },
        };
        let (object, self_ty, module) = (self.object, outer.self_ty.clone(), self.module);
        let (generics, bound) = (self.generics.clone(), self.bound.clone());
        let checked = {
            let mut inner = Checker::new(&mut *self.reg, Kind::Closure, object, result_ty.clone());
            // A closure in a parameter's default sees the declaring object's
            // type parameters as the default does (#1294).
            inner.generics = generics;
            inner.bound = bound;
            // `new` moved the registry to the object's module, or to the
            // entry module for a default re-checked at a call: the body's
            // names are this module's (#1294).
            inner.module = module;
            inner.reg.set_module(module);
            inner.self_ty = self_ty;
            inner.outer = Some(outer);
            inner.is_async = is_async;
            inner.inherited_index_receiver = has_index_receiver;
            let mut locals = Vec::new();
            for (param, ty) in params.iter().zip(&param_types) {
                locals.push(inner.declare(&param.name, ty.clone(), false));
            }
            let block = inner.body(body, "<anonymous>");
            let captures = std::mem::take(&mut inner.captures);
            let pending = std::mem::take(&mut inner.pending_captures);
            let body = inner.finish(BodyOwner::Closure, locals, block, span);
            (body, captures, pending)
        };
        self.reg.set_module(self.module);
        let (body, mut captures, pending) = checked;
        self.resolve_captures(&mut captures, pending);
        // #1570: capturing the element uses the enclosing shorthand binding.
        if captures.iter().any(|(outer, _)| self.locals[outer.0].name == "$")
            && let Some(uses) = self.element_uses.last_mut()
        {
            *uses += 1;
        }
        let ty = Ty::Action(Box::new(ActionTy {
            is_async,
            params: param_types,
            result: result_ty,
            written: true,
        }));
        Self::typed(
            ExprKind::Closure {
                body: Box::new(body),
                captures,
            },
            ty,
            span,
        )
    }

    /// `T(x)`: приведение одного значения (§6.6.1); `rat(n, d)` — конструктор.
    pub(super) fn primitive_cast(
        &mut self,
        target: &str,
        args: &[ast::Argument],
        span: Span,
    ) -> Expr {
        if target == "rat" {
            let [numerator, denominator] = args else {
                self.error(span, "`rat(...)` takes a numerator and a denominator");
                return Self::poisoned(span);
            };
            if numerator.name.is_some() || denominator.name.is_some() {
                self.error(span, "`rat(...)` takes positional arguments only");
                return Self::poisoned(span);
            }
            let mut parts = Vec::new();
            for arg in [numerator, denominator] {
                // An `int` or a `byte`: each keeps its own type (#1554).
                let value = self.value(&arg.value, Expected::Hint(&Ty::Int));
                let ty = Self::ty_of(&value).taken();
                if !matches!(ty, Ty::Int | Ty::Byte | Ty::Error) {
                    let message = format!(
                        "rat() arguments must be int or byte, got {}",
                        self.type_name(&ty)
                    );
                    self.error(arg.value.span, message);
                }
                parts.push(value);
            }
            let denominator = parts.pop().expect("two parts");
            let numerator = parts.pop().expect("two parts");
            return Self::typed(
                ExprKind::RatNew {
                    numerator: Box::new(numerator),
                    denominator: Box::new(denominator),
                },
                Ty::Rat,
                span,
            );
        }
        let [arg] = args else {
            self.error(
                span,
                format!("`{target}(...)` takes exactly one positional argument"),
            );
            return Self::poisoned(span);
        };
        if arg.name.is_some() || matches!(arg.value.kind, ast::ExprKind::Unpack { .. }) {
            self.error(
                arg.span,
                format!("`{target}(...)` takes exactly one positional argument"),
            );
            return Self::poisoned(span);
        }
        let value = self.value(&arg.value, Expected::Free);
        let cast = match target {
            "int" => CastTarget::Int,
            "byte" => CastTarget::Byte,
            "float" => CastTarget::Float,
            "char" => CastTarget::Char,
            _ => CastTarget::Str,
        };
        self.convert(value, cast, arg.value.span, None, span)
    }
}

/// Тип параметра для аргумента `index` (или по имени).
fn param_hint(shape: &Shape, index: usize, name: Option<&str>) -> Option<Ty> {
    if let Some(name) = name {
        return shape
            .params
            .iter()
            .find(|(param, _)| param == name)
            .map(|(_, ty)| ty.clone());
    }
    if shape.in_tail(index, None) {
        return match &shape.params.last()?.1 {
            Ty::Array(element) => Some((**element).clone()),
            _ => None,
        };
    }
    shape.params.get(index).map(|(_, ty)| ty.clone())
}

fn mentions_any(ty: &Ty) -> bool {
    match ty {
        Ty::Any => true,
        Ty::Array(inner) => mentions_any(inner),
        Ty::Map(key, value) => mentions_any(key) || mentions_any(value),
        _ => false,
    }
}
