//! Проверки потока по THIR (после типизации).
//!
//! **Обязательство successor (§11.1).** Каждое значение `^C`, созданное
//! вызовом, получает своё обязательство. Привязки разделяют обязательство
//! значения (алиасы), погашает его явный узел `Take` (receiver, аргумент,
//! возврат, rebind, привязка поля, агрегат, `throw`). Отброшенный оператор с
//! непогашенным значением, привязка, покидающая область с непогашенным
//! значением, перезапись такой привязки и `return` с непогашенными
//! обязательствами — ошибки. В точке слияния обязательство непогашено, если
//! оно непогашено хоть на одном пути; тело цикла может не выполниться, поэтому
//! погашение внутри тела не снимает внешнее обязательство. `throw` и `panic`
//! вправе бросить обязательства: действие не завершилось успешно.
//!
//! **Future async successor (#754).** Вызов async successor даёт
//! `Future<^C>` с новым обязательством; привязки держат его так же, `await`
//! гасит его и даёт результату своё, передача (аргумент, поле, агрегат,
//! возврат, `spawn`) уносит его, явный `cancel()` гасит. `done()` и
//! `cancelled()` только читают.
//!
//! **Dropped Future (#1194).** An async call is lazy: its body runs only when the Future is awaited or spawned. An
//! expression statement whose value is a Future made by a call drops it, so the body never runs: an error. Only
//! that explicit drop is refused: a binding that is never used, a Future handed on, returned or stored, the result
//! of `spawn` (the task already runs) and `cancel()` (the same Future) are not. A successor's Future keeps its
//! obligation error above.
//!
//! **`try` (#1215).** Обработчик начинается из состояния входа в `try` без
//! тех обязательств входа, что погашены `await` до каждой точки тела, где
//! оно может отказать: `await` гасит Future и тогда, когда тот отказывает.
//! Иное погашение в теле (`Take`, передача, `cancel()`, вызов
//! значения-действия) для обработчика не считается: операция, уносящая
//! значение, могла и не состояться, а отказать — следующий операнд.
//!
//! **Значения-действия (§11.1, #322, #324).** Анонимное действие несёт
//! непогашенные обязательства тех захваченных привязок, которые его тело
//! использует на всех нормальных путях (повторный тихий проход тела с
//! засеянными захватами), транзитивно через захваченные замыкания; bound
//! action (`receiver.action` без вызова) — обязательства получателя: его
//! внешний `Take` только приводит `^C` к `C`. Создание и локальная привязка
//! их не гасят; гасит вызов значения-действия, а возврат, аргумент, элемент
//! агрегата и поле передают их вместе с ним, как `Take` для `^C`. Передача —
//! не исполнение: принявший код не обязан вызвать действие, как и принявший
//! `^C` — использовать его. Прямой вызов `receiver.action()` гасит получателя
//! сразу, как прежде.
//!
//! **Поля конструктора (§11.3).** Поле, не связанное ни на одном пути к концу
//! конструктора, — ошибка; связанное не на всех путях проверяется во время
//! исполнения. Чтение `self.field` до связывания на всех путях — ошибка.

use std::collections::BTreeSet;

use super::registry::{CtorShape, Registry};
use super::thir::{
    ArrayPart, Block, Body, BodyOwner, Builtin, Callee, CastPart, Coercion, Expr, ExprKind, Fallback, MapEntry,
    LocalId, Source, Stmt, StmtKind,
};
use super::ty::Ty;
use crate::source::Span;

type Obligations = BTreeSet<u32>;

/// Связано ли поле строящегося объекта.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Bound {
    No,
    Maybe,
    Yes,
}

impl Bound {
    fn meet(self, other: Bound) -> Bound {
        if self == other { self } else { Bound::Maybe }
    }
}

#[derive(Clone, Debug)]
struct State {
    /// Непогашенные обязательства.
    pending: Obligations,
    /// Обязательства значения каждой локальной.
    holds: Holds,
    fields: Vec<Bound>,
}

/// Обязательства значений локальных — только у тех, что их держат (#50):
/// состояние копируется на каждом ветвлении, поэтому его размер — то, что
/// держится, а не число локальных функции.
#[derive(Clone, Debug, Default)]
struct Holds(std::collections::BTreeMap<usize, Obligations>);

static NO_OBLIGATIONS: Obligations = Obligations::new();

impl Holds {
    fn get(&self, local: usize) -> &Obligations {
        self.0.get(&local).unwrap_or(&NO_OBLIGATIONS)
    }

    fn set(&mut self, local: usize, held: Obligations) {
        if held.is_empty() {
            self.0.remove(&local);
        } else {
            self.0.insert(local, held);
        }
    }
}

impl State {
    /// #1216: the join of a branching expression's arms and the obligations its value carries. An obligation stays
    /// in the value only if every arm that ends with it pending carries it in its own value: on an arm where a binding
    /// still holds it, consuming the value does not consume it (`await if c { a; } else { b; }` discharges neither
    /// `a` nor `b`). One an arm created for its value is pending on that arm only, and stays.
    fn merged(states: Vec<State>, carried: Vec<Obligations>) -> Option<(State, Obligations)> {
        let mut value: Obligations = carried.iter().flatten().copied().collect();
        value.retain(|ob| states.iter().zip(&carried).all(|(state, own)| !state.pending.contains(ob) || own.contains(ob)));
        Some((State::join(states)?, value))
    }

    fn join(states: Vec<State>) -> Option<State> {
        let mut iter = states.into_iter();
        let mut merged = iter.next()?;
        for state in iter {
            merged.pending.extend(state.pending);
            for (local, other) in state.holds.0 {
                merged.holds.0.entry(local).or_default().extend(other);
            }
            for (field, other) in merged.fields.iter_mut().zip(state.fields) {
                *field = field.meet(other);
            }
        }
        Some(merged)
    }
}

/// Активный цикл: состояния выходов.
struct LoopFrame {
    /// Глубина областей при входе в тело.
    depth: usize,
    exits: Vec<State>,
    /// Состояния `next` и конца итерации (для `for` — тоже выходы).
    continues: Vec<State>,
}

struct Flow<'r, 'a> {
    reg: &'r mut Registry<'a>,
    module: usize,
    body: &'r Body,
    next_obligation: u32,
    /// Локальные открытых областей (внешние раньше).
    scopes: Vec<Vec<LocalId>>,
    /// `defer` открытых областей.
    defers: Vec<Vec<&'r Expr>>,
    loops: Vec<LoopFrame>,
    /// Объект строящегося конструктора.
    ctor_object: Option<super::ty::ObjectId>,
    /// Тихий проход тела замыкания (#322): без сообщений; обязательства на
    /// нормальных выходах (`return` и конец тела) собираются в `exits`.
    silent: bool,
    exits: Vec<Obligations>,
    /// While a `defer` runs: every exit runs it again (#997), so its own
    /// errors are reported once.
    deferring: bool,
    /// For each run of defers in progress, the scope depth it started at (#1247): an exit inside them may only run
    /// defers of scopes opened inside them, never the ones being run.
    running: Vec<usize>,
    defer_errors: Vec<(Span, String)>,
    /// #1215: the `try` bodies being walked, innermost last: the obligations pending at the entry of each and those
    /// of them still pending at some point of its body that can fail. A handler starts from the entry without the
    /// entry's obligations that every such point had discharged.
    failing: Vec<Failing>,
}

/// A `try` body being walked (#1215).
struct Failing {
    /// Pending when the body starts.
    entry: Obligations,
    /// Entry obligations pending at some point of the body that can fail.
    pending: Obligations,
    /// Entry obligations the body discharged other than by `await`: a `Take` discharges its value before the
    /// call or aggregate that takes it exists, and a later operand can still fail, so these count as pending at
    /// every point after.
    other: Obligations,
    /// Whether the body has a point that can fail.
    seen: bool,
}

/// Проверки потока одного тела; ошибки — в `reg`.
pub(super) fn check(reg: &mut Registry<'_>, body: &Body) {
    let (fields, ctor_object) = initial_fields(reg, &body.owner);
    let mut flow = Flow {
        module: body.module,
        reg,
        body,
        next_obligation: 0,
        scopes: vec![body.params.clone()],
        defers: vec![Vec::new()],
        loops: Vec::new(),
        ctor_object,
        silent: false,
        exits: Vec::new(),
        deferring: false,
        running: Vec::new(),
        defer_errors: Vec::new(),
        failing: Vec::new(),
    };
    let mut state = State {
        pending: Obligations::new(),
        holds: Holds::default(),
        fields,
    };
    let result = flow.block_inner(&body.block, body.returns_value, &mut state, false);
    if let Some(returned) = result {
        // Нормальный конец тела: `defer` корня засчитываются, затем возврат.
        flow.run_defers(&mut state);
        flow.check_return(&state, &returned, body.span);
        if flow.ctor_object.is_some() {
            flow.check_fields_complete(&state, body.span);
        }
    }
}

/// Литеральное условие `true`/`false`: другая ветвь не исполняется.
fn literal(expr: &Expr) -> Option<bool> {
    match &expr.kind {
        ExprKind::Constant(super::thir::Constant::Bool(value)) => Some(*value),
        _ => None,
    }
}

/// `Future<^C>`: результат вызова async successor несёт его обязательство до
/// `await` (#754).
fn successor_future(ty: Option<&Ty>) -> bool {
    matches!(ty, Some(Ty::Future(Some(inner))) if inner.is_successor())
}

/// Передача уносит обязательства значения: значения-действия (#322) и
/// `Future<^C>`, в том числе под приведением к роли или `any` (#754).
fn carries(expr: &Expr) -> bool {
    if matches!(expr.ty, Some(Ty::Action(_))) {
        return true;
    }
    let mut value = expr;
    while let ExprKind::Coerce { coercion, value: inner } = &value.kind {
        if *coercion == Coercion::Take {
            break;
        }
        value = inner;
    }
    successor_future(value.ty.as_ref())
}

fn initial_fields(
    reg: &Registry<'_>,
    owner: &BodyOwner,
) -> (Vec<Bound>, Option<super::ty::ObjectId>) {
    let BodyOwner::Ctor { object, ctor } = owner else {
        return (Vec::new(), None);
    };
    let info = &reg.objects[object.0];
    let listed: Vec<usize> = match &info.ctors[*ctor].shape {
        CtorShape::Shorthand { fields, .. } => fields.clone(),
        CtorShape::Full { .. } => Vec::new(),
    };
    let fields = info
        .fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            if field.default.is_some() || listed.contains(&index) {
                Bound::Yes
            } else {
                Bound::No
            }
        })
        .collect();
    (fields, Some(*object))
}

impl<'r> Flow<'r, '_> {
    fn error(&mut self, span: Span, message: impl Into<String>) {
        if self.silent {
            return;
        }
        let message = message.into();
        if self.deferring {
            let key = (span, message.clone());
            if self.defer_errors.contains(&key) {
                return;
            }
            self.defer_errors.push(key);
        }
        self.reg.set_module(self.module);
        self.reg.error(span, message);
    }

    /// Обязательство уже сообщено: снять его, чтобы не повторять. Тихий
    /// проход не снимает — иначе сообщённое выглядело бы использованным.
    fn reported(&self, state: &mut State, obligations: impl IntoIterator<Item = u32>) {
        if !self.silent {
            for ob in obligations {
                state.pending.remove(&ob);
            }
        }
    }

    /// Какие обязательства захватов несёт замыкание: те, что тело гасит на
    /// всех нормальных путях. Тело уже проверено само; здесь — тихий проход,
    /// где каждая захваченная привязка с непогашенным обязательством держит
    /// своё (§11.1, #322).
    fn closure_carries(
        &mut self,
        body: &Body,
        captures: &[(LocalId, LocalId)],
        state: &State,
    ) -> Obligations {
        let seeded: Vec<(LocalId, Obligations)> = captures
            .iter()
            .map(|(outer, inner)| {
                (*inner, state.holds.get(outer.0).intersection(&state.pending).copied().collect())
            })
            .filter(|(_, outer): &(LocalId, Obligations)| !outer.is_empty())
            .collect();
        if seeded.is_empty() {
            return Obligations::new();
        }
        let mut inner = Flow {
            reg: &mut *self.reg,
            module: body.module,
            body,
            next_obligation: 0,
            scopes: vec![body.params.clone()],
            defers: vec![Vec::new()],
            loops: Vec::new(),
            ctor_object: None,
            silent: true,
            exits: Vec::new(),
            deferring: false,
            running: Vec::new(),
            defer_errors: Vec::new(),
            failing: Vec::new(),
        };
        let mut start = State {
            pending: Obligations::new(),
            holds: Holds::default(),
            fields: Vec::new(),
        };
        let mut seeds = Vec::new();
        for (local, outer) in seeded {
            let ob = inner.fresh();
            start.pending.insert(ob);
            start.holds.set(local.0, Obligations::from([ob]));
            seeds.push((ob, outer));
        }
        if let Some(returned) = inner.block_inner(&body.block, body.returns_value, &mut start, false) {
            inner.run_defers(&mut start);
            inner.exits.push(start.pending.difference(&returned).copied().collect());
        }
        let exits = inner.exits;
        let mut carried = Obligations::new();
        for (seed, outer) in seeds {
            if exits.iter().all(|pending| !pending.contains(&seed)) {
                carried.extend(outer);
            }
        }
        carried
    }

    fn fresh(&mut self) -> u32 {
        self.next_obligation += 1;
        self.next_obligation
    }

    fn local_name(&self, local: LocalId) -> &str {
        &self.body.locals[local.0].name
    }

    /// Обязательства, которые держат локальные областей `..depth` (и `except`).
    fn held_outside(&self, state: &State, depth: usize) -> Obligations {
        let mut held = Obligations::new();
        for scope in &self.scopes[..depth] {
            for local in scope {
                held.extend(state.holds.get(local.0).iter().copied());
            }
        }
        held
    }

    fn held_by_any(&self, state: &State, obligations: &Obligations) -> bool {
        self.scopes
            .iter()
            .flatten()
            .any(|local| !state.holds.get(local.0).is_disjoint(obligations))
    }

    /// Непогашенные обязательства привязок областей `depth..` не должны их
    /// пережить (кроме значения `kept`). Как Perl, называется самая поздняя
    /// привязка.
    fn check_scopes(&mut self, state: &mut State, depth: usize, kept: &Obligations, span: Span) {
        // Обычно привязки области ничего не держат: тогда внешние области не
        // перебираются, и выход из области стоит её размера, а не функции (#239).
        let mut locals: Vec<LocalId> = self.scopes[depth..]
            .iter()
            .flatten()
            .copied()
            .filter(|local| !state.holds.get(local.0).is_empty())
            .collect();
        if locals.is_empty() {
            return;
        }
        let outer = self.held_outside(state, depth);
        locals.sort_by_key(|local| std::cmp::Reverse(local.0));
        for local in locals {
            let leaking: Obligations = state.holds.get(local.0)
                .iter()
                .copied()
                .filter(|ob| {
                    state.pending.contains(ob) && !outer.contains(ob) && !kept.contains(ob)
                })
                .collect();
            if !leaking.is_empty() {
                let message = if matches!(self.body.locals[local.0].ty, Ty::Action(_)) {
                    // Значение-действие несёт обязательство: назвать его и,
                    // если есть, привязку самого successor.
                    let successor = self.scopes.iter().flatten().rev().find(|other| {
                        !matches!(self.body.locals[other.0].ty, Ty::Action(_))
                            && !state.holds.get(other.0).is_disjoint(&leaking)
                    });
                    match successor {
                        Some(successor) => format!(
                            "Successor action result must be used; \"{}\" is carried by action value \"{}\", which can leave scope without being called, returned, passed or stored",
                            self.local_name(*successor),
                            self.local_name(local)
                        ),
                        None => format!(
                            "Successor action result must be used; action value \"{}\" carries it and can leave scope without being called, returned, passed or stored",
                            self.local_name(local)
                        ),
                    }
                } else {
                    format!(
                        "Successor action result must be used; binding \"{}\" can leave scope without consumption",
                        self.local_name(local)
                    )
                };
                // Место — сама привязка, а не выход из области (#272).
                let declared = self.body.locals[local.0].span;
                self.error(if declared.is_empty() { span } else { declared }, message);
                // Одно сообщение на обязательство.
                self.reported(state, leaking);
            }
        }
    }

    fn check_return(&mut self, state: &State, returned: &Obligations, span: Span) {
        let mut state = state.clone();
        self.check_scopes(&mut state, 0, returned, span);
    }

    fn check_fields_complete(&mut self, state: &State, span: Span) {
        let Some(object) = self.ctor_object else {
            return;
        };
        if let Some(field) = state.fields.iter().position(|bound| *bound == Bound::No) {
            let info = &self.reg.objects[object.0];
            let message = format!(
                "Object \"{}\" field \"{}\" was not initialized",
                info.name, info.fields[field].name
            );
            self.error(span, message);
        }
    }

    /// Отброшенное значение с непогашенным обязательством, которое не держит
    /// привязка, — ошибка.
    fn discard(&mut self, state: &mut State, value: &Obligations, span: Span) {
        let pending: Obligations = value.intersection(&state.pending).copied().collect();
        if !pending.is_empty() && !self.held_by_any(state, &pending) {
            self.error(span, "Successor action result must be used");
            self.reported(state, pending);
        }
    }

    /// #1194: an expression statement that drops a Future made by a call. The call is lazy, so its body would never
    /// run. `spawn` is not a call (its task runs) and `cancel()` is a builtin that gives back the same Future; a
    /// successor's Future is refused by [`Flow::discard`] already.
    fn dropped_future(&mut self, expr: &Expr) {
        let call = match &expr.kind {
            ExprKind::Call { callee, .. } => !matches!(callee, Callee::Builtin { .. }),
            ExprKind::CallValue { .. } => true,
            _ => false,
        };
        if call && matches!(expr.ty, Some(Ty::Future(_))) && !successor_future(expr.ty.as_ref()) {
            self.error(
                expr.span,
                "Future result must be used: an async call runs only when its Future is awaited or spawned, so this one would never run; await it, spawn it, return it, pass it on or store it",
            );
        }
    }

    // ----- блоки и операторы -----

    /// Блок с новой областью; `None` — управление ушло.
    fn block(&mut self, block: &'r Block, want: bool, state: &mut State) -> Option<Obligations> {
        self.block_inner(block, want, state, true)
    }

    fn block_inner(
        &mut self,
        block: &'r Block,
        want: bool,
        state: &mut State,
        scoped: bool,
    ) -> Option<Obligations> {
        if scoped {
            self.scopes.push(Vec::new());
            self.defers.push(Vec::new());
        }
        let mut value = Some(Obligations::new());
        let count = block.stmts.len();
        for (index, stmt) in block.stmts.iter().enumerate() {
            let last = index + 1 == count;
            match self.stmt(stmt, want && last, state) {
                Some(result) => {
                    if last {
                        value = Some(result);
                    }
                }
                None => {
                    // Мёртвый код после ухода управления: уже проверен типами.
                    value = None;
                    break;
                }
            }
        }
        if scoped {
            if let Some(kept) = &value {
                let kept = if want {
                    kept.clone()
                } else {
                    Obligations::new()
                };
                self.run_defers(state);
                let depth = self.scopes.len() - 1;
                self.check_scopes(state, depth, &kept, block.span);
            }
            self.scopes.pop();
            self.defers.pop();
        }
        value.map(|kept| if want { kept } else { Obligations::new() })
    }

    /// `defer` области засчитываются при её выходе (§11.1).
    fn run_defers(&mut self, state: &mut State) {
        let depth = self.defers.len().saturating_sub(1);
        self.run_defers_from(depth, state);
    }

    /// `defer` областей `depth..`, внутренние раньше: так их исполняет выход
    /// `return`, `next` и `last` из этих областей (#997).
    fn run_defers_from(&mut self, depth: usize, state: &mut State) {
        let defers: Vec<&'r Expr> = self.defers[depth.min(self.defers.len())..]
            .iter()
            .rev()
            .flat_map(|scope| scope.iter().rev().copied())
            .collect();
        // #1246 refuses every exit that would leave a running defer; were one to get through, this run would include
        // the defer being run and recurse without end, so it is an internal error instead (#1247).
        assert!(
            self.running.last().is_none_or(|&floor| depth >= floor),
            "internal error: an exit inside a defer runs the defers being run (#1247)"
        );
        let deferring = std::mem::replace(&mut self.deferring, true);
        self.running.push(self.defers.len());
        for defer in defers {
            if let Some(value) = self.expr(defer, false, state) {
                self.discard(state, &value, defer.span);
            }
        }
        self.running.pop();
        self.deferring = deferring;
    }

    /// Оператор; `None` — управление ушло.
    fn stmt(&mut self, stmt: &'r Stmt, want: bool, state: &mut State) -> Option<Obligations> {
        match &stmt.kind {
            StmtKind::Let { local, value, .. } => {
                let held = self.expr(value, true, state)?;
                state.holds.set(local.0, held.clone());
                if let Some(scope) = self.scopes.last_mut() {
                    scope.push(*local);
                }
                Some(held)
            }
            StmtKind::Expr(expr) => {
                let value = self.expr(expr, want, state)?;
                if !want {
                    self.discard(state, &value, expr.span);
                    self.dropped_future(expr);
                    return Some(Obligations::new());
                }
                Some(value)
            }
            StmtKind::Guarded { condition, stmt } => {
                self.expr(condition, true, state)?;
                match literal(condition) {
                    Some(true) => {
                        self.stmt(stmt, false, state)?;
                        return Some(Obligations::new());
                    }
                    Some(false) => return Some(Obligations::new()),
                    None => {}
                }
                let mut taken = state.clone();
                let after = self.stmt(stmt, false, &mut taken).map(|_| taken);
                let mut arms = vec![state.clone()];
                arms.extend(after);
                *state = State::join(arms).expect("the skipped path is live");
                Some(Obligations::new())
            }
            StmtKind::Return(value) => {
                let returned = match value {
                    Some(value) => self.expr(value, true, state)?,
                    None => Obligations::new(),
                };
                // The `defer`s of every scope the return leaves run first (#997).
                let mut leaving = state.clone();
                self.run_defers_from(0, &mut leaving);
                self.check_return(&leaving, &returned, stmt.span);
                if self.silent {
                    self.exits.push(leaving.pending.difference(&returned).copied().collect());
                }
                None
            }
            StmtKind::Confirm {
                condition,
                fallback,
            } => {
                self.expr(condition, true, state)?;
                let mut failed = state.clone();
                match fallback {
                    Some(Fallback::Throw(value) | Fallback::Panic(value)) => {
                        if self.expr(value, true, &mut failed).is_some() {
                            self.can_fail(&failed);
                        }
                    }
                    None => self.can_fail(&failed),
                }
                Some(Obligations::new())
            }
            StmtKind::Throw(value) => {
                if self.expr(value, true, state).is_some() {
                    self.can_fail(state);
                }
                None
            }
            StmtKind::Rethrow => {
                self.can_fail(state);
                None
            }
            StmtKind::BindField { field, value } | StmtKind::StageField { field, value } => {
                self.transfer(value, state)?;
                if let Some(bound) = state.fields.get_mut(*field) {
                    *bound = Bound::Yes;
                }
                Some(Obligations::new())
            }
            StmtKind::Rebind { local, value } => {
                let new = self.expr(value, true, state)?;
                // Перезапись не гасит прежнее значение, если его не держит алиас.
                let old: Obligations = state.holds.get(local.0)
                    .intersection(&state.pending)
                    .copied()
                    .collect();
                if !old.is_empty() {
                    let others = self
                        .scopes
                        .iter()
                        .flatten()
                        .filter(|other| **other != *local)
                        .any(|other| !state.holds.get(other.0).is_disjoint(&old));
                    if !others {
                        let message = format!(
                            "Successor action result must be used; binding \"{}\" can leave scope without consumption",
                            self.local_name(*local)
                        );
                        self.error(stmt.span, message);
                        self.reported(state, old);
                    }
                }
                state.holds.set(local.0, new);
                Some(Obligations::new())
            }
            StmtKind::Defer(value) => {
                // Сам `defer` ничего не вычисляет; выражение — при выходе области.
                if let Some(scope) = self.defers.last_mut() {
                    scope.push(value);
                }
                Some(Obligations::new())
            }
            StmtKind::Next => {
                self.loop_jump(state, stmt.span, None);
                None
            }
            StmtKind::Last(value) => {
                let kept = match value {
                    Some(value) => self.expr(value, true, state)?,
                    None => Obligations::new(),
                };
                self.loop_jump(state, stmt.span, Some(kept));
                None
            }
        }
    }

    /// `next`/`last`: обязательства итерации гасятся до перехода.
    fn loop_jump(&mut self, state: &State, span: Span, last: Option<Obligations>) {
        let Some(depth) = self.loops.last().map(|frame| frame.depth) else {
            return;
        };
        let mut jumped = state.clone();
        let kept = last.clone().unwrap_or_default();
        // The `defer`s of the scopes the jump leaves run first (#997).
        self.run_defers_from(depth, &mut jumped);
        self.check_scopes(&mut jumped, depth, &kept, span);
        let frame = self.loops.last_mut().expect("checked above");
        if last.is_some() {
            frame.exits.push(jumped);
        } else {
            frame.continues.push(jumped);
        }
    }

    // ----- выражения -----

    /// Обязательства значения выражения; `None` — управление ушло.
    fn expr(&mut self, expr: &'r Expr, want: bool, state: &mut State) -> Option<Obligations> {
        let value = self.expr_inner(expr, want, state)?;
        // #1215: the expression's own operation can fail here, after its operands and before a result exists;
        // reading a local, a constant or a field cannot.
        if !matches!(
            expr.kind,
            ExprKind::Local(_)
                | ExprKind::Constant(_)
                | ExprKind::SelfValue
                | ExprKind::Field(_)
                | ExprKind::OwnerField(_)
                | ExprKind::PendingField(_)
                | ExprKind::EnumCase { .. }
        ) {
            self.can_fail(state);
        }
        if expr.diverges {
            return None;
        }
        // Вызов, дающий `^C`, создаёт новое обязательство; вызов async
        // successor — тоже: его несёт `Future<^C>` до `await` (#754).
        // `cancel()` возвращает тот же Future: не новый.
        let produces = match &expr.kind {
            ExprKind::Call {
                callee: Callee::Builtin { .. },
                ..
            } => matches!(expr.ty, Some(Ty::Successor(_))),
            ExprKind::Call { .. } | ExprKind::CallValue { .. } => {
                matches!(expr.ty, Some(Ty::Successor(_))) || successor_future(expr.ty.as_ref())
            }
            ExprKind::Await(_) => matches!(expr.ty, Some(Ty::Successor(_))),
            _ => false,
        };
        if produces {
            let ob = self.fresh();
            state.pending.insert(ob);
            return Some(Obligations::from([ob]));
        }
        Some(value)
    }

    /// #1215: `state` is that of a point where the code can fail: an entry obligation of every `try` around it that
    /// is still pending here reaches that `try`'s handlers. The point also fails out of the inner `try`s whose
    /// handlers do not take its failure, so every open `try` notes it.
    fn can_fail(&mut self, state: &State) {
        for failing in &mut self.failing {
            failing.seen = true;
            let pending = failing.entry.iter().filter(|ob| state.pending.contains(ob) || failing.other.contains(ob));
            failing.pending.extend(pending.copied());
        }
    }

    /// Discharge `ob` other than by `await`: for the `try`s around, it stays pending where their bodies can fail
    /// (#1215, [`Failing::other`]).
    fn discharge(&mut self, state: &mut State, ob: u32) {
        state.pending.remove(&ob);
        for failing in &mut self.failing {
            if failing.entry.contains(&ob) {
                failing.other.insert(ob);
            }
        }
    }

    fn values(
        &mut self,
        exprs: impl IntoIterator<Item = &'r Expr>,
        state: &mut State,
    ) -> Option<()> {
        for expr in exprs {
            self.expr(expr, true, state)?;
        }
        Some(())
    }

    /// Значение в передающей позиции (аргумент, элемент агрегата, поле):
    /// значение-действие уносит обязательства своих захватов (#322),
    /// `Future<^C>` — обязательство successor (#754).
    /// One entry of a map literal; a guarded entry (#1569) is a branch: its
    /// key and value run only on the path where the guard holds.
    fn map_entry(&mut self, entry: &'r MapEntry, state: &mut State) -> Option<()> {
        let Some(guard) = &entry.guard else {
            self.expr(&entry.key, true, state)?;
            return self.transfer(&entry.value, state);
        };
        self.expr(guard, true, state)?;
        let mut kept = state.clone();
        let mut arms = vec![state.clone()];
        if self.expr(&entry.key, true, &mut kept).is_some() && self.transfer(&entry.value, &mut kept).is_some() {
            arms.push(kept);
        }
        *state = State::join(arms).expect("the skipping path is live");
        Some(())
    }

    /// One part of an array literal; a guarded part (#1569) is a branch that
    /// joins the path where the guard is false.
    fn array_part(&mut self, part: &'r ArrayPart, state: &mut State) -> Option<()> {
        match part {
            ArrayPart::Selected { object, start, end, .. } => {
                self.expr(object, true, state)?;
                self.expr(start, true, state)?;
                self.expr(end, true, state)?;
                Some(())
            }
            ArrayPart::Value(value) => self.transfer(value, state),
            // #1600: the elements are read, as a variadic call's spread reads them.
            ArrayPart::Spread(value) => {
                self.expr(value, true, state)?;
                Some(())
            }
            ArrayPart::Range { start, end, .. } => {
                self.expr(start, true, state)?;
                self.expr(end, true, state)?;
                Some(())
            }
            ArrayPart::Guarded { guard, part } => {
                self.expr(guard, true, state)?;
                let mut kept = state.clone();
                let mut arms = vec![state.clone()];
                if self.array_part(part, &mut kept).is_some() {
                    arms.push(kept);
                }
                *state = State::join(arms).expect("the skipping path is live");
                Some(())
            }
        }
    }

    fn transfer(&mut self, expr: &'r Expr, state: &mut State) -> Option<()> {
        let held = self.expr(expr, true, state)?;
        if carries(expr) {
            for ob in &held {
                self.discharge(state, *ob);
            }
        }
        Some(())
    }

    fn transfers(
        &mut self,
        exprs: impl IntoIterator<Item = &'r Expr>,
        state: &mut State,
    ) -> Option<()> {
        for expr in exprs {
            self.transfer(expr, state)?;
        }
        Some(())
    }

    fn expr_inner(&mut self, expr: &'r Expr, want: bool, state: &mut State) -> Option<Obligations> {
        let none = || Some(Obligations::new());
        match &expr.kind {
            ExprKind::VariantNew { values, .. } => {
                self.transfers(values, state)?;
                none()
            }
            ExprKind::VariantTag(value) | ExprKind::VariantGet { value, .. } => {
                self.expr(value, true, state)?;
                none()
            }
            ExprKind::Constant(_) | ExprKind::Global(_)
            | ExprKind::SelfValue
            | ExprKind::Field(_)
            | ExprKind::EnumCase { .. }
            | ExprKind::OwnerField(_)
            | ExprKind::TestCapability
            | ExprKind::Unreachable => none(),
            ExprKind::PendingField(field) => {
                if state.fields.get(*field) == Some(&Bound::No)
                    && let Some(object) = self.ctor_object {
                        let info = &self.reg.objects[object.0];
                        let message = format!(
                            "Object \"{}\" field \"{}\" is read before it is bound",
                            info.name, info.fields[*field].name
                        );
                        self.error(expr.span, message);
                    }
                none()
            }
            ExprKind::Local(local) => Some(state.holds.get(local.0).clone()),
            ExprKind::Coerce { coercion, value } => {
                let held = self.expr(value, true, state)?;
                if *coercion == Coercion::Take {
                    for ob in &held {
                        self.discharge(state, *ob);
                    }
                    return none();
                }
                Some(held)
            }
            ExprKind::Unary { operand, .. } => {
                self.expr(operand, true, state)?;
                none()
            }
            ExprKind::Binary { left, right, .. } => {
                self.expr(left, true, state)?;
                self.expr(right, true, state)?;
                none()
            }
            ExprKind::Logical { left, right, .. } => {
                self.expr(left, true, state)?;
                let mut rhs = state.clone();
                let after = self.expr(right, true, &mut rhs).map(|_| rhs);
                let mut arms = vec![state.clone()];
                arms.extend(after);
                *state = State::join(arms).expect("short circuit is live");
                none()
            }
            ExprKind::Cast { value, .. } => {
                self.expr(value, true, state)?;
                none()
            }
            ExprKind::RatNew {
                numerator,
                denominator,
            } => {
                self.expr(numerator, true, state)?;
                self.expr(denominator, true, state)?;
                none()
            }
            ExprKind::Panic(message) => {
                if self.expr(message, true, state).is_some() {
                    self.can_fail(state);
                }
                None
            }
            ExprKind::Block(block) => self.block(block, want, state),
            ExprKind::If { .. } => self.flow_if(expr, want, state),
            ExprKind::Match(_) => self.flow_match(expr, want, state),
            ExprKind::Try(_) => self.flow_try(expr, want, state),
            ExprKind::Loop(_) => self.flow_loop(expr, state),
            ExprKind::For { .. } => self.flow_for(expr, want, state),
            ExprKind::Functional(_) => self.flow_functional(expr, state),
            ExprKind::Call { .. } => self.flow_call(expr, state),
            ExprKind::CallValue { callee, args } => {
                let carried = self.expr(callee, true, state)?;
                self.transfers(args, state)?;
                // Вызов значения-действия использует то, что оно несёт (#322).
                for ob in &carried {
                    self.discharge(state, *ob);
                }
                none()
            }
            ExprKind::Array(parts) => {
                for part in parts {
                    self.array_part(part, state)?;
                }
                none()
            }
            ExprKind::Map(entries) => {
                for entry in entries {
                    self.map_entry(entry, state)?;
                }
                none()
            }
            ExprKind::Range { start, end, .. } => {
                self.expr(start, true, state)?;
                self.expr(end, true, state)?;
                none()
            }
            ExprKind::Index { .. } => self.flow_index(expr, state),
            ExprKind::ArrayCast { parts, .. } => {
                for part in parts {
                    let (CastPart::One(value) | CastPart::Spread(value)) = part;
                    self.expr(value, true, state)?;
                }
                none()
            }
            ExprKind::Unpack(value) => {
                self.expr(value, true, state)?;
                none()
            }
            ExprKind::RangeBound { range, .. } => {
                self.expr(range, true, state)?;
                none()
            }
            // Задача несёт обязательство `Future<^C>`, который она исполняет
            // (#754); синхронный `spawn` (worker) — как прежде.
            ExprKind::Spawn(value) => {
                let held = self.expr(value, true, state)?;
                if successor_future(value.ty.as_ref()) {
                    return Some(held);
                }
                none()
            }
            // `await` передаёт обязательство `Future<^C>` своему результату
            // (§11.1): результат получает новое в [`Flow::expr`] (#754).
            ExprKind::Await(value) => {
                let held = self.expr(value, true, state)?;
                for ob in &held {
                    state.pending.remove(ob);
                }
                none()
            }
            ExprKind::Pack { items, spread } => {
                self.transfers(items, state)?;
                if let Some(spread) = spread {
                    self.expr(spread, true, state)?;
                }
                none()
            }
            // Создание не гасит: замыкание несёт обязательства захватов (#322).
            ExprKind::Closure { body, captures } => Some(self.closure_carries(body, captures, state)),
            // Создание bound action — не вызов: значение несёт обязательства
            // получателя (#324). Внешний `Take` получателя здесь только
            // приводит тип; вложенные `Take` подвыражений гасят как обычно.
            ExprKind::BoundAction { receiver, .. } | ExprKind::BoundRoleAction { receiver, .. } => {
                let receiver = match &receiver.kind {
                    ExprKind::Coerce {
                        coercion: Coercion::Take,
                        value,
                    } => value,
                    _ => receiver,
                };
                let held = self.expr(receiver, true, state)?;
                Some(held.intersection(&state.pending).copied().collect())
            }
            ExprKind::StreamWrite { sink, source, .. } => {
                let held = self.expr(sink, true, state)?;
                self.expr(source, true, state)?;
                Some(held)
            }
            ExprKind::CapSelect { owner, .. } => {
                self.expr(owner, true, state)?;
                none()
            }
            ExprKind::CapRead { cap, .. } => {
                self.expr(cap, true, state)?;
                none()
            }
        }
    }

    /// Kept out of [`Flow::expr_inner`] so its frame stays small on deep expressions (#1568).
    #[inline(never)]
    fn flow_if(&mut self, expr: &'r Expr, want: bool, state: &mut State) -> Option<Obligations> {
        let ExprKind::If { condition, then_block, else_block, } = &expr.kind else { unreachable!("flow_if") };
        self.expr(condition, true, state)?;
        match (literal(condition), else_block) {
            (Some(true), _) => return self.block(then_block, want, state),
            (Some(false), Some(block)) => return self.block(block, want, state),
            (Some(false), None) => return Some(Obligations::new()),
            _ => {}
        }
        let mut arms = Vec::new();
        let mut carried = Vec::new();
        let mut then_state = state.clone();
        if let Some(value) = self.block(then_block, want, &mut then_state) {
            carried.push(value);
            arms.push(then_state);
        }
        let mut else_state = state.clone();
        match else_block {
            Some(block) => {
                if let Some(value) = self.block(block, want, &mut else_state) {
                    carried.push(value);
                    arms.push(else_state);
                }
            }
            None => {
                carried.push(Obligations::new());
                arms.push(else_state);
            }
        }
        let (joined, values) = State::merged(arms, carried)?;
        *state = joined;
        Some(values)
    }

    /// Kept out of [`Flow::expr_inner`] so its frame stays small on deep expressions (#1568).
    #[inline(never)]
    fn flow_match(&mut self, expr: &'r Expr, want: bool, state: &mut State) -> Option<Obligations> {
        let ExprKind::Match(body) = &expr.kind else { unreachable!("flow_match") };
        let _ = self.expr(&body.subject, true, state)?;
        let mut arms = Vec::new();
        let mut carried = Vec::new();
        for arm in &body.arms {
            let mut case = state.clone();
            if self.values(arm.values(), &mut case).is_none() {
                continue;
            }
            // The guard runs after the patterns, before the body (#1242).
            if let Some(guard) = &arm.guard
                && self.block(guard, true, &mut case).is_none()
            {
                continue;
            }
            if let Some(value) = self.block(&arm.body, want, &mut case) {
                carried.push(value);
                arms.push(case);
            }
        }
        match &body.else_block {
            Some(block) => {
                let mut other = state.clone();
                if let Some(value) = self.block(block, want, &mut other) {
                    carried.push(value);
                    arms.push(other);
                }
            }
            None if !body.exhaustive => {
                carried.push(Obligations::new());
                arms.push(state.clone());
            }
            None => {}
        }
        let (joined, values) = State::merged(arms, carried)?;
        *state = joined;
        Some(values)
    }

    /// Kept out of [`Flow::expr_inner`] so its frame stays small on deep expressions (#1568).
    #[inline(never)]
    fn flow_try(&mut self, expr: &'r Expr, want: bool, state: &mut State) -> Option<Obligations> {
        let ExprKind::Try(body) = &expr.kind else { unreachable!("flow_try") };
        // Каждый catch — из состояния входа в `try`, без тех его
        // обязательств, что погашены в каждой точке тела, где оно может
        // отказать (#1215): `await` гасит Future и тогда, когда отказывает.
        let entry = state.clone();
        let mut arms = Vec::new();
        let mut carried = Vec::new();
        let mut main = entry.clone();
        self.failing.push(Failing {
            entry: entry.pending.clone(),
            pending: Obligations::new(),
            other: Obligations::new(),
            seen: false,
        });
        let finished = self.block(&body.body, want, &mut main);
        let failing = self.failing.pop().expect("pushed above");
        if let Some(value) = finished {
            carried.push(value);
            arms.push(main);
        }
        let mut caught = entry;
        if failing.seen {
            caught.pending.retain(|ob| failing.pending.contains(ob));
        }
        for catch in &body.catches {
            let mut handler = caught.clone();
            self.scopes.push(vec![catch.local]);
            self.defers.push(Vec::new());
            let result = self.block(&catch.body, want, &mut handler);
            self.scopes.pop();
            self.defers.pop();
            if let Some(value) = result {
                carried.push(value);
                arms.push(handler);
            }
        }
        let (joined, values) = State::merged(arms, carried)?;
        *state = joined;
        Some(values)
    }

    /// Kept out of [`Flow::expr_inner`] so its frame stays small on deep expressions (#1568).
    #[inline(never)]
    fn flow_loop(&mut self, expr: &'r Expr, state: &mut State) -> Option<Obligations> {
        let ExprKind::Loop(block) = &expr.kind else { unreachable!("flow_loop") };
        let entry = state.clone();
        self.loops.push(LoopFrame {
            depth: self.scopes.len(),
            exits: Vec::new(),
            continues: Vec::new(),
        });
        let mut body_state = entry;
        let _ = self.block(block, false, &mut body_state);
        let frame = self.loops.pop().expect("pushed above");
        // Выход — только по `last`.
        *state = State::join(frame.exits)?;
        Some(Obligations::new())
    }

    /// Kept out of [`Flow::expr_inner`] so its frame stays small on deep expressions (#1568).
    #[inline(never)]
    fn flow_for(&mut self, expr: &'r Expr, want: bool, state: &mut State) -> Option<Obligations> {
        let ExprKind::For { source, binding, body, } = &expr.kind else { unreachable!("flow_for") };
        self.source(source, state)?;
        let entry = state.clone();
        self.loops.push(LoopFrame {
            depth: self.scopes.len(),
            exits: Vec::new(),
            continues: Vec::new(),
        });
        self.check_loop_fields(&entry, body, expr.span);
        let mut body_state = entry.clone();
        self.scopes.push(vec![*binding]);
        self.defers.push(Vec::new());
        let end = self.block(body, want, &mut body_state);
        self.scopes.pop();
        self.defers.pop();
        let frame = self.loops.pop().expect("pushed above");
        // Тело может не выполниться ни разу: вход — тоже выход.
        let mut arms = vec![entry];
        if end.is_some() {
            arms.push(body_state);
        }
        arms.extend(frame.exits);
        arms.extend(frame.continues);
        *state = State::join(arms).expect("the entry path is live");
        Some(Obligations::new())
    }

    /// Kept out of [`Flow::expr_inner`] so its frame stays small on deep expressions (#1568).
    #[inline(never)]
    fn flow_functional(&mut self, expr: &'r Expr, state: &mut State) -> Option<Obligations> {
        let ExprKind::Functional(functional) = &expr.kind else { unreachable!("flow_functional") };
        self.source(&functional.source, state)?;
        if let Some(initial) = &functional.initial {
            self.expr(initial, true, state)?;
        }
        let entry = state.clone();
        let mut body_state = entry.clone();
        self.scopes.push(functional.bindings.clone());
        self.defers.push(Vec::new());
        let end = self.block(&functional.body, true, &mut body_state);
        if let Some(value) = &end {
            // Значение блока уходит в результат операции: потреблено.
            for ob in value {
                self.discharge(&mut body_state, *ob);
            }
        }
        self.scopes.pop();
        self.defers.pop();
        let mut arms = vec![entry];
        if end.is_some() {
            arms.push(body_state);
        }
        *state = State::join(arms).expect("the entry path is live");
        Some(Obligations::new())
    }

    /// Kept out of [`Flow::expr_inner`] so its frame stays small on deep expressions (#1568).
    #[inline(never)]
    fn flow_call(&mut self, expr: &'r Expr, state: &mut State) -> Option<Obligations> {
        let ExprKind::Call { callee, args, order, .. } = &expr.kind else { unreachable!("flow_call") };
        match callee {
            Callee::Method { receiver, .. } | Callee::Role { receiver, .. } => {
                self.expr(receiver, true, state)?;
            }
            Callee::Builtin { receiver, op } => {
                let held = self.expr(receiver, true, state)?;
                if successor_future(receiver.ty.as_ref()) {
                    if *op == Builtin::FutureCancel {
                        // Явная отмена — решение о переходе: гасит (#754).
                        for ob in &held {
                            self.discharge(state, *ob);
                        }
                    } else {
                        // `done()`/`cancelled()` только читают: временный
                        // `Future<^C>` здесь теряется (#754).
                        self.discard(state, &held, receiver.span);
                    }
                }
            }
            Callee::Ctor { .. }
            | Callee::Native(_)
            | Callee::Test(_) => {}
        }
        // In the order they run: named ones as written (#1434).
        self.transfers(
            crate::analysis::thir::evaluation_order(args, order.as_deref()).map(|(_, arg)| arg),
            state,
        )?;
        Some(Obligations::new())
    }

    /// Kept out of [`Flow::expr_inner`] so its frame stays small on deep expressions (#1568).
    #[inline(never)]
    fn flow_index(&mut self, expr: &'r Expr, state: &mut State) -> Option<Obligations> {
        let ExprKind::Index { object, index, fallback, } = &expr.kind else { unreachable!("flow_index") };
        self.expr(object, true, state)?;
        self.expr(index, true, state)?;
        match fallback {
            Some(fallback) => {
                let mut missing = state.clone();
                let value = self.expr(fallback, true, &mut missing);
                let mut arms = vec![state.clone()];
                if value.is_some() {
                    arms.push(missing);
                }
                *state = State::join(arms).expect("the found path is live");
                Some(value.unwrap_or_default())
            }
            None => Some(Obligations::new()),
        }
    }

    fn source(&mut self, source: &'r Source, state: &mut State) -> Option<()> {
        match source {
            Source::Range { start, end, .. } => {
                self.expr(start, true, state)?;
                self.expr(end, true, state)?;
            }
            Source::Array(value) | Source::Map(value) => {
                self.expr(value, true, state)?;
            }
            Source::Iterating(value) | Source::Batching(value) => {
                self.expr(value, true, state)?;
                // #1215: the role's `cursor()`/`batch()` runs right after the source, before a `reduce`'s initial
                // value, and can fail; a role-typed local or field as the source records no point of its own.
                self.can_fail(state);
            }
            Source::Varargs(_) => {}
        }
        Some(())
    }

    /// Поле, которое тело цикла связывает, должно быть связано до цикла.
    fn check_loop_fields(&mut self, entry: &State, body: &Block, span: Span) {
        let Some(object) = self.ctor_object else {
            return;
        };
        let mut bound = Vec::new();
        bound_fields(body, &mut bound);
        for field in bound {
            if entry.fields.get(field) == Some(&Bound::No) {
                let message = format!(
                    "Field \"{}\" must be bound before a loop that rebinds it",
                    self.reg.objects[object.0].fields[field].name
                );
                self.error(span, message);
            }
        }
    }
}

/// Поля, которые блок связывает (`field = v`, `^field = v`).
fn bound_fields(block: &Block, out: &mut Vec<usize>) {
    for stmt in &block.stmts {
        bound_in_stmt(stmt, out);
    }
}

fn bound_in_stmt(stmt: &Stmt, out: &mut Vec<usize>) {
    match &stmt.kind {
        StmtKind::BindField { field, .. } | StmtKind::StageField { field, .. } => {
            if !out.contains(field) {
                out.push(*field);
            }
        }
        StmtKind::Guarded { stmt, .. } => bound_in_stmt(stmt, out),
        StmtKind::Expr(expr) => bound_in_expr(expr, out),
        _ => {}
    }
}

fn bound_in_expr(expr: &Expr, out: &mut Vec<usize>) {
    match &expr.kind {
        ExprKind::Block(block) | ExprKind::Loop(block) => bound_fields(block, out),
        ExprKind::For { body, .. } => bound_fields(body, out),
        ExprKind::If {
            then_block,
            else_block,
            ..
        } => {
            bound_fields(then_block, out);
            if let Some(block) = else_block {
                bound_fields(block, out);
            }
        }
        ExprKind::Match(body) => {
            for arm in &body.arms {
                if let Some(guard) = &arm.guard {
                    bound_fields(guard, out);
                }
                bound_fields(&arm.body, out);
            }
            if let Some(block) = &body.else_block {
                bound_fields(block, out);
            }
        }
        ExprKind::Try(body) => {
            bound_fields(&body.body, out);
            for catch in &body.catches {
                bound_fields(&catch.body, out);
            }
        }
        _ => {}
    }
}
