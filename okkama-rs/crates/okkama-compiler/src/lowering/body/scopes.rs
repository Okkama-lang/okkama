//! Области Okkama: регионы владения, `defer` и выходы (OIR-1 §7, §19.3).
//!
//! Каждая блочная область (и корень функции) получает регион, если в модуле
//! есть `destroy`. Цель отказа области — цепочка `F_n … F_0`: `F_k`
//! исполняет `D_k` и переходит в `F_(k-1)`, отказ `D_k` присоединяется
//! вторичным (`fail.secondary`), `F_0` закрывает регион `region.unwind` и
//! поднимает отказ дальше. Блоки тела после регистрации `D_k` уходят при
//! отказе в `F_k`, поэтому defer, до которого исполнение не дошло, не
//! выполняется. Изменяемые переменные передаются целям аргументами, как в
//! `try`, — defer читает их значения на момент выхода.
//!
//! Нормальный выход (конец блока, `return`, `next`, `last`) исполняет
//! `D_n … D_1`; отказ `D_k` на этом пути становится основным и продолжает
//! цепочку с `F_(k-1)`. Затем `region.leave` с payload выхода: его
//! идентичности освобождаются и переходят к адресату.
//!
//! Владение (как в Perl-интерпретаторе): результат вызова учитывается
//! регионом области без владения (`region.track`); его принимает
//! вызванное следом действие (параметры и `self` — `region.adopt` корня)
//! либо он уничтожается при выходе из области. `let`, rebind и поля
//! строящегося объекта принимают значение во владение своей области.

use super::{BodyLowerer, TryCtx, Typed};
use crate::analysis::thir;
use crate::ir::{BlockId, InstKind, Target, TermKind, Type, ValueId};
use crate::lowering::Result;
use crate::source::Span;

/// Цель отказа области: `F_k` с параметрами отслеживаемых переменных.
pub(super) struct FailBlock {
    block: BlockId,
    params: Vec<ValueId>,
    tracked: Vec<usize>,
    types: Vec<Type>,
    env: super::Env,
}

impl FailBlock {
    fn ctx(&self) -> TryCtx {
        TryCtx {
            target: self.block,
            tracked: self.tracked.clone(),
            handled: None,
        }
    }
}

/// The identity of a cleanup (#1245), apart from its place on the stack.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CleanupId(usize);

impl CleanupId {
    /// The function root's cleanup, the first on the stack.
    pub(super) const ROOT: CleanupId = CleanupId(0);
}

/// Очистка одной области `scopes`.
///
/// A cleanup has an identity (`id`, unique in the body) apart from its place on the stack (#1245): a binding keeps
/// the cleanup that was innermost when it was bound, a loop the one around it, and each finds its place again when
/// it needs it, so nothing depends on how deep the stack is at that moment.
#[derive(Default)]
pub(super) struct Cleanup<'r> {
    id: CleanupId,
    /// Closed on the exit being lowered: an exit runs a scope's defers after it left the scopes deeper than it.
    left: bool,
    region: Option<ValueId>,
    /// Слот области в `tries`, если у неё есть цель отказа.
    slot: Option<usize>,
    defers: Vec<&'r thir::Expr>,
    /// `F_0 … F_n`.
    fails: Vec<FailBlock>,
    /// The region of one step of a traversal (#483, #484): it owns the
    /// current cursor or batch only, so call results and values of the body
    /// are tracked by the scope around the loop, not here.
    traversal: bool,
    /// The region that owns one computed argument while the arguments after it are computed (#1753): nothing else
    /// belongs to it.
    argument: bool,
}

impl<'r> BodyLowerer<'_, 'r, '_> {
    /// Область без собственной очистки (привязки `for`, `catch`, блоков `map`).
    pub(super) fn push_scope(&mut self) {
        self.scopes.push(Default::default());
        let id = CleanupId(self.next_cleanup);
        self.next_cleanup += 1;
        self.cleanups.push(Cleanup { id, ..Default::default() });
    }

    /// The innermost cleanup's identity.
    pub(super) fn top_cleanup(&self) -> CleanupId {
        self.cleanups.last().expect("the root cleanup is always there").id
    }

    /// The innermost cleanup an exit has not left (#1245): what a defer makes
    /// directly, outside a block of its own, belongs there. While an exit runs
    /// a scope's defers, the scopes deeper than it are closed although still
    /// on the stack.
    pub(super) fn home_cleanup(&self) -> CleanupId {
        let open = |cleanup: &&Cleanup<'r>| !cleanup.left && !cleanup.argument;
        self.cleanups.iter().rev().find(open).expect("the root is never left while code runs").id
    }

    /// Where cleanup `id` is on the stack now.
    pub(super) fn position(&self, id: CleanupId) -> usize {
        self.cleanups.iter().rposition(|cleanup| cleanup.id == id).expect("a cleanup still open")
    }

    /// Open the region of one traversal step (#483, #484). It is the scope
    /// `last` leaves; `next` stays inside it.
    pub(super) fn open_traversal(&mut self, span: Span) -> CleanupId {
        self.push_scope();
        let index = self.cleanups.len() - 1;
        self.cleanups[index].traversal = true;
        self.open_cleanup(span);
        self.cleanups[index].id
    }

    /// Close the traversal scope `open_traversal` opened (its fail blocks).
    pub(super) fn close_traversal(&mut self, span: Span) -> Result<()> {
        let closed = self.close_cleanup(span);
        self.leave_scope();
        closed
    }

    /// Own a computed argument while the arguments after it are computed (#1753): what they call may reach it through an
    /// `Atomic`, and would take a free value for its own and destroy it.
    pub(super) fn hold_argument(&mut self, value: &Typed, span: Span) -> CleanupId {
        self.push_scope();
        let index = self.cleanups.len() - 1;
        self.cleanups[index].argument = true;
        self.open_cleanup(span);
        if let Some(region) = self.cleanups[index].region {
            self.adopt(region, value, span);
        }
        self.cleanups[index].id
    }

    /// The held argument is free again: its call takes it.
    pub(super) fn release_argument(&mut self, id: CleanupId, value: &Typed, span: Span) -> Result<()> {
        if self.b.is_open() {
            self.exit_scopes(self.position(id), Some(value), span)?;
        }
        self.close_traversal(span)?;
        if self.b.is_open() {
            self.track(value, span);
        }
        Ok(())
    }

    /// The region of traversal scope `id`, if the module has ownership.
    pub(super) fn traversal_region(&self, id: CleanupId) -> Option<ValueId> {
        self.cleanups[self.position(id)].region
    }

    /// The region that tracks fresh values at scope `scope`: the nearest one
    /// not deeper than it that is not a traversal step's.
    pub(super) fn tracking_region_at(&self, scope: usize) -> Option<ValueId> {
        self.cleanups[..=scope.min(self.cleanups.len() - 1)]
            .iter()
            .rev()
            .filter(|cleanup| !cleanup.traversal && !cleanup.argument && !cleanup.left)
            .find_map(|cleanup| cleanup.region)
    }

    /// The names of the innermost scope are gone.
    pub(super) fn leave_scope(&mut self) {
        self.scopes.pop();
        self.see();
    }

    pub(super) fn pop_scope(&mut self) {
        self.leave_scope();
        let cleanup = self
            .cleanups
            .pop()
            .expect("scopes and cleanups are parallel");
        debug_assert!(cleanup.slot.is_none(), "plain scopes have no cleanup");
    }

    /// Открыть регион последней области и цель отказа `F_0`.
    pub(super) fn open_cleanup(&mut self, span: Span) {
        if !self.ctx.ownership {
            return;
        }
        let region = self.emit(InstKind::RegionEnter, Type::Region, span).value;
        let index = self.cleanups.len() - 1;
        self.cleanups[index].region = Some(region);
        self.add_fail_block(index);
        for value in std::mem::take(&mut self.pending_adopt) {
            self.adopt(region, &value, span);
        }
    }

    /// Корень функции: регион и `region.adopt` для не-plain параметров.
    pub(super) fn open_root(&mut self, span: Span) {
        self.open_cleanup(span);
        let Some(region) = self.cleanups[0].region else {
            return;
        };
        // `self` в `destroy` уже уничтожается рантаймом: владеть нечем.
        if self.kind == super::Kind::Destroy {
            return;
        }
        for param in self.params.clone() {
            let ty = self.b.value_type(param).clone();
            self.adopt(region, &Typed { value: param, ty }, span);
        }
    }

    /// A region of this body takes a value of `ty` (#328).
    pub(super) fn note_owned(&mut self, ty: &Type) {
        if self.settles && !self.owned_types.contains(ty) {
            self.owned_types.push(ty.clone());
        }
    }

    pub(super) fn adopt(&mut self, region: ValueId, value: &Typed, span: Span) {
        // A builder is never walked: what it holds is handed over on push.
        if !self.ctx.is_plain(&value.ty) && !value.ty.is_builder() {
            self.note_owned(&value.ty);
            // An awaited temporary's result, just tracked, is adopted in place of the track (#999, #1044).
            if self.b.adopt_tracked_await(region, value.value) {
                return;
            }
            self.b.emit_void(
                InstKind::RegionAdopt {
                    region,
                    value: value.value,
                },
                span,
            );
        }
    }

    /// Регион ближайшей области с регионом не глубже позиции `index`.
    pub(super) fn region_below(&self, index: usize) -> Option<ValueId> {
        self.cleanups[..=index.min(self.cleanups.len() - 1)]
            .iter()
            .rev()
            .filter(|cleanup| !cleanup.left && !cleanup.argument)
            .find_map(|cleanup| cleanup.region)
    }

    /// The region that owns for cleanup `id`: its own, or the nearest one around it.
    pub(super) fn region_at(&self, id: CleanupId) -> Option<ValueId> {
        self.region_below(self.position(id))
    }

    /// Принять значение во владение области `id` (`let`, rebind, поле).
    pub(super) fn adopt_into(&mut self, id: CleanupId, value: &Typed, span: Span) {
        if let Some(region) = self.region_at(id) {
            self.adopt(region, value, span);
        }
    }

    /// Передать корню идентичности `value`, принятые открытыми вложенными
    /// областями (как Perl при выходе из области строящегося объекта).
    pub(super) fn transfer_to_root(&mut self, value: &Typed, span: Span) {
        if self.ctx.is_plain(&value.ty) || value.ty.is_builder() {
            return;
        }
        let root = CleanupId::ROOT;
        let Some(home) = self.region_at(root) else {
            return;
        };
        self.note_owned(&value.ty);
        self.transfer_out(root, home, value, span);
    }

    /// Transfer what the open regions deeper than scope `scope` own of
    /// `value` to `home`, chained (#1243): each region hands it to the next
    /// one out, the last to `home`, as the exits of those scopes would. A
    /// transfer moves only what its walk reaches through values free or owned
    /// by its source: straight to `home`, a holder an inner scope owns would
    /// move without what it holds from a scope between. The regions are those
    /// on the stack above cleanup `id` now (#1245: by identity, not depth);
    /// ones an exit has already left while it runs a defer (`left`) are closed
    /// and take no part.
    fn transfer_out(&mut self, id: CleanupId, home: ValueId, value: &Typed, span: Span) -> bool {
        let mut nested: Vec<ValueId> = Vec::new();
        for cleanup in &self.cleanups[self.position(id) + 1..] {
            if cleanup.left {
                continue;
            }
            if let Some(region) = cleanup.region
                && region != home
                && nested.last() != Some(&region)
            {
                nested.push(region);
            }
        }
        let mut to = home;
        let mut chain: Vec<(ValueId, ValueId)> = Vec::new();
        for &from in &nested {
            chain.push((from, to));
            to = from;
        }
        let transfers = !chain.is_empty();
        for (from, to) in chain.into_iter().rev() {
            self.b.emit_void(InstKind::RegionTransfer { from, to, value: value.value }, span);
        }
        transfers
    }

    /// Hand what `value` reaches to scope `scope` (#266): a value pushed onto
    /// the builder of a `reduce` (#243) outlives the step that made it, but a
    /// step's region keeps only what its result reaches, and a builder is
    /// never walked. The nested regions transfer what they own, and the
    /// scope's region adopts what is free.
    ///
    /// A rebind hands its value the same way (#1243): the successor it binds
    /// may hold a value a nested scope owns (a payload a `match` bound, a
    /// field, a `let`), and the binding outlives that scope.
    pub(super) fn hand_to(&mut self, id: CleanupId, value: &Typed, span: Span) {
        // A builder is never walked: what it holds was handed over on push.
        if self.ctx.is_plain(&value.ty) || value.ty.is_builder() {
            return;
        }
        let Some(home) = self.region_at(id) else {
            return;
        };
        self.note_owned(&value.ty);
        self.transfer_out(id, home, value, span);
        self.adopt(home, value, span);
    }

    /// A `reduce` step's value takes in what the open regions between the
    /// reduce's cleanup `own` and the step's cleanup `step` own of it (a
    /// cursor's or batch's step region, #1249): each transfers to the step,
    /// whose close keeps the value. The walk stops at what the step owns
    /// already (the accumulator it took in), so it costs the new part only.
    pub(super) fn take_from_traversals(&mut self, own: CleanupId, step: CleanupId, value: &Typed, span: Span) {
        if self.ctx.is_plain(&value.ty) || value.ty.is_builder() {
            return;
        }
        let Some(to) = self.region_at(step) else {
            return;
        };
        let (low, high) = (self.position(own) + 1, self.position(step));
        let between: Vec<ValueId> = self.cleanups[low..high]
            .iter()
            .rev()
            .filter(|cleanup| !cleanup.left)
            .filter_map(|cleanup| cleanup.region)
            .collect();
        for from in between {
            self.b.emit_void(InstKind::RegionTransfer { from, to, value: value.value }, span);
        }
    }

    /// [`Self::hand_to`] for a value that may just have been tracked in the
    /// same region (a `reduce`'s start or step value, #1249): with nothing to
    /// transfer, the adopt takes the place of a track the current block ends
    /// with, since an adopt takes all a track would follow.
    pub(super) fn hand_to_tracked(&mut self, id: CleanupId, value: &Typed, span: Span) {
        if self.ctx.is_plain(&value.ty) || value.ty.is_builder() {
            return;
        }
        let Some(home) = self.region_at(id) else {
            return;
        };
        self.note_owned(&value.ty);
        if !self.transfer_out(id, home, value, span) && self.b.adopt_just_tracked(home, value.value) {
            return;
        }
        self.adopt(home, value, span);
    }

    /// Учитывать свежее значение в текущей области без владения.
    pub(super) fn track(&mut self, value: &Typed, span: Span) {
        if self.ctx.is_plain(&value.ty) || value.ty.is_builder() {
            return;
        }
        let depth = (self.cleanups.len() - 1).min(self.exiting.map_or(usize::MAX, |id| self.position(id)));
        if let Some(region) = self.tracking_region_at(depth) {
            self.note_owned(&value.ty);
            self.b.emit_void(
                InstKind::RegionTrack {
                    region,
                    value: value.value,
                },
                span,
            );
        }
    }

    /// Изменяемые переменные, видимые сейчас: их получают цели отказа.
    fn visible_mutables(&self) -> Vec<usize> {
        let mut tracked: Vec<usize> = self
            .visible_vars()
            .chain(self.field_vars.iter().copied())
            .filter(|var| {
                let var = &self.vars[*var];
                var.value.is_some()
                    && match var.kind {
                        super::VarKind::Local => var.rebindable,
                        super::VarKind::Field | super::VarKind::Staged(_) => true,
                    }
            })
            .collect();
        tracked.sort_unstable();
        tracked.dedup();
        tracked
    }

    /// Новая цель отказа `F_k` области `index`; код дальше — в новом блоке.
    fn add_fail_block(&mut self, index: usize) {
        let tracked = self.visible_mutables();
        let types: Vec<Type> = tracked
            .iter()
            .map(|var| self.vars[*var].value.as_ref().expect("tracked").ty.clone())
            .collect();
        let (block, params) = self.block_with(&types, &[Type::Failure]);
        self.inherit_taken(&tracked, &params);
        let fail = FailBlock {
            block,
            params,
            tracked,
            types,
            env: self.snapshot(),
        };
        let ctx = fail.ctx();
        match self.cleanups[index].slot {
            Some(slot) => {
                debug_assert_eq!(slot + 1, self.tries.len(), "the scope owns the top slot");
                self.tries[slot] = ctx;
            }
            None => {
                self.cleanups[index].slot = Some(self.tries.len());
                self.tries.push(ctx);
            }
        }
        self.cleanups[index].fails.push(fail);
        self.retarget();
    }

    /// Следующий код — в новом блоке с текущей целью unwind.
    pub(super) fn retarget(&mut self) {
        self.split();
        self.sync_unwind();
    }

    /// `defer expr;`: регистрация в текущей области, без вычисления.
    pub(super) fn defer_stmt(&mut self, value: &'r thir::Expr) -> Result<super::Out> {
        let index = self.cleanups.len() - 1;
        if self.cleanups[index].fails.is_empty() {
            self.add_fail_block(index); // F_0 без региона: только `raise`
        }
        self.cleanups[index].defers.push(value);
        self.add_fail_block(index);
        Ok(super::Out::Unit)
    }

    /// Нормальный выход из областей `from..`: defer в обратном порядке, затем
    /// `region.leave` с payload. `false` — выход не завершился (defer ушёл).
    pub(super) fn exit_scopes(
        &mut self,
        from: usize,
        payload: Option<&Typed>,
        span: Span,
    ) -> Result<bool> {
        // A defer's own exits stay inside it (#1246 refuses `return`, `next` and `last` that would leave it): an
        // exit never leaves the scope whose defers are being lowered (#1247).
        debug_assert!(
            self.exiting.is_none_or(|id| from > self.position(id)),
            "an exit leaves the scope whose defer is running"
        );
        // And never re-enters a range an enclosing exit has already left: those scopes' defers have run.
        debug_assert!(
            self.cleanups[from.min(self.cleanups.len())..].iter().all(|cleanup| !cleanup.left),
            "an exit starts inside scopes another exit has already left"
        );
        let saved = self.tries.clone();
        let end = self.cleanups.len();
        let finished = self.exit_from(from, payload, span);
        // The scopes are open again on every other path (#1245).
        for cleanup in self.cleanups.iter_mut().take(end).skip(from) {
            cleanup.left = false;
        }
        self.tries = saved;
        finished
    }

    /// The body of [`Self::exit_scopes`]; it marks each cleanup it closes as `left`.
    fn exit_from(&mut self, from: usize, payload: Option<&Typed>, span: Span) -> Result<bool> {
        for index in (from..self.cleanups.len()).rev() {
            let region = self.cleanups[index].region;
            if let Some(slot) = self.cleanups[index].slot {
                // The result may be free (`return made();` binds nothing), and a defer may reach it through an Atomic:
                // the scope owns it while its defers run, or what they call would destroy it (#1752).
                if !self.cleanups[index].defers.is_empty()
                    && let Some(value) = payload
                    && let Some(home) = self.region_below(index)
                    && !self.b.adopt_just_tracked(home, value.value)
                {
                    self.adopt(home, value, span);
                }
                for k in (1..=self.cleanups[index].defers.len()).rev() {
                    self.tries.truncate(slot);
                    let ctx = self.cleanups[index].fails[k - 1].ctx();
                    self.tries.push(ctx);
                    self.retarget();
                    let defer = self.cleanups[index].defers[k - 1];
                    let outer = self.exiting.replace(self.cleanups[index].id);
                    let finished = self.lower_defer(defer);
                    self.exiting = outer;
                    if !finished? {
                        return Ok(false);
                    }
                }
                self.tries.truncate(slot);
                self.retarget();
            }
            if let Some(region) = region {
                // A builder is linear and never walked: what it holds was
                // handed over when pushed (#266).
                let keep = payload
                    .filter(|value| !self.ctx.is_plain(&value.ty) && !value.ty.is_builder())
                    .map(|value| value.value);
                let close = if self.settles {
                    InstKind::RegionSettle { region, keep }
                } else {
                    InstKind::RegionLeave { region, keep }
                };
                self.b.emit_void(close, span);
                // The kept value is free now: the next region this exit closes owns it until its own close
                // keeps it, so a failing defer or close of an outer scope destroys it (#1073).
                if let Some(value) = keep
                    && let Some(outer) = (from..index).rev().find_map(|outer| self.cleanups[outer].region)
                {
                    self.b.emit_void(InstKind::RegionTrack { region: outer, value }, span);
                }
            }
            self.cleanups[index].left = true;
        }
        Ok(true)
    }

    /// Defer-выражение как отброшенный оператор; `false` — управление ушло.
    fn lower_defer(&mut self, defer: &'r thir::Expr) -> Result<bool> {
        let out = self.expr(defer, false)?;
        Ok(!matches!(out, super::Out::Diverged) && self.b.is_open())
    }

    /// Закрыть последнюю область: построить её цепочку `F_n … F_0`.
    ///
    /// The defers `D_n … D_1` are lowered once more for the failure path, and
    /// the scope stays on the stack while they are (#1245): its region is open
    /// until `F_0` unwinds it, its bindings and the loops and blocks a defer
    /// opens find their cleanups by identity, and the defer tracks its fresh
    /// values in this scope's region (`exiting`), as on a normal exit. Only its
    /// defers and fail blocks are taken out: nothing runs them again.
    pub(super) fn close_cleanup(&mut self, span: Span) -> Result<()> {
        let index = self.cleanups.len() - 1;
        let Some(slot) = self.cleanups[index].slot.take() else {
            self.cleanups.pop();
            return Ok(());
        };
        let cleanup = Cleanup {
            id: self.cleanups[index].id,
            left: false,
            region: self.cleanups[index].region,
            slot: Some(slot),
            defers: std::mem::take(&mut self.cleanups[index].defers),
            fails: std::mem::take(&mut self.cleanups[index].fails),
            traversal: self.cleanups[index].traversal,
            argument: self.cleanups[index].argument,
        };
        let outer = self.exiting.replace(cleanup.id);
        let lowered = self.close_failure_paths(&cleanup, slot, span);
        self.exiting = outer;
        self.cleanups.pop();
        lowered
    }

    /// The failure paths `F_n … F_0` of `cleanup`, whose entry is still on the stack.
    fn close_failure_paths(&mut self, cleanup: &Cleanup<'r>, slot: usize, span: Span) -> Result<()> {
        let current = self.b.current();
        let env = self.snapshot();
        for k in (0..cleanup.fails.len()).rev() {
            let fail = &cleanup.fails[k];
            self.b.switch_to(fail.block);
            self.restore(&fail.env);
            self.tries.truncate(slot);
            let failure = *fail.params.last().expect("fail blocks take a failure");
            if k == 0 {
                self.bind_tracked(&fail.tracked, &fail.types, &fail.params);
                let failure = match cleanup.region {
                    Some(region) => {
                        let close = if self.settles {
                            InstKind::RegionSettleUnwind { region, failure }
                        } else {
                            InstKind::RegionUnwind { region, failure }
                        };
                        self.emit(close, Type::Failure, span).value
                    }
                    None => failure,
                };
                self.b.terminate(TermKind::Raise(failure), span);
                continue;
            }
            // `D_k` на пути отказа: его собственный отказ — вторичный.
            let (secondary, secondary_params) = self.block_with(&fail.types, &[Type::Failure]);
            self.tries.push(TryCtx {
                target: secondary,
                tracked: fail.tracked.clone(),
                handled: None,
            });
            self.bind_tracked(&fail.tracked, &fail.types, &fail.params);
            let previous = &cleanup.fails[k - 1];
            if self.lower_defer(cleanup.defers[k - 1])? {
                // The defer may have taken a tracked `^C`: the next block's
                // parameter still is `^C`, as on an unwind edge (#997).
                let mut args = self.tracked_args_to(&previous.tracked, previous.block);
                args.push(failure);
                self.b.terminate(
                    TermKind::Br(Target {
                        block: previous.block,
                        args,
                    }),
                    span,
                );
            }
            self.b.switch_to(secondary);
            self.restore(&fail.env);
            self.tries.truncate(slot);
            self.bind_tracked(&fail.tracked, &fail.types, &secondary_params);
            let cleanup_failure = *secondary_params.last().expect("secondary takes a failure");
            let joined = self
                .emit(
                    InstKind::FailSecondary {
                        primary: failure,
                        cleanup: cleanup_failure,
                    },
                    Type::Failure,
                    span,
                )
                .value;
            let mut args = self.tracked_args_to(&previous.tracked, previous.block);
            args.push(joined);
            self.b.terminate(
                TermKind::Br(Target {
                    block: previous.block,
                    args,
                }),
                span,
            );
        }
        self.tries.truncate(slot);
        self.restore(&env);
        if let Some(block) = current {
            self.b.switch_to(block);
            if self.b.is_open() {
                let next = self.b.new_block();
                self.b.terminate(TermKind::Br(Target::new(next)), span);
                self.b.switch_to(next);
            }
        }
        self.sync_unwind();
        Ok(())
    }

    /// `ret` через очистку всех областей функции.
    pub(super) fn ret(&mut self, value: Option<Typed>, span: Span) -> Result<()> {
        if self.exit_scopes(0, value.as_ref(), span)? {
            self.b
                .terminate(TermKind::Ret(value.map(|value| value.value)), span);
        }
        Ok(())
    }
}
