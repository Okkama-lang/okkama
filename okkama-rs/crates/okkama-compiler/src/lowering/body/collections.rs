//! Массивы, диапазоны, словари и функциональные операции (§12, §19).
//!
//! Все обходы — один цикл по целому счётчику [`BodyLowerer::counted_loop`]:
//! `for` по диапазону и по массиву, `map`, `filter`, `reduce`. Состояние цикла
//! (сборщик результата, аккумулятор) — параметры заголовка рядом с
//! перепривязываемыми переменными. Тело функционального блока встраивается в
//! функцию, а не становится замыканием: `return` из него выходит из действия.

use super::scopes::CleanupId;
use super::{Arm, BodyLowerer, LoopFrame, Out, Typed, unsupported};
use crate::analysis::thir::{
    self, ArrayPart, CastPart, CastTarget, ExprKind, FunctionalOp, LocalId,
};
use crate::analysis::ty::Ty;
use crate::ir::{
    CompareOp, Constant, InstKind, IntBinaryOp, IntValue, Target, TermKind, TrapCode, Type, ValueId,
};
use crate::lowering::Result;
use crate::source::Span;

/// Литерал длиннее этого собирается потоково (`streamed_array`).
const LARGE_LITERAL: usize = 64;

/// Источник обхода: диапазон, массив или словарь (пары в порядке ключей).
enum Source {
    Range {
        start: ValueId,
        end: ValueId,
        inclusive: bool,
    },
    Array {
        array: ValueId,
        element: Type,
        /// Its length, when [`Lowerer::source_count`] took it already (#1171).
        size: Option<ValueId>,
        /// #1571: skip the element used to seed a postfix traversal.
        start: Option<ValueId>,
    },
    Map {
        keys: ValueId,
        values: ValueId,
        key: Type,
        value: Type,
    },
    /// Курсор `collections/iteration.Cursor<T>`: `available`, `item`, `successor`.
    Cursor {
        cursor: Typed,
        element: Type,
        available: usize,
        item: usize,
        successor: usize,
    },
    /// Поток `collections/iteration.Batching<T>`: `batch()` до пустой пачки (#465).
    Batch {
        source: Typed,
        element: Type,
        batch: usize,
        /// The cleanup that owns the source (#483): the scope around the loop or the functional operation.
        owner: CleanupId,
    },
}

impl Source {
    fn items(&self) -> Vec<Type> {
        match self {
            Source::Range { .. } => vec![Type::Int],
            Source::Array { element, .. } => vec![element.clone()],
            Source::Map { key, value, .. } => vec![key.clone(), value.clone()],
            Source::Cursor { element, .. } => vec![element.clone()],
            Source::Batch { element, .. } => vec![element.clone()],
        }
    }

    /// Пустой нетегированный источник: тело не выполняется ни разу.
    fn untagged(&self) -> bool {
        self.items().contains(&Type::Never)
    }
}

impl<'r> BodyLowerer<'_, 'r, '_> {
    /// Цикл по `start..bound` (`..=` при `inclusive`). `state` — значения,
    /// которые тело получает и возвращает на каждой итерации; тело
    /// возвращает `None`, если управление ушло. Результат — итог слияния
    /// выходов и значения состояния после исчерпания счётчика.
    #[allow(clippy::too_many_arguments)]
    fn counted_loop(
        &mut self,
        start: ValueId,
        bound: ValueId,
        inclusive: bool,
        state: Vec<Typed>,
        scanned: &thir::Block,
        span: Span,
        value: bool,
        mut body: impl FnMut(&mut Self, ValueId, Vec<Typed>) -> Result<Option<Vec<ValueId>>>,
    ) -> Result<(Out, Vec<Typed>)> {
        let base = self.vars.len();
        let carried = self.carried_vars(scanned, span)?;
        let state_types: Vec<Type> = state.iter().map(|value| value.ty.clone()).collect();
        let mut extra = vec![Type::Int];
        extra.extend(state_types.iter().cloned());
        let (head, head_params) = self.block_for_vars(&extra, &carried);
        let index = head_params[0];
        let state_params: Vec<Typed> = head_params[1..=state.len()]
            .iter()
            .zip(&state_types)
            .map(|(value, ty)| Typed {
                value: *value,
                ty: ty.clone(),
            })
            .collect();
        let mut args = vec![start];
        args.extend(state.iter().map(|value| value.value));
        args.extend(self.carried_args(&carried, span));
        self.b
            .terminate(TermKind::Br(Target { block: head, args }), span);
        self.b.switch_to(head);
        self.bind_carried(&carried, &head_params[1 + state.len()..]);
        let more = self.emit(
            InstKind::IntCompare {
                op: if inclusive {
                    CompareOp::Le
                } else {
                    CompareOp::Lt
                },
                left: index,
                right: bound,
            },
            Type::Bool,
            span,
        );
        let iteration = self.b.new_block();
        let finished = self.b.new_block();
        self.b.terminate(
            TermKind::Cond {
                condition: more.value,
                then_target: Target::new(iteration),
                else_target: Target::new(finished),
            },
            span,
        );
        self.b.switch_to(finished);
        let exhausted = if value {
            let last = self.last_iteration(&state_params, span);
            self.arm(Out::Value(last))
        } else {
            self.arm(Out::Unit)
        }
        .expect("the exhausted edge is open");
        let (step, step_params) = self.block_for_vars(&state_types, &carried);

        self.b.switch_to(iteration);
        self.loops.push(LoopFrame {
            next: step,
            state: state_params.iter().map(|value| value.value).collect(),
            carried: carried.clone(),
            exits: vec![exhausted],
            base,
            outer: self.top_cleanup(),
            retire: None,
            want: value,
        });
        let body_out = body(self, index, state_params.clone());
        if let Ok(Some(next_state)) = &body_out
            && self.b.is_open() {
                let mut args = next_state.clone();
                args.extend(self.carried_args(&carried, span));
                self.b
                    .terminate(TermKind::Br(Target { block: step, args }), span);
            }
        let frame = self.loops.pop().expect("loop frame pushed above");
        body_out?;

        self.b.switch_to(step);
        self.bind_carried(&carried, &step_params[state.len()..]);
        // Следующее значение счётчика: `int` точный (R01), переполнения нет.
        let one = self.constant(Constant::Int(IntValue::from_i64(1)), span);
        let advanced = self.emit(
            InstKind::IntBinary {
                op: IntBinaryOp::Add,
                left: index,
                right: one.value,
            },
            Type::Int,
            span,
        );
        let mut args = vec![advanced.value];
        args.extend(step_params[..state.len()].iter().copied());
        args.extend(self.carried_args(&carried, span));
        self.b
            .terminate(TermKind::Br(Target { block: head, args }), span);
        let out = self.join(frame.exits, frame.base, value, span)?;
        Ok((out, state_params))
    }

    /// `start..end`: проверка порядка границ (§12.4) и значения границ.
    pub(super) fn range_bounds(
        &mut self,
        start: &'r thir::Expr,
        end: &'r thir::Expr,
        span: Span,
    ) -> Result<Option<(ValueId, ValueId)>> {
        let Some(first) = self.value(start)? else {
            return Ok(None);
        };
        let Some(bound) = self.value(end)? else {
            return Ok(None);
        };
        let ordered = self.emit(
            InstKind::IntCompare {
                op: CompareOp::Le,
                left: first.value,
                right: bound.value,
            },
            Type::Bool,
            span,
        );
        let valid = self.b.new_block();
        let invalid = self.b.new_block();
        self.b.terminate(
            TermKind::Cond {
                condition: ordered.value,
                then_target: Target::new(valid),
                else_target: Target::new(invalid),
            },
            span,
        );
        self.b.switch_to(invalid);
        self.b.terminate(
            TermKind::Trap {
                code: TrapCode::Range,
                message: "Range start must be less than or equal to range end".to_string(),
            },
            span,
        );
        self.b.switch_to(valid);
        Ok(Some((first.value, bound.value)))
    }

    /// Источник обхода; `None` — управление ушло.
    ///
    /// `owner` owns a cursor or batching source (#483): the scope around a loop, the scope around a functional
    /// operation over a bound source, or the operation's own region over a temporary one (D2).
    /// A temporary array or dictionary is owned by the cleanup that reads it, the loop's scope or the
    /// operation's own region (#1251).
    fn source(&mut self, source: &'r thir::Source, owner: CleanupId, span: Span) -> Result<Option<Source>> {
        match source {
            thir::Source::Range {
                start,
                end,
                inclusive,
            } => Ok(self
                .range_bounds(start, end, span)?
                .map(|(start, end)| Source::Range {
                    start,
                    end,
                    inclusive: *inclusive,
                })),
            thir::Source::Array(expr) => {
                let Some(value) = self.value(expr)? else {
                    return Ok(None);
                };
                let value = self.take(value, expr.span);
                // A temporary source is read in place: the scope of the loop or of the functional operation owns
                // it, so a call its items are lent to cannot adopt them (#1251), as with cursors (#483).
                self.adopt_temporary(expr, &value, expr.span);
                if value.ty == Type::Range {
                    // Значение диапазона — тот же int-цикл до эксклюзивной границы.
                    let mut part = |end| {
                        self.emit(
                            InstKind::RangePart {
                                range: value.value,
                                end,
                            },
                            Type::Int,
                            expr.span,
                        )
                        .value
                    };
                    let (start, end) = (part(false), part(true));
                    return Ok(Some(Source::Range {
                        start,
                        end,
                        inclusive: false,
                    }));
                }
                let Type::Array(element) = &value.ty else {
                    return Err(unsupported(expr.span, "iteration over this value"));
                };
                Ok(Some(Source::Array {
                    array: value.value,
                    element: (**element).clone(),
                    size: None,
                    start: None,
                }))
            }
            thir::Source::Varargs(local) => {
                let var = self.local_var(*local, span)?;
                let value = self.vars[var].value.clone().expect("locals hold a value");
                let Type::Array(element) = &value.ty else {
                    unreachable!("variadic bindings are arrays")
                };
                Ok(Some(Source::Array {
                    array: value.value,
                    element: (**element).clone(),
                    size: None,
                    start: None,
                }))
            }
            thir::Source::Map(expr) => {
                let Some(value) = self.value(expr)? else {
                    return Ok(None);
                };
                let value = self.take(value, expr.span);
                self.adopt_temporary(expr, &value, expr.span);
                let Type::Map(key, item) = &value.ty else {
                    unreachable!("map sources are maps")
                };
                let keys = self.emit(
                    InstKind::MapKeys(value.value),
                    Type::Array(key.clone()),
                    expr.span,
                );
                let values = self.emit(
                    InstKind::MapValues(value.value),
                    Type::Array(item.clone()),
                    expr.span,
                );
                Ok(Some(Source::Map {
                    keys: keys.value,
                    values: values.value,
                    key: (**key).clone(),
                    value: (**item).clone(),
                }))
            }
            thir::Source::Iterating(expr) => self.cursor_source(expr, owner),
            thir::Source::Batching(expr) => self.batch_source(expr, owner),
        }
    }

    /// `Batching<T>`: значение источника; пачки берёт сам цикл.
    fn batch_source(&mut self, expr: &'r thir::Expr, owner: CleanupId) -> Result<Option<Source>> {
        let reg = self.ctx.reg;
        let Some(batching) = reg.standard.batching else {
            return Err(unsupported(expr.span, "iteration without collections/iteration"));
        };
        let Some(crate::analysis::ty::Ty::Role(_, args)) = &expr.ty else {
            return Err(unsupported(expr.span, "iteration over this value"));
        };
        let element = self.ctx.ir_type(&args[0].subst(&self.env), expr.span)?;
        let Some(batch) = reg.roles[batching.0]
            .methods
            .iter()
            .position(|method| method.name == "batch" && method.params.is_empty())
        else {
            return Err(unsupported(expr.span, "this iteration protocol"));
        };
        let Some(value) = self.value(expr)? else {
            return Ok(None);
        };
        Ok(Some(Source::Batch {
            source: value,
            element,
            batch,
            owner,
        }))
    }

    /// Цикл по пачкам (#465), вложенный: внешний заголовок берёт пачку
    /// (пустая завершает цикл), начало пачки открывает её регион и отдаёт ему
    /// пачку, внутренний заголовок идёт по массиву, конец пачки закрывает
    /// регион и возвращается за следующей (#483, #484). `next` — следующий
    /// элемент, `last` закрывает и регион пачки.
    #[allow(clippy::too_many_arguments)]
    fn batch_loop(
        &mut self,
        source: Typed,
        element: Type,
        (slot, owner): (usize, CleanupId),
        state: Vec<Typed>,
        scanned: &thir::Block,
        span: Span,
        value: bool,
        mut body: impl FnMut(&mut Self, Vec<Typed>, Vec<Typed>) -> Result<Option<Vec<ValueId>>>,
    ) -> Result<(Out, Vec<Typed>)> {
        // The scope of the loop owns its source, as a `let` owns its value.
        self.adopt_into(owner, &source, span);
        let batch_type = Type::Array(Box::new(element.clone()));
        let base = self.vars.len();
        let carried = self.carried_vars(scanned, span)?;
        let state_types: Vec<Type> = state.iter().map(|value| value.ty.clone()).collect();

        // The outer header asks for the next batch: one call per batch.
        let (refill, refill_params) = self.block_for_vars(&state_types, &carried);
        let mut args: Vec<ValueId> = state.iter().map(|value| value.value).collect();
        args.extend(self.carried_args(&carried, span));
        self.b.terminate(TermKind::Br(Target { block: refill, args }), span);
        self.b.switch_to(refill);
        self.bind_carried(&carried, &refill_params[state.len()..]);
        let refill_state: Vec<Typed> = refill_params[..state.len()]
            .iter()
            .zip(&state_types)
            .map(|(value, ty)| Typed {
                value: *value,
                ty: ty.clone(),
            })
            .collect();
        let batch = self.emit_untracked(
            InstKind::CallRole {
                receiver: source.value,
                slot,
                args: Vec::new(),
            },
            batch_type,
            span,
        );
        let size = self.emit(InstKind::ArrayLen(batch.value), Type::Int, span);
        let none = self.constant(Constant::Int(IntValue::from_i64(0)), span);
        let empty = self.emit(
            InstKind::IntCompare {
                op: CompareOp::Eq,
                left: size.value,
                right: none.value,
            },
            Type::Bool,
            span,
        );
        let finished = self.b.new_block();
        let started = self.b.new_block();
        self.b.terminate(
            TermKind::Cond {
                condition: empty.value,
                then_target: Target::new(finished),
                else_target: Target::new(started),
            },
            span,
        );
        self.b.switch_to(finished);
        let exhausted = if value {
            let last = self.last_iteration(&refill_state, span);
            self.arm(Out::Value(last))
        } else {
            self.arm(Out::Unit)
        }
        .expect("the exhausted edge is open");

        // A batch belongs to its own region while it is walked.
        self.b.switch_to(started);
        let traversal = self.open_traversal(span);
        if let Some(region) = self.traversal_region(traversal) {
            self.adopt(region, &batch, span);
        }
        let zero = self.constant(Constant::Int(IntValue::from_i64(0)), span);
        let mut extra = vec![Type::Int];
        extra.extend(state_types.iter().cloned());
        let (head, head_params) = self.block_for_vars(&extra, &carried);
        let mut args = vec![zero.value];
        args.extend(refill_state.iter().map(|value| value.value));
        args.extend(self.carried_args(&carried, span));
        self.b.terminate(TermKind::Br(Target { block: head, args }), span);
        self.b.switch_to(head);
        self.bind_carried(&carried, &head_params[1 + state.len()..]);
        let index = head_params[0];
        let state_params: Vec<Typed> = head_params[1..=state.len()]
            .iter()
            .zip(&state_types)
            .map(|(value, ty)| Typed {
                value: *value,
                ty: ty.clone(),
            })
            .collect();
        let within = self.emit(
            InstKind::IntCompare {
                op: CompareOp::Lt,
                left: index,
                right: size.value,
            },
            Type::Bool,
            span,
        );
        let iteration = self.b.new_block();
        let done = self.b.new_block();
        self.b.terminate(
            TermKind::Cond {
                condition: within.value,
                then_target: Target::new(iteration),
                else_target: Target::new(done),
            },
            span,
        );
        // The batch is walked: its region closes, then the next batch.
        self.b.switch_to(done);
        if self.exit_scopes(self.position(traversal), None, span)? {
            let mut args: Vec<ValueId> = state_params.iter().map(|value| value.value).collect();
            args.extend(self.carried_args(&carried, span));
            self.b.terminate(TermKind::Br(Target { block: refill, args }), span);
        }
        let (step, step_params) = self.block_for_vars(&state_types, &carried);

        self.b.switch_to(iteration);
        self.sync_unwind();
        self.loops.push(LoopFrame {
            next: step,
            state: state_params.iter().map(|value| value.value).collect(),
            carried: carried.clone(),
            exits: vec![exhausted],
            base,
            outer: self.top_cleanup(),
            retire: Some(traversal),
            want: value,
        });
        let current = self.emit(InstKind::ArrayGet { array: batch.value, index }, element, span);
        let body_out = body(self, vec![current], state_params.clone());
        if let Ok(Some(next_state)) = &body_out
            && self.b.is_open()
        {
            let mut args = next_state.clone();
            args.extend(self.carried_args(&carried, span));
            self.b
                .terminate(TermKind::Br(Target { block: step, args }), span);
        }
        let frame = self.loops.pop().expect("loop frame pushed above");
        body_out?;

        self.b.switch_to(step);
        self.bind_carried(&carried, &step_params[state.len()..]);
        let one = self.constant(Constant::Int(IntValue::from_i64(1)), span);
        let advanced = self.emit(
            InstKind::IntBinary {
                op: IntBinaryOp::Add,
                left: index,
                right: one.value,
            },
            Type::Int,
            span,
        );
        let mut args = vec![advanced.value];
        args.extend(step_params[..state.len()].iter().copied());
        args.extend(self.carried_args(&carried, span));
        self.b
            .terminate(TermKind::Br(Target { block: head, args }), span);
        self.close_traversal(span)?;
        let out = self.join(frame.exits, frame.base, value, span)?;
        // The state after the loop is the outer header's: it dominates every
        // exit, the exhausted one and `last` from inside a batch.
        Ok((out, refill_state))
    }

    /// `Iterating<T>`: один `cursor()` перед обходом (§9.9).
    fn cursor_source(&mut self, expr: &'r thir::Expr, owner: CleanupId) -> Result<Option<Source>> {
        let reg = self.ctx.reg;
        let (Some(iterating), Some(cursor_role)) = (reg.standard.iterating, reg.standard.cursor)
        else {
            return Err(unsupported(
                expr.span,
                "iteration without collections/iteration",
            ));
        };
        let Some(crate::analysis::ty::Ty::Role(_, args)) = &expr.ty else {
            return Err(unsupported(expr.span, "iteration over this value"));
        };
        let element_decl = args[0].subst(&self.env);
        let element = self.ctx.ir_type(&element_decl, expr.span)?;
        let cursor_id = self
            .ctx
            .role_instance(cursor_role, vec![element_decl], expr.span)?;
        let slot = |role: crate::analysis::ty::RoleId, name: &str| {
            reg.roles[role.0]
                .methods
                .iter()
                .position(|method| method.name == name && method.params.is_empty())
        };
        let (Some(open), Some(available), Some(item), Some(successor)) = (
            slot(iterating, "cursor"),
            slot(cursor_role, "available"),
            slot(cursor_role, "item"),
            slot(cursor_role, "successor"),
        ) else {
            return Err(unsupported(expr.span, "this iteration protocol"));
        };
        let Some(value) = self.value(expr)? else {
            return Ok(None);
        };
        // The scope of the loop owns its source, as a `let` owns its value
        // (#483): what the source reaches then outlives every cursor, while
        // each cursor stays free and lives one step.
        self.adopt_into(owner, &value, expr.span);
        // The first step's region owns the initial cursor (cursor_loop).
        let cursor = self.emit_untracked(
            InstKind::CallRole {
                receiver: value.value,
                slot: open,
                args: Vec::new(),
            },
            Type::Role(cursor_id),
            expr.span,
        );
        Ok(Some(Source::Cursor {
            cursor,
            element,
            available,
            item,
            successor,
        }))
    }

    /// Цикл по курсору: заголовок получает текущий курсор и состояние; на
    /// каждой итерации `available()`, `item()`, тело, затем `successor()`.
    ///
    /// Each step has a region of its own (#483, #484), opened in the header:
    /// it owns the current cursor before `available()`, so no call takes it
    /// and destroys what it reaches. `successor()` is not tracked by the
    /// scope around the loop; the step's region closes keeping the new
    /// cursor, which destroys the superseded one and what only it reached,
    /// once, and hands the rest on to the next step's region. No record of a
    /// past cursor stays behind. `last` closes the step's region too.
    #[allow(clippy::too_many_arguments)]
    fn cursor_loop(
        &mut self,
        start: Typed,
        element: Type,
        (available, item, successor): (usize, usize, usize),
        state: Vec<Typed>,
        scanned: &thir::Block,
        span: Span,
        value: bool,
        mut body: impl FnMut(&mut Self, Vec<Typed>, Vec<Typed>) -> Result<Option<Vec<ValueId>>>,
    ) -> Result<(Out, Vec<Typed>)> {
        let base = self.vars.len();
        let carried = self.carried_vars(scanned, span)?;
        let state_types: Vec<Type> = state.iter().map(|value| value.ty.clone()).collect();
        let mut extra = vec![start.ty.clone()];
        extra.extend(state_types.iter().cloned());
        let (head, head_params) = self.block_for_vars(&extra, &carried);
        let cursor = head_params[0];
        let state_params: Vec<Typed> = head_params[1..=state.len()]
            .iter()
            .zip(&state_types)
            .map(|(value, ty)| Typed {
                value: *value,
                ty: ty.clone(),
            })
            .collect();
        let mut args = vec![start.value];
        args.extend(state.iter().map(|value| value.value));
        args.extend(self.carried_args(&carried, span));
        self.b
            .terminate(TermKind::Br(Target { block: head, args }), span);
        self.b.switch_to(head);
        self.bind_carried(&carried, &head_params[1 + state.len()..]);
        let traversal = self.open_traversal(span);
        if let Some(region) = self.traversal_region(traversal) {
            self.adopt(
                region,
                &Typed {
                    value: cursor,
                    ty: start.ty.clone(),
                },
                span,
            );
        }
        let more = self.emit(
            InstKind::CallRole {
                receiver: cursor,
                slot: available,
                args: Vec::new(),
            },
            Type::Bool,
            span,
        );
        let iteration = self.b.new_block();
        let finished = self.b.new_block();
        self.b.terminate(
            TermKind::Cond {
                condition: more.value,
                then_target: Target::new(iteration),
                else_target: Target::new(finished),
            },
            span,
        );
        // Exhausted: the last cursor's region closes with nothing kept.
        self.b.switch_to(finished);
        let exhausted = if self.exit_scopes(self.position(traversal), None, span)? {
            if value {
                let last = self.last_iteration(&state_params, span);
                self.arm(Out::Value(last))
            } else {
                self.arm(Out::Unit)
            }
        } else {
            None
        };
        let (step, step_params) = self.block_for_vars(&state_types, &carried);

        self.b.switch_to(iteration);
        self.sync_unwind();
        self.loops.push(LoopFrame {
            next: step,
            state: state_params.iter().map(|value| value.value).collect(),
            carried: carried.clone(),
            exits: exhausted.into_iter().collect(),
            base,
            outer: self.top_cleanup(),
            retire: Some(traversal),
            want: value,
        });
        // A fresh item is read in place by the step: the step's region owns it, so a call the body lends it to
        // cannot adopt it, and one the body keeps moves out with `hand_to` (#1251).
        let current = self.emit_untracked(
            InstKind::CallRole {
                receiver: cursor,
                slot: item,
                args: Vec::new(),
            },
            element,
            span,
        );
        if let Some(region) = self.traversal_region(traversal) {
            self.adopt(region, &current, span);
        }
        let body_out = body(self, vec![current], state_params.clone());
        if let Ok(Some(next_state)) = &body_out
            && self.b.is_open() {
                let mut args = next_state.clone();
                args.extend(self.carried_args(&carried, span));
                self.b
                    .terminate(TermKind::Br(Target { block: step, args }), span);
            }
        let frame = self.loops.pop().expect("loop frame pushed above");
        body_out?;

        self.b.switch_to(step);
        self.bind_carried(&carried, &step_params[state.len()..]);
        let advanced = self.emit_untracked(
            InstKind::CallRole {
                receiver: cursor,
                slot: successor,
                args: Vec::new(),
            },
            start.ty.clone(),
            span,
        );
        // The superseded cursor goes with its step; the new one is kept.
        if self.exit_scopes(self.position(traversal), Some(&advanced), span)? {
            let mut args = vec![advanced.value];
            args.extend(step_params[..state.len()].iter().copied());
            args.extend(self.carried_args(&carried, span));
            self.b
                .terminate(TermKind::Br(Target { block: head, args }), span);
        }
        self.close_traversal(span)?;
        let out = self.join(frame.exits, frame.base, value, span)?;
        Ok((out, state_params))
    }

    /// #1171: how many elements a traversal of `source` visits, when that is known before it starts: the
    /// length of a range (its end less its start, one more when inclusive; the runtime treats a negative or huge
    /// count as no hint), an array or a dictionary. Cursors and batches are not counted.
    fn source_count(&mut self, source: &mut Source, span: Span) -> Option<ValueId> {
        match source {
            &mut Source::Range { start, end, inclusive } => {
                let difference = self
                    .emit(InstKind::IntBinary { op: IntBinaryOp::Sub, left: end, right: start }, Type::Int, span)
                    .value;
                if !inclusive {
                    return Some(difference);
                }
                let one = self.constant(Constant::Int(IntValue::from_i64(1)), span).value;
                Some(self.emit(InstKind::IntBinary { op: IntBinaryOp::Add, left: difference, right: one }, Type::Int, span).value)
            }
            Source::Array { array, size, .. } => {
                // The traversal reads the same length instead of taking it again.
                let length = self.emit(InstKind::ArrayLen(*array), Type::Int, span).value;
                *size = Some(length);
                Some(length)
            }
            Source::Map { keys, .. } => Some(self.emit(InstKind::ArrayLen(*keys), Type::Int, span).value),
            Source::Cursor { .. } | Source::Batch { .. } => None,
        }
    }

    /// Обход источника: тело получает элемент(ы) и состояние.
    fn traverse(
        &mut self,
        source: Source,
        state: Vec<Typed>,
        scanned: &thir::Block,
        span: Span,
        body: impl FnMut(&mut Self, Vec<Typed>, Vec<Typed>) -> Result<Option<Vec<ValueId>>>,
    ) -> Result<(Out, Vec<Typed>)> {
        self.traverse_with(source, state, scanned, span, false, body)
    }

    /// Обход; `value` — `for` в позиции значения: состояние `[ran, last]`,
    /// выходы (исчерпание и `last v`) сливаются значением.
    fn traverse_with(
        &mut self,
        source: Source,
        state: Vec<Typed>,
        scanned: &thir::Block,
        span: Span,
        as_value: bool,
        mut body: impl FnMut(&mut Self, Vec<Typed>, Vec<Typed>) -> Result<Option<Vec<ValueId>>>,
    ) -> Result<(Out, Vec<Typed>)> {
        if source.untagged() {
            return Ok((Out::Unit, state));
        }
        match source {
            Source::Range {
                start,
                end,
                inclusive,
            } => self.counted_loop(
                start,
                end,
                inclusive,
                state,
                scanned,
                span,
                as_value,
                |lowerer, index, state| {
                    let index = Typed {
                        value: index,
                        ty: Type::Int,
                    };
                    body(lowerer, vec![index], state)
                },
            ),
            Source::Array { array, element, size, start } => {
                let zero = self.constant(Constant::Int(IntValue::from_i64(0)), span);
                let size = size.unwrap_or_else(|| self.emit(InstKind::ArrayLen(array), Type::Int, span).value);
                self.counted_loop(
                    start.unwrap_or(zero.value),
                    size,
                    false,
                    state,
                    scanned,
                    span,
                    as_value,
                    |lowerer, index, state| {
                        let item = lowerer.emit(
                            InstKind::ArrayGet { array, index },
                            element.clone(),
                            span,
                        );
                        body(lowerer, vec![item], state)
                    },
                )
            }
            Source::Map {
                keys,
                values,
                key,
                value,
            } => {
                let zero = self.constant(Constant::Int(IntValue::from_i64(0)), span);
                let size = self.emit(InstKind::ArrayLen(keys), Type::Int, span);
                self.counted_loop(
                    zero.value,
                    size.value,
                    false,
                    state,
                    scanned,
                    span,
                    as_value,
                    |lowerer, index, state| {
                        let k = lowerer.emit(
                            InstKind::ArrayGet { array: keys, index },
                            key.clone(),
                            span,
                        );
                        let v = lowerer.emit(
                            InstKind::ArrayGet {
                                array: values,
                                index,
                            },
                            value.clone(),
                            span,
                        );
                        body(lowerer, vec![k, v], state)
                    },
                )
            }
            Source::Cursor {
                cursor,
                element,
                available,
                item,
                successor,
            } => self.cursor_loop(
                cursor,
                element,
                (available, item, successor),
                state,
                scanned,
                span,
                as_value,
                body,
            ),
            Source::Batch {
                source,
                element,
                batch,
                owner,
            } => self.batch_loop(source, element, (batch, owner), state, scanned, span, as_value, body),
        }
    }

    /// `for source -> binding { body }`; `value` — сам `for` в позиции значения.
    pub(super) fn for_expr(
        &mut self,
        source: &'r thir::Source,
        binding: LocalId,
        body: &'r thir::Block,
        value: Option<&thir::Expr>,
        span: Span,
    ) -> Result<Out> {
        let owner = self.home_cleanup();
        let Some(source) = self.source(source, owner, span)? else {
            return Ok(Out::Diverged);
        };
        if let Some(expr) = value {
            return self.for_value(source, binding, body, expr, span);
        }
        let (out, _) = self.traverse(source, Vec::new(), body, span, |lowerer, mut items, _| {
            lowerer.push_scope();
            lowerer.bind_local(binding, items.remove(0));
            let out = lowerer.block(body, false);
            lowerer.pop_scope();
            out?;
            Ok(Some(Vec::new()))
        })?;
        Ok(out)
    }

    /// Значение `for` — значение тела последней итерации. Состояние обхода —
    /// признак «тело исполнялось» и последнее значение (`undef` до первой
    /// итерации); без итераций — ошибка Perl `A void result cannot be used as
    /// a value` (анализ предупреждает, если источник может быть пуст).
    fn for_value(
        &mut self,
        source: Source,
        binding: LocalId,
        body: &'r thir::Block,
        expr: &thir::Expr,
        span: Span,
    ) -> Result<Out> {
        let ty = self.expr_type(expr)?.taken();
        let ran = self.constant(Constant::Bool(false), span);
        let last = self.emit(InstKind::Undef, ty.clone(), span);
        let (out, _) = self.traverse_with(
            source,
            vec![ran, last],
            body,
            span,
            true,
            |lowerer, mut items, _| {
                lowerer.push_scope();
                lowerer.bind_local(binding, items.remove(0));
                let out = lowerer.block(body, true);
                lowerer.pop_scope();
                match out? {
                    Out::Value(value) => {
                        let value = lowerer.normalize(&value, &ty, span);
                        let ran = lowerer.constant(Constant::Bool(true), span);
                        Ok(Some(vec![ran.value, value.value]))
                    }
                    Out::Diverged => Ok(None),
                    Out::Unit => Err(crate::lowering::LoweringError::internal(
                        body.span,
                        "a for body in value position produced no value",
                    )),
                }
            },
        )?;
        Ok(out)
    }

    /// Исчерпание обхода-значения: последнее значение, если тело исполнялось.
    fn last_iteration(&mut self, state: &[Typed], span: Span) -> Typed {
        let done = self.b.new_block();
        let missing = self.b.new_block();
        self.b.terminate(
            TermKind::Cond {
                condition: state[0].value,
                then_target: Target::new(done),
                else_target: Target::new(missing),
            },
            span,
        );
        self.b.switch_to(missing);
        self.sync_unwind();
        self.b.terminate(
            TermKind::Trap {
                code: TrapCode::Empty,
                message: "A void result cannot be used as a value".to_string(),
            },
            span,
        );
        self.b.switch_to(done);
        self.sync_unwind();
        state[1].clone()
    }

    /// `sink <- source` (§15): `sink.write(source)` через роль `Writing`, source —
    /// ссылка `ByteSource` (строка и `@byte` — через адаптеры); `source...`
    /// пишет элементы по порядку. Значение — исходный sink.
    pub(super) fn stream_write(
        &mut self,
        sink: &'r thir::Expr,
        source: &'r thir::Expr,
        unpack: bool,
        span: Span,
    ) -> Result<Out> {
        let reg = self.ctx.reg;
        let (Some(writing), Some(byte_source)) = (reg.standard.writing, reg.standard.byte_source)
        else {
            return Err(crate::lowering::LoweringError::internal(
                span,
                "`<-` without the io/stream roles",
            ));
        };
        let slot = reg.roles[writing.0]
            .methods
            .iter()
            .position(|method| method.name == "write")
            .expect("io/stream Writing declares write()");
        let Some(target) = self.value(sink)? else {
            return Ok(Out::Diverged);
        };
        let target = self.take(target, sink.span);
        let writing_id = self.ctx.role_instance(writing, Vec::new(), span)?;
        let writing_ty = Ty::role(writing);
        let writer = self.role_wrap(
            target.clone(),
            sink.ty.as_ref(),
            Some(&writing_ty),
            Type::Role(writing_id),
            sink.span,
        )?;
        let Some(value) = self.value(source)? else {
            return Ok(Out::Diverged);
        };
        let value = self.take(value, source.span);
        let byte_id = self.ctx.role_instance(byte_source, Vec::new(), span)?;
        let byte_ty = Ty::role(byte_source);
        let source_ty = source.ty.as_ref().map(|ty| ty.subst(&self.env).taken());
        let write = |lowerer: &mut Self, item: Typed, item_ty: Option<&Ty>| -> Result<()> {
            let item = lowerer.role_wrap(
                item,
                item_ty,
                Some(&byte_ty),
                Type::Role(byte_id),
                source.span,
            )?;
            lowerer.b.emit_void(
                InstKind::CallRole {
                    receiver: writer.value,
                    slot,
                    args: vec![item.value],
                },
                span,
            );
            Ok(())
        };
        if !unpack {
            write(self, value, source_ty.as_ref())?;
            return Ok(Out::Value(target));
        }
        let element_ty = match &source_ty {
            Some(Ty::Array(element) | Ty::Varargs(element)) => Some((**element).clone()),
            _ => None,
        };
        let Type::Array(element) = value.ty.clone() else {
            return Err(crate::lowering::LoweringError::internal(
                span,
                "`<- xs...` of a non-array",
            ));
        };
        let empty = thir::Block {
            stmts: Vec::new(),
            span,
        };
        let source = Source::Array {
            array: value.value,
            element: *element,
            size: None,
            start: None,
        };
        let (out, _) =
            self.traverse(source, Vec::new(), &empty, span, |lowerer, mut items, _| {
                write(lowerer, items.remove(0), element_ty.as_ref())?;
                Ok(Some(Vec::new()))
            })?;
        Ok(match out {
            Out::Diverged => Out::Diverged,
            _ => Out::Value(target),
        })
    }

    /// Тело функционального блока с привязками; `None` — управление ушло.
    fn functional_body(
        &mut self,
        bindings: &[LocalId],
        values: Vec<Typed>,
        body: &'r thir::Block,
    ) -> Result<Option<Typed>> {
        self.push_scope();
        for (local, value) in bindings.iter().zip(values) {
            self.bind_local(*local, value);
        }
        self.inlined += 1;
        let out = self.block(body, true);
        self.inlined -= 1;
        self.pop_scope();
        match out? {
            Out::Value(value) => Ok(Some(value)),
            Out::Diverged => Ok(None),
            Out::Unit => Err(crate::lowering::LoweringError::internal(
                body.span,
                "a functional block produced no value",
            )),
        }
    }

    /// `receiver.map() -> v { }`, `.filter() -> v { }`, `.reduce(init) -> acc, v { }`.
    ///
    /// A functional operation owns what it builds, and a temporary source it reads in place, in a region of its
    /// own, and closes it keeping the result (#1249, #1251): the result leaves fresh, and what the steps dropped
    /// and the unkept items of a temporary source die when the operation ends. A plain result over a source that
    /// is plain or a binding needs no region.
    pub(super) fn functional(
        &mut self,
        functional: &'r thir::Functional,
        expr: &'r thir::Expr,
        span: Span,
    ) -> Result<Out> {
        let result = self.expr_type(expr)?;
        let open = !self.ctx.is_plain(&result) || self.temporary_source(&functional.source)?;
        let around = self.home_cleanup();
        self.owning_result(open, span, |lowerer, home| lowerer.functional_in(functional, expr, (home, around), span))
    }

    /// Whether `source` is a non-plain temporary the operation reads in place (#1251): an array, a dictionary,
    /// an `Iterating` or a `Batching` that no binding names. The operation's region owns it, and it dies when the
    /// operation ends (D2); a bound source stays with its owner.
    fn temporary_source(&mut self, source: &thir::Source) -> Result<bool> {
        let expr = match source {
            thir::Source::Array(expr)
            | thir::Source::Map(expr)
            | thir::Source::Iterating(expr)
            | thir::Source::Batching(expr) => expr,
            thir::Source::Range { .. } | thir::Source::Varargs(_) => return Ok(false),
        };
        if !Self::is_temporary(expr) {
            return Ok(false);
        }
        let ty = self.expr_type(expr)?;
        Ok(!self.ctx.is_plain(&ty))
    }

    /// [`Self::functional`] inside the region of cleanup `home`. A temporary cursor or batching source is owned
    /// by that region (D2); a bound one by `around`, the scope around the operation, which adopts nothing it
    /// already owns (#483).
    fn functional_in(
        &mut self,
        functional: &'r thir::Functional,
        expr: &'r thir::Expr,
        (home, around): (CleanupId, CleanupId),
        span: Span,
    ) -> Result<Out> {
        let owner = if self.temporary_source(&functional.source)? { home } else { around };
        let Some(source) = self.source(&functional.source, owner, span)? else {
            return Ok(Out::Diverged);
        };
        if matches!(functional.op, FunctionalOp::ReduceFirst | FunctionalOp::AllAdjacent) {
            return self.postfix_functional(functional, expr, source, home, span);
        }
        self.functional_source(functional, expr, source, home, span)
    }

    /// #1571: check emptiness before reading the seed; no invented value of T.
    fn postfix_functional(
        &mut self,
        functional: &'r thir::Functional,
        expr: &'r thir::Expr,
        mut source: Source,
        home: CleanupId,
        span: Span,
    ) -> Result<Out> {
        let comparison = functional.op == FunctionalOp::AllAdjacent;
        let result = self.expr_type(expr)?;
        let zero = self.constant(Constant::Int(IntValue::from_i64(0)), span);
        let (start, bound, inclusive) = match &mut source {
            Source::Range { start, end, inclusive } => (*start, *end, *inclusive),
            Source::Array { array, size, .. } => {
                let length = self.emit(InstKind::ArrayLen(*array), Type::Int, span).value;
                *size = Some(length);
                (zero.value, length, false)
            }
            _ => unreachable!("postfix operations require an array or range"),
        };
        let present = self.emit(InstKind::IntCompare {
            op: if inclusive { CompareOp::Le } else { CompareOp::Lt },
            left: start, right: bound,
        }, Type::Bool, span);
        let base = self.vars.len();
        let nonempty = self.b.new_block();
        let empty = self.b.new_block();
        self.b.terminate(TermKind::Cond {
            condition: present.value,
            then_target: Target::new(nonempty), else_target: Target::new(empty),
        }, span);
        let env = self.snapshot();
        self.b.switch_to(empty);
        let value = if comparison {
            self.constant(Constant::Bool(true), span)
        } else {
            self.emit(InstKind::VariantNew { case: 1, fields: vec![] }, result.clone(), span)
        };
        let mut arms: Vec<Arm> = self.arm(Out::Value(value)).into_iter().collect();
        self.restore(&env);
        self.b.switch_to(nonempty);
        let first = match &source {
            Source::Range { .. } => Typed { value: start, ty: Type::Int },
            Source::Array { array, element, .. } => self.emit(
                InstKind::ArrayGet { array: *array, index: start }, element.clone(), span,
            ),
            _ => unreachable!("checked source"),
        };
        let one = self.constant(Constant::Int(IntValue::from_i64(1)), span);
        let next = self.emit(InstKind::IntBinary {
            op: IntBinaryOp::Add, left: start, right: one.value,
        }, Type::Int, span);
        match &mut source {
            Source::Range { start, .. } => *start = next.value,
            Source::Array { start, .. } => *start = Some(next.value),
            _ => unreachable!("checked source"),
        }
        self.push_scope();
        self.bind_local(functional.bindings[0], first);
        let out = self.functional_source(functional, expr, source, home, span)?;
        self.pop_scope();
        let out = match out {
            Out::Value(value) if !comparison => Out::Value(self.emit(
                InstKind::VariantNew { case: 0, fields: vec![value.value] }, result, span,
            )),
            out => out,
        };
        arms.extend(self.arm(out));
        self.join(arms, base, true, span)
    }

    // #1571: the seeded paths share ordinary reduction and short-circuit lowering.
    fn functional_source(
        &mut self,
        functional: &'r thir::Functional,
        expr: &'r thir::Expr,
        mut source: Source,
        home: CleanupId,
        span: Span,
    ) -> Result<Out> {
        let items = source.items();
        let is_map = matches!(source, Source::Map { .. });
        let body = &functional.body;
        let bindings = &functional.bindings;
        match functional.op {
            FunctionalOp::Map => {
                let result = self.expr_type(expr)?;
                let Type::Array(output) = result.clone() else {
                    unreachable!("map produces an array")
                };
                if source.untagged() {
                    return Ok(Out::Value(self.emit(
                        InstKind::ArrayNew(Vec::new()),
                        result,
                        span,
                    )));
                }
                // #1171: a map over a range, an array or a dictionary knows its length: the builder gets that
                // much room up front (no growth, and its buffer becomes the array in place).
                let builder = match self.source_count(&mut source, span) {
                    Some(count) => self.emit(InstKind::BuilderSized(count), Type::Builder(output.clone()), span),
                    None => self.emit(InstKind::BuilderNew, Type::Builder(output.clone()), span),
                };
                let (out, state) = self.traverse(
                    source,
                    vec![builder],
                    body,
                    span,
                    |lowerer, items, state| {
                        let Some(value) = lowerer.functional_body(bindings, items, body)? else {
                            return Ok(None);
                        };
                        let value = lowerer.normalize(&value, &output, span);
                        // What the result reaches belongs to the scope of the map,
                        // not to a traversal step that ends before it (#484).
                        lowerer.hand_to(home, &value, span);
                        let pushed = lowerer.emit(
                            InstKind::BuilderPush {
                                builder: state[0].value,
                                value: value.value,
                            },
                            state[0].ty.clone(),
                            span,
                        );
                        Ok(Some(vec![pushed.value]))
                    },
                )?;
                self.finish_builder(out, &state[0], span)
            }
            FunctionalOp::Filter => {
                if source.untagged() {
                    let never = Box::new(Type::Never);
                    let empty = self.emit(InstKind::ArrayNew(Vec::new()), Type::Array(never), span);
                    return Ok(Out::Value(empty));
                }
                let builder = if is_map {
                    self.emit(
                        InstKind::MapBuilderNew,
                        Type::MapBuilder(Box::new(items[0].clone()), Box::new(items[1].clone())),
                        span,
                    )
                } else {
                    self.emit(
                        InstKind::BuilderNew,
                        Type::Builder(Box::new(items[0].clone())),
                        span,
                    )
                };
                let (out, state) = self.traverse(
                    source,
                    vec![builder],
                    body,
                    span,
                    |lowerer, items, state| {
                        let Some(keep) = lowerer.functional_body(bindings, items.clone(), body)?
                        else {
                            return Ok(None);
                        };
                        let builder = state[0].clone();
                        let push = lowerer.b.new_block();
                        let skip = lowerer.b.new_block();
                        let (join, joined) =
                            lowerer.block_with(&[], std::slice::from_ref(&builder.ty));
                        lowerer.b.terminate(
                            TermKind::Cond {
                                condition: keep.value,
                                then_target: Target::new(push),
                                else_target: Target::new(skip),
                            },
                            body.span,
                        );
                        lowerer.b.switch_to(push);
                        for item in &items {
                            lowerer.hand_to(home, item, span);
                        }
                        let kind = match items.as_slice() {
                            [key, value] => InstKind::MapBuilderPut {
                                builder: builder.value,
                                key: key.value,
                                value: value.value,
                            },
                            [item] => InstKind::BuilderPush {
                                builder: builder.value,
                                value: item.value,
                            },
                            _ => unreachable!("sources yield one or two values"),
                        };
                        let pushed = lowerer.emit(kind, builder.ty.clone(), span);
                        lowerer.b.terminate(
                            TermKind::Br(Target {
                                block: join,
                                args: vec![pushed.value],
                            }),
                            span,
                        );
                        lowerer.b.switch_to(skip);
                        lowerer.b.terminate(
                            TermKind::Br(Target {
                                block: join,
                                args: vec![builder.value],
                            }),
                            span,
                        );
                        lowerer.b.switch_to(join);
                        lowerer.sync_unwind();
                        Ok(Some(vec![joined[0]]))
                    },
                )?;
                self.finish_builder(out, &state[0], span)
            }
            FunctionalOp::Any | FunctionalOp::All | FunctionalOp::Find | FunctionalOp::AllAdjacent => {
                self.early_exit(functional, source, span)
            }
            FunctionalOp::Reduce | FunctionalOp::ReduceFirst => {
                let initial = functional
                    .initial
                    .as_ref()
                    .expect("reduce has an initial value");
                if let Some(builder) = self.linear_accumulator(functional, expr, span)? {
                    return self.linear_reduce(functional, source, builder, span);
                }
                let result = self.expr_type(initial)?;
                if !self.ctx.ownership || self.ctx.is_plain(&result) {
                    let Some(start) = self.value(initial)? else {
                        return Ok(Out::Diverged);
                    };
                    let start = self.take(start, initial.span);
                    let accumulator = start.ty.clone();
                    let (out, state) =
                        self.traverse(source, vec![start], body, span, |lowerer, items, state| {
                            let mut values = vec![state[0].clone()];
                            values.extend(items);
                            let Some(value) = lowerer.functional_body(bindings, values, body)? else {
                                return Ok(None);
                            };
                            let value = lowerer.normalize(&value, &accumulator, span);
                            Ok(Some(vec![value.value]))
                        })?;
                    return Ok(match out {
                        Out::Diverged => Out::Diverged,
                        _ => Out::Value(state[0].clone()),
                    });
                }
                // The accumulator's region is not the one that owns a temporary source (#1251, Fable).
                let separate = self.temporary_source(&functional.source)?;
                self.owning_result(separate, span, |lowerer, own| {
                    lowerer.step_owned_reduce(functional, source, own, span)
                })
            }
        }
    }

    /// A `reduce` whose accumulator may hold a resource, owned step by step (#1249, Bible 11.11: each step is an
    /// iteration). The reduce's region `own` owns the start; each step opens a cleanup of its own, takes the
    /// incoming accumulator into it (`region.transfer`, whole when it is a packet, #1250), runs the body, takes in
    /// what the body kept of a cursor's or batch's step region, and closes keeping the new value, so what the value
    /// no longer reaches (a replaced accumulator, a dropped item) dies at the end of its step, after the step's
    /// defers; `own` then adopts the value whole. Never a track into `own`: it would hold the first links one by one
    /// and take packets apart at every step (`a_step_owned_reduce_by_transfer_and_adopt_is_linear`).
    fn step_owned_reduce(
        &mut self,
        functional: &'r thir::Functional,
        source: Source,
        own: CleanupId,
        span: Span,
    ) -> Result<Out> {
        let initial = functional.initial.as_ref().expect("reduce has an initial value");
        let (bindings, body) = (&functional.bindings, &functional.body);
        let Some(start) = self.value(initial)? else {
            return Ok(Out::Diverged);
        };
        let start = self.take(start, initial.span);
        // The start is owned before any step can lend it to a call (#1249).
        self.hand_to_tracked(own, &start, span);
        let accumulator = start.ty.clone();
        let (out, state) = self.traverse(source, vec![start], body, span, |lowerer, items, state| {
            lowerer.push_scope();
            let step = lowerer.top_cleanup();
            lowerer.open_cleanup(span);
            if let (Some(from), Some(to)) = (lowerer.region_at(own), lowerer.region_at(step)) {
                lowerer.b.emit_void(InstKind::RegionTransfer { from, to, value: state[0].value }, span);
            }
            let stepped = (|| {
                let mut values = vec![state[0].clone()];
                values.extend(items);
                let Some(value) = lowerer.functional_body(bindings, values, body)? else {
                    return Ok(None);
                };
                let value = lowerer.normalize(&value, &accumulator, span);
                lowerer.take_from_traversals(own, step, &value, span);
                let depth = lowerer.position(step);
                if !lowerer.exit_scopes(depth, Some(&value), span)? {
                    return Ok(None);
                }
                Ok(Some(value))
            })();
            let closed = match &stepped {
                Ok(_) => lowerer.close_cleanup(span),
                Err(_) => {
                    lowerer.cleanups.pop();
                    Ok(())
                }
            };
            lowerer.leave_scope();
            let stepped = stepped?;
            closed?;
            let Some(value) = stepped else {
                return Ok(None);
            };
            if let Some(region) = lowerer.region_at(own) {
                lowerer.adopt(region, &value, span);
            }
            Ok(Some(vec![value.value]))
        })?;
        Ok(match out {
            Out::Diverged => Out::Diverged,
            _ => Out::Value(state[0].clone()),
        })
    }

    /// A functional operation's own region (#1249, #1251), when `open`: it
    /// closes keeping the result, as a block does, so the result leaves
    /// fresh and a call, a spawned task or a send that takes it adopts it,
    /// while every step's walk stops at what earlier steps handed to the
    /// region. `build` gets the cleanup that owns (the one around, when no
    /// region is opened).
    fn owning_result(
        &mut self,
        open: bool,
        span: Span,
        build: impl FnOnce(&mut Self, CleanupId) -> Result<Out>,
    ) -> Result<Out> {
        if !self.ctx.ownership || !open {
            let home = self.home_cleanup();
            return build(self, home);
        }
        self.push_scope();
        let own = self.top_cleanup();
        self.open_cleanup(span);
        let built = build(self, own).and_then(|out| {
            if self.b.is_open() {
                let payload = match &out {
                    Out::Value(value) => Some(value.clone()),
                    _ => None,
                };
                let depth = self.position(own);
                if !self.exit_scopes(depth, payload.as_ref(), span)? {
                    return Ok(Out::Diverged);
                }
            }
            Ok(out)
        });
        let closed = match &built {
            Ok(_) => self.close_cleanup(span),
            Err(_) => {
                self.cleanups.pop();
                Ok(())
            }
        };
        self.leave_scope();
        let out = built?;
        closed?;
        // The result left the region fresh: the scope around tracks it, as a block's value.
        if let Out::Value(value) = &out {
            self.track(value, span);
        }
        Ok(out)
    }

    /// Is `expr` the empty map: `[:]`, or a name bound to it in this body (#1710)?
    pub(super) fn is_empty_map(&self, expr: &thir::Expr) -> bool {
        match &expr.kind {
            thir::ExprKind::Map(entries) => entries.is_empty(),
            thir::ExprKind::Local(local) => self.empty_maps.contains(local),
            _ => false,
        }
    }

    /// The builder type of a `reduce` whose array or map accumulator is used
    /// only as the value its block returns — alone, or as the left end of
    /// `acc + ...` — so it can grow in place (#243): appending one element
    /// is amortized O(1) instead of a copy of everything gathered so far.
    /// Nothing else can hold an intermediate accumulator, so no one sees it
    /// change. A map accumulator grows by literals; the block may read it
    /// (#1698) unless its values may hold a resource, and such a map starts
    /// from `[:]` only. Any other starts from the map it is given, which
    /// keeps its own entries (#1852).
    fn linear_accumulator(
        &mut self,
        functional: &'r thir::Functional,
        expr: &'r thir::Expr,
        span: Span,
    ) -> Result<Option<Type>> {
        let (Some(&acc), Some(initial)) = (functional.bindings.first(), functional.initial.as_ref()) else {
            return Ok(None);
        };
        let (builder, reads) = match self.expr_type(expr)? {
            Type::Array(element) if !matches!(*element, Type::Never) => (Type::Builder(element), false),
            Type::Map(key, value) if !matches!(*key, Type::Never) => {
                let plain = !self.ctx.ownership || self.ctx.is_plain(&value);
                if !plain && !self.is_empty_map(initial) {
                    return Ok(None);
                }
                (Type::MapBuilder(key, value), plain)
            }
            _ => return Ok(None),
        };
        let map = matches!(builder, Type::MapBuilder(..));
        let _ = span;
        Ok(thir::linear_accumulator(&functional.body, acc, map, reads).then_some(builder))
    }

    /// `reduce` over a builder: the start is copied into it once, the block
    /// pushes onto it (`collection_operator`), the result is finished once.
    fn linear_reduce(
        &mut self,
        functional: &'r thir::Functional,
        source: Source,
        builder: Type,
        span: Span,
    ) -> Result<Out> {
        let initial = functional.initial.as_ref().expect("reduce has an initial value");
        let array = matches!(builder, Type::Builder(_));
        let empty = matches!(&initial.kind, thir::ExprKind::Array(parts) if parts.is_empty())
            || self.is_empty_map(initial);
        let mut state = match (array, empty) {
            (true, _) => self.emit(InstKind::BuilderNew, builder.clone(), span),
            (false, true) => self.emit(InstKind::MapBuilderNew, builder.clone(), span),
            (false, false) => {
                let Some(start) = self.value(initial)? else {
                    return Ok(Out::Diverged);
                };
                self.emit(InstKind::MapBuilderFrom(start.value), builder.clone(), span)
            }
        };
        if array && !empty {
            let Some(start) = self.value(initial)? else {
                return Ok(Out::Diverged);
            };
            state = self.emit(
                InstKind::BuilderAppend { builder: state.value, array: start.value },
                builder.clone(),
                span,
            );
        }
        let bindings = &functional.bindings;
        let body = &functional.body;
        self.builder_homes.push(self.home_cleanup());
        let traversed = self.traverse(source, vec![state], body, span, |lowerer, items, state| {
            let mut values = vec![state[0].clone()];
            values.extend(items);
            let Some(value) = lowerer.functional_body(bindings, values, body)? else {
                return Ok(None);
            };
            Ok(Some(vec![value.value]))
        });
        self.builder_homes.pop();
        let (out, state) = traversed?;
        self.finish_builder(out, &state[0], span)
    }

    /// `any`/`all`/`find` (#150): a loop that leaves at the first item whose
    /// block decides — true for `any` and `find`, false for `all` — with the
    /// checker's `found` value (the item may be read in it), and otherwise
    /// ends with `initial`. The loop runs in value mode with the state
    /// `[ran = true, result = initial]`, so exhaustion yields `initial`.
    fn early_exit(&mut self, functional: &'r thir::Functional, source: Source, span: Span) -> Result<Out> {
        let initial = functional.initial.as_ref().expect("early exit has a default");
        let found = functional.found.as_deref().expect("early exit has a found value");
        let Some(default) = self.value(initial)? else {
            return Ok(Out::Diverged);
        };
        // An untagged `[]` has no item to decide: the value is the default
        // (`false`, `true`, `Maybe.none`), as map and filter give `[]` (#1002).
        if source.untagged() {
            return Ok(Out::Value(default));
        }
        let ran = self.constant(Constant::Bool(true), span);
        let decides = !matches!(functional.op, FunctionalOp::All | FunctionalOp::AllAdjacent);
        let bindings = if functional.op == FunctionalOp::AllAdjacent {
            &functional.bindings[1..]
        } else {
            &functional.bindings[..]
        };
        let body = &functional.body;
        let (out, _) = self.traverse_with(source, vec![ran, default], body, span, true, |lowerer, items, state| {
            let Some(verdict) = lowerer.functional_body(bindings, items.clone(), body)? else {
                return Ok(None);
            };
            let hit = lowerer.b.new_block();
            let miss = lowerer.b.new_block();
            let (then_target, else_target) = if decides { (hit, miss) } else { (miss, hit) };
            lowerer.b.terminate(
                TermKind::Cond {
                    condition: verdict.value,
                    then_target: Target::new(then_target),
                    else_target: Target::new(else_target),
                },
                body.span,
            );
            lowerer.b.switch_to(hit);
            lowerer.sync_unwind();
            lowerer.push_scope();
            for (local, item) in bindings.iter().zip(items) {
                lowerer.bind_local(*local, item);
            }
            let value = lowerer.value(found)?;
            lowerer.pop_scope();
            if let Some(value) = value {
                lowerer.leave_loop(value, span)?;
            }
            lowerer.b.switch_to(miss);
            lowerer.sync_unwind();
            Ok(Some(state.iter().map(|value| value.value).collect()))
        })?;
        Ok(out)
    }

    fn finish_builder(&mut self, out: Out, builder: &Typed, span: Span) -> Result<Out> {
        if matches!(out, Out::Diverged) {
            return Ok(Out::Diverged);
        }
        let (kind, ty) = match &builder.ty {
            Type::Builder(element) => (
                InstKind::BuilderFinish(builder.value),
                Type::Array(element.clone()),
            ),
            Type::MapBuilder(key, value) => (
                InstKind::MapBuilderFinish(builder.value),
                Type::Map(key.clone(), value.clone()),
            ),
            _ => unreachable!("the loop state is a builder"),
        };
        Ok(Out::Value(self.emit(kind, ty, span)))
    }

    /// `[a, b, 1..=3]`: диапазоны раскрываются сборщиком.
    pub(super) fn array_literal(
        &mut self,
        parts: &'r [ArrayPart],
        expr: &'r thir::Expr,
        span: Span,
    ) -> Result<Out> {
        enum Part {
            Value(Typed),
            Range(ValueId, ValueId, bool),
            Spread(ValueId),
        }
        let array_type = self.expr_type(expr)?;
        // Гетерогенный литерал — `@any` (R08): каждый элемент в box.
        let boxed = array_type == Type::Array(Box::new(Type::Any));
        // A range of boxed numbers is a loop too (#1718).
        if parts.iter().any(|part| match part {
            ArrayPart::Guarded { .. } | ArrayPart::Selected { .. } => true,
            ArrayPart::Range { .. } => boxed,
            _ => false,
        }) {
            return self.guarded_array(parts, array_type, boxed, span);
        }
        if parts.len() > LARGE_LITERAL {
            return self.streamed_array(parts, array_type, boxed, span);
        }
        let mut values = Vec::new();
        let mut waiting = self.waiting(parts.iter().flat_map(|part| match part {
            ArrayPart::Range { start, end, .. } => vec![start, end],
            ArrayPart::Spread(value) | ArrayPart::Value(value) => vec![value],
            ArrayPart::Guarded { .. } | ArrayPart::Selected { .. } => Vec::new(),
        }));
        for part in parts {
            match part {
                ArrayPart::Guarded { .. } | ArrayPart::Selected { .. } => unreachable!("a guarded or selected literal is built by guarded_array"),
                ArrayPart::Range {
                    start,
                    end,
                    inclusive,
                } => {
                    let Some(first) = self.value(start)? else {
                        self.wait_over(waiting, span)?;
                        return Ok(Out::Diverged);
                    };
                    let Some(last) = self.value(end)? else {
                        self.wait_over(waiting, span)?;
                        return Ok(Out::Diverged);
                    };
                    self.wait(&mut waiting, start, &first, span);
                    self.wait(&mut waiting, end, &last, span);
                    values.push(Part::Range(first.value, last.value, *inclusive));
                }
                // #1600: the elements of an array, appended at once.
                ArrayPart::Spread(value) => {
                    let Some(array) = self.value(value)? else {
                        self.wait_over(waiting, span)?;
                        return Ok(Out::Diverged);
                    };
                    self.wait(&mut waiting, value, &array, span);
                    values.push(Part::Spread(self.take(array, value.span).value));
                }
                // Сохранение в агрегат потребляет successor.
                ArrayPart::Value(value) => {
                    let Some(typed) = self.value(value)? else {
                        self.wait_over(waiting, span)?;
                        return Ok(Out::Diverged);
                    };
                    let typed = self.take(typed, value.span);
                    self.wait(&mut waiting, value, &typed, span);
                    let typed = if boxed && typed.ty != Type::Any {
                        self.emit(InstKind::AnyBox(typed.value), Type::Any, value.span)
                    } else {
                        typed
                    };
                    values.push(Part::Value(typed));
                }
            }
        }
        self.wait_over(waiting, span)?;
        let finished = values;
        if finished.iter().all(|part| matches!(part, Part::Value(..))) {
            let ids = finished
                .into_iter()
                .map(|part| match part {
                    Part::Value(value) => value.value,
                    Part::Range(..) | Part::Spread(_) => unreachable!("checked above"),
                })
                .collect();
            return Ok(Out::Value(self.emit(
                InstKind::ArrayNew(ids),
                array_type,
                span,
            )));
        }
        let Type::Array(element) = &array_type else {
            unreachable!("array literals are arrays")
        };
        let builder_type = Type::Builder(element.clone());
        let mut builder = self.emit(InstKind::BuilderNew, builder_type.clone(), span);
        for part in finished {
            let kind = match part {
                Part::Value(value) => InstKind::BuilderPush {
                    builder: builder.value,
                    value: value.value,
                },
                Part::Range(start, end, inclusive) => InstKind::BuilderAppendRange {
                    builder: builder.value,
                    start,
                    end,
                    inclusive,
                },
                Part::Spread(array) => InstKind::BuilderAppend { builder: builder.value, array },
            };
            builder = self.emit(kind, builder_type.clone(), span);
        }
        Ok(Out::Value(self.emit(
            InstKind::BuilderFinish(builder.value),
            array_type,
            span,
        )))
    }

    /// Большой литерал: каждый элемент сразу уходит в сборщик, так что между
    /// элементами живы только сборщик и внешние значения (функцию можно
    /// обрабатывать независимо).
    fn streamed_array(
        &mut self,
        parts: &'r [ArrayPart],
        array_type: Type,
        boxed: bool,
        span: Span,
    ) -> Result<Out> {
        let Type::Array(element) = &array_type else {
            unreachable!("array literals are arrays")
        };
        let builder_type = Type::Builder(element.clone());
        let mut builder = self.emit(InstKind::BuilderNew, builder_type.clone(), span);
        for part in parts {
            let kind = match part {
                ArrayPart::Guarded { .. } | ArrayPart::Selected { .. } => unreachable!("a guarded or selected literal is built by guarded_array"),
                ArrayPart::Range {
                    start,
                    end,
                    inclusive,
                } => {
                    let Some(first) = self.value(start)? else {
                        return Ok(Out::Diverged);
                    };
                    let Some(last) = self.value(end)? else {
                        return Ok(Out::Diverged);
                    };
                    InstKind::BuilderAppendRange {
                        builder: builder.value,
                        start: first.value,
                        end: last.value,
                        inclusive: *inclusive,
                    }
                }
                ArrayPart::Spread(value) => {
                    let Some(array) = self.value(value)? else {
                        return Ok(Out::Diverged);
                    };
                    InstKind::BuilderAppend { builder: builder.value, array: self.take(array, value.span).value }
                }
                ArrayPart::Value(value) => {
                    let Some(typed) = self.value(value)? else {
                        return Ok(Out::Diverged);
                    };
                    let typed = self.take(typed, value.span);
                    let typed = if boxed && typed.ty != Type::Any {
                        self.emit(InstKind::AnyBox(typed.value), Type::Any, value.span)
                    } else {
                        typed
                    };
                    InstKind::BuilderPush {
                        builder: builder.value,
                        value: typed.value,
                    }
                }
            };
            builder = self.emit(kind, builder_type.clone(), span);
        }
        Ok(Out::Value(self.emit(
            InstKind::BuilderFinish(builder.value),
            array_type,
            span,
        )))
    }

    /// A literal with guarded parts (#1569): one builder goes through the
    /// parts in order, and a guard branches around its part; the branches
    /// join with the builder each of them leaves.
    fn guarded_array(&mut self, parts: &'r [ArrayPart], array_type: Type, boxed: bool, span: Span) -> Result<Out> {
        let Type::Array(element) = &array_type else {
            unreachable!("array literals are arrays")
        };
        let mut builder = self.emit(InstKind::BuilderNew, Type::Builder(element.clone()), span);
        for part in parts {
            let next = match part {
                ArrayPart::Guarded { guard, part } => {
                    self.guarded_part(guard, builder, span, |lowerer, builder| lowerer.array_part_into(part, builder, boxed, true, span))?
                }
                part => self.array_part_into(part, builder, boxed, false, span)?,
            };
            let Some(next) = next else {
                return Ok(Out::Diverged);
            };
            builder = next;
        }
        Ok(Out::Value(self.emit(InstKind::BuilderFinish(builder.value), array_type, span)))
    }

    /// One part added to `builder`, or `None` when it leaves. A guarded part
    /// is `scoped`: what its expressions make on the way is freed in its branch.
    fn array_part_into(
        &mut self,
        part: &'r ArrayPart,
        builder: Typed,
        boxed: bool,
        scoped: bool,
        span: Span,
    ) -> Result<Option<Typed>> {
        let kind = match part {
            // #1599: one builder, no index array or temporary slice per span.
            ArrayPart::Selected { object, start, end, scalar } => {
                let Some(array) = self.value(object)? else { return Ok(None) };
                let Some(first) = self.value(start)? else { return Ok(None) };
                let Type::Array(element) = array.ty else { unreachable!("a checked selection") };
                if *scalar {
                    let value = self.emit(InstKind::ArrayGet { array: array.value, index: first.value }, (*element).clone(), span);
                    let value = self.take(value, span);
                    return Ok(Some(self.emit(InstKind::BuilderPush { builder: builder.value, value: value.value }, builder.ty.clone(), span)));
                }
                let Some(last) = self.value(end)? else { return Ok(None) };
                let scanned = thir::Block { stmts: Vec::new(), span };
                let (out, state) = self.counted_loop(first.value, last.value, false, vec![builder], &scanned, span, false,
                    |lowerer, index, state| {
                        let value = lowerer.emit(InstKind::ArrayGet { array: array.value, index }, (*element).clone(), span);
                        let value = lowerer.take(value, span);
                        let pushed = lowerer.emit(InstKind::BuilderPush { builder: state[0].value, value: value.value }, state[0].ty.clone(), span);
                        Ok(Some(vec![pushed.value]))
                    })?;
                return Ok(if matches!(out, Out::Diverged) { None } else { Some(state[0].clone()) });
            }
            ArrayPart::Guarded { .. } => unreachable!("guards do not nest"),
            // #1718: each number of the range goes into its own box.
            ArrayPart::Range { start, end, inclusive } if boxed => {
                let Some(first) = self.part_value(start, scoped)? else { return Ok(None) };
                let Some(last) = self.part_value(end, scoped)? else { return Ok(None) };
                let scanned = thir::Block { stmts: Vec::new(), span };
                let (out, state) = self.counted_loop(first.value, last.value, *inclusive, vec![builder], &scanned, span, false,
                    |lowerer, index, state| {
                        let value = lowerer.emit(InstKind::AnyBox(index), Type::Any, span);
                        let pushed = lowerer.emit(InstKind::BuilderPush { builder: state[0].value, value: value.value }, state[0].ty.clone(), span);
                        Ok(Some(vec![pushed.value]))
                    })?;
                return Ok(if matches!(out, Out::Diverged) { None } else { Some(state[0].clone()) });
            }
            ArrayPart::Range { start, end, inclusive } => {
                let Some(first) = self.part_value(start, scoped)? else {
                    return Ok(None);
                };
                let Some(last) = self.part_value(end, scoped)? else {
                    return Ok(None);
                };
                InstKind::BuilderAppendRange {
                    builder: builder.value,
                    start: first.value,
                    end: last.value,
                    inclusive: *inclusive,
                }
            }
            // `[E...]` under a guard (#1602): the literal of the cases is appended part by part, with no
            // array of its own.
            ArrayPart::Spread(value)
                if let thir::ExprKind::Unpack(inner) = &value.kind
                    && let thir::ExprKind::Array(parts) = &inner.kind
                    && parts.iter().all(|part| matches!(part, ArrayPart::Value(_))) =>
            {
                let mut builder = builder;
                for part in parts {
                    let Some(next) = self.array_part_into(part, builder, boxed, scoped, span)? else {
                        return Ok(None);
                    };
                    builder = next;
                }
                return Ok(Some(builder));
            }
            ArrayPart::Spread(value) => {
                let Some(array) = self.part_value(value, scoped)? else {
                    return Ok(None);
                };
                InstKind::BuilderAppend { builder: builder.value, array: self.take(array, value.span).value }
            }
            ArrayPart::Value(value) => {
                let Some(typed) = self.part_value(value, scoped)? else {
                    return Ok(None);
                };
                let typed = self.take(typed, value.span);
                let typed = if boxed && typed.ty != Type::Any {
                    self.emit(InstKind::AnyBox(typed.value), Type::Any, value.span)
                } else {
                    typed
                };
                InstKind::BuilderPush { builder: builder.value, value: typed.value }
            }
        };
        Ok(Some(self.emit(kind, builder.ty.clone(), span)))
    }

    /// `then` when `guard` holds (#1569), with the builder as it is; the
    /// guard runs first and the other way keeps the builder unchanged.
    fn guarded_part(
        &mut self,
        guard: &'r thir::Expr,
        builder: Typed,
        span: Span,
        then: impl FnOnce(&mut Self, Typed) -> Result<Option<Typed>>,
    ) -> Result<Option<Typed>> {
        let Some(check) = self.value(guard)? else {
            return Ok(None);
        };
        let base = self.vars.len();
        let then_start = self.b.new_block();
        let else_start = self.b.new_block();
        self.b.terminate(
            TermKind::Cond {
                condition: check.value,
                then_target: Target::new(then_start),
                else_target: Target::new(else_start),
            },
            guard.span,
        );
        let env = self.snapshot();
        self.b.switch_to(then_start);
        let added = match then(self, builder.clone())? {
            Some(added) if self.b.is_open() => Out::Value(added),
            _ => Out::Diverged,
        };
        let mut arms: Vec<Arm> = self.arm(added).into_iter().collect();
        self.restore(&env);
        self.b.switch_to(else_start);
        arms.extend(self.arm(Out::Value(builder)));
        Ok(match self.join(arms, base, true, span)? {
            Out::Value(builder) => Some(builder),
            _ => None,
        })
    }

    /// The value of `expr`; `scoped`, in a scope of its own, as a branch block
    /// computes its value: what it makes on the way is freed at its end and
    /// the value leaves it (a guarded part, #1569).
    fn part_value(&mut self, expr: &'r thir::Expr, scoped: bool) -> Result<Option<Typed>> {
        if !scoped {
            return self.value(expr);
        }
        self.push_scope();
        let own = self.top_cleanup();
        self.open_cleanup(expr.span);
        let result = self.value(expr).and_then(|value| {
            let Some(value) = value else {
                return Ok(None);
            };
            if !self.b.is_open() {
                return Ok(None);
            }
            let depth = self.position(own);
            if !self.exit_scopes(depth, Some(&value), expr.span)? {
                return Ok(None);
            }
            Ok(Some(value))
        });
        let closed = match &result {
            Ok(_) => self.close_cleanup(expr.span),
            Err(_) => {
                self.cleanups.pop();
                Ok(())
            }
        };
        self.leave_scope();
        let value = result?;
        closed?;
        if let Some(value) = &value {
            self.track(value, expr.span);
        }
        Ok(value)
    }

    /// A map literal with guarded entries (#1569): a builder that refuses a
    /// key it already has, as the literal does (#954), so a skipped entry
    /// takes no part in the check.
    fn guarded_map(&mut self, entries: &'r [thir::MapEntry], ty: Type, boxed: bool, span: Span) -> Result<Out> {
        let Type::Map(key, value) = &ty else {
            unreachable!("map literals are maps")
        };
        let mut builder = self.emit(InstKind::MapBuilderNew, Type::MapBuilder(key.clone(), value.clone()), span);
        for (index, entry) in entries.iter().enumerate() {
            let index = u32::try_from(index).map_err(|_| unsupported(span, "a map literal of more than 2^32 entries"))?;
            let next = match &entry.guard {
                Some(guard) => self.guarded_part(guard, builder, span, |lowerer, builder| {
                    lowerer.map_entry_into(entry, index, builder, boxed, true, span)
                })?,
                None => self.map_entry_into(entry, index, builder, boxed, false, span)?,
            };
            let Some(next) = next else {
                return Ok(Out::Diverged);
            };
            builder = next;
        }
        Ok(Out::Value(self.emit(InstKind::MapBuilderFinish(builder.value), ty, span)))
    }

    /// One entry inserted into `builder`, or `None` when it leaves.
    fn map_entry_into(
        &mut self,
        entry: &'r thir::MapEntry,
        index: u32,
        builder: Typed,
        boxed: bool,
        scoped: bool,
        span: Span,
    ) -> Result<Option<Typed>> {
        let Some(key) = self.part_value(&entry.key, scoped)? else {
            return Ok(None);
        };
        let key = self.take(key, span);
        let Some(value) = self.part_value(&entry.value, scoped)? else {
            return Ok(None);
        };
        let value = self.take(value, span);
        let value = if boxed && value.ty != Type::Any {
            self.emit(InstKind::AnyBox(value.value), Type::Any, span)
        } else {
            value
        };
        let inserted = InstKind::MapBuilderInsert { builder: builder.value, key: key.value, value: value.value, entry: index };
        Ok(Some(self.emit(inserted, builder.ty.clone(), span)))
    }

    /// `[k: v, …]`: пары слева направо (ключ, затем значение).
    pub(super) fn map_literal(
        &mut self,
        entries: &'r [thir::MapEntry],
        expr: &'r thir::Expr,
        span: Span,
    ) -> Result<Out> {
        let ty = self.expr_type(expr)?;
        // Гетерогенные значения — `%K:any` (R08): каждое значение в box.
        let boxed = matches!(&ty, Type::Map(_, value) if **value == Type::Any);
        if entries.iter().any(|entry| entry.guard.is_some()) {
            return self.guarded_map(entries, ty, boxed, span);
        }
        let mut pairs = Vec::new();
        let mut waiting = self.waiting(entries.iter().flat_map(|entry| [&entry.key, &entry.value]));
        for thir::MapEntry { key: key_expr, value: value_expr, .. } in entries {
            let Some(key) = self.value(key_expr)? else {
                self.wait_over(waiting, span)?;
                return Ok(Out::Diverged);
            };
            let key = self.take(key, span);
            self.wait(&mut waiting, key_expr, &key, span);
            let Some(value) = self.value(value_expr)? else {
                self.wait_over(waiting, span)?;
                return Ok(Out::Diverged);
            };
            let value = self.take(value, span);
            self.wait(&mut waiting, value_expr, &value, span);
            let value = if boxed && value.ty != Type::Any {
                self.emit(InstKind::AnyBox(value.value), Type::Any, span)
            } else {
                value
            };
            pairs.push((key.value, value.value));
        }
        self.wait_over(waiting, span)?;
        Ok(Out::Value(self.emit(InstKind::MapNew(pairs), ty, span)))
    }

    /// `xs[i]` и `xs[i] else fallback` (fallback вычисляется только при промахе).
    pub(super) fn index(
        &mut self,
        object: &'r thir::Expr,
        index: &'r thir::Expr,
        fallback: Option<&'r thir::Expr>,
        want: bool,
        span: Span,
    ) -> Result<Out> {
        let Some(target) = self.value(object)? else {
            return Ok(Out::Diverged);
        };
        let target = self.take(target, object.span);
        // `tmp[i]` reads a temporary in place: its scope owns it, the element is lent (#1251).
        self.adopt_temporary(object, &target, object.span);
        let Some(position) = self.value(index)? else {
            return Ok(Out::Diverged);
        };
        let position = self.take(position, index.span);
        let (element, map) = match &target.ty {
            Type::Array(element) => ((**element).clone(), false),
            // A map builder is a `reduce` accumulator read in place (#1698).
            Type::Map(key, value) | Type::MapBuilder(key, value) => {
                // `[:][k] else fallback` — всегда fallback.
                if **key == Type::Never {
                    let fallback = fallback.expect("analysis requires a fallback");
                    return Ok(match self.expr(fallback, want)? {
                        Out::Value(value) => Out::Value(self.take(value, fallback.span)),
                        other => other,
                    });
                }
                ((**value).clone(), true)
            }
            _ => return Err(unsupported(object.span, "indexing this value")),
        };
        let Some(fallback) = fallback else {
            let kind = if map {
                InstKind::MapGet {
                    map: target.value,
                    key: position.value,
                }
            } else {
                InstKind::ArrayGet {
                    array: target.value,
                    index: position.value,
                }
            };
            return Ok(Out::Value(self.emit(kind, element, span)));
        };
        let base = self.vars.len();
        let (found, found_params) = self.block_with(&[], std::slice::from_ref(&element));
        let missing = self.b.new_block();
        let lookup = if map {
            TermKind::MapLookup {
                map: target.value,
                key: position.value,
                found: Target::new(found),
                missing: Target::new(missing),
            }
        } else {
            TermKind::ArrayLookup {
                array: target.value,
                index: position.value,
                found: Target::new(found),
                missing: Target::new(missing),
            }
        };
        self.b.terminate(lookup, span);
        let env = self.snapshot();
        self.b.switch_to(found);
        self.sync_unwind();
        let mut arms: Vec<Arm> = self
            .arm(Out::Value(Typed {
                value: found_params[0],
                ty: element,
            }))
            .into_iter()
            .collect();
        self.restore(&env);
        self.b.switch_to(missing);
        let other = self.expr(fallback, true)?;
        let other = match other {
            Out::Value(value) => Out::Value(self.take(value, fallback.span)),
            other => other,
        };
        arms.extend(self.arm(other));
        self.join(arms, base, want, span)
    }

    /// `@int(...)`, `@string(...)`: элементы и `xs...` по порядку.
    pub(super) fn array_cast(
        &mut self,
        element: CastTarget,
        parts: &'r [CastPart],
        span: Span,
    ) -> Result<Out> {
        let element_type = match element {
            CastTarget::Int => Type::Int,
            CastTarget::Byte => Type::Byte,
            CastTarget::Float => Type::Float,
            CastTarget::Str => Type::Str,
            CastTarget::Rat => return Err(unsupported(span, "`rat` values")),
            CastTarget::Char => return Err(unsupported(span, "`char` values")),
        };
        // Сначала все операнды слева направо, затем преобразования по порядку.
        enum Operand {
            One(Typed, Span, Option<usize>),
            Spread(Typed, Span, usize),
        }
        let mut operands = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            match part {
                CastPart::One(expr) => {
                    // Узел `Cast` элемента: значение, затем преобразование.
                    let (inner, position) = match &expr.kind {
                        ExprKind::Cast {
                            value, position, ..
                        } => (&**value, *position),
                        _ => (expr, Some(index + 1)),
                    };
                    let Some(value) = self.value(inner)? else {
                        return Ok(Out::Diverged);
                    };
                    let value = self.take(value, inner.span);
                    operands.push(Operand::One(value, inner.span, position));
                }
                CastPart::Spread(expr) => {
                    let Some(value) = self.value(expr)? else {
                        return Ok(Out::Diverged);
                    };
                    let value = self.take(value, expr.span);
                    operands.push(Operand::Spread(value, expr.span, index + 1));
                }
            }
        }
        let builder_type = Type::Builder(Box::new(element_type.clone()));
        let mut builder = self.emit(InstKind::BuilderNew, builder_type.clone(), span);
        for operand in operands {
            match operand {
                Operand::One(value, value_span, position) => {
                    let converted = self.convert(value, element, value_span, position)?;
                    builder = self.emit(
                        InstKind::BuilderPush {
                            builder: builder.value,
                            value: converted.value,
                        },
                        builder_type.clone(),
                        span,
                    );
                }
                Operand::Spread(array, array_span, position) => {
                    let Type::Array(source) = &array.ty else {
                        unreachable!("spreads are arrays")
                    };
                    if **source == element_type || **source == Type::Never {
                        builder = self.emit(
                            InstKind::BuilderAppend {
                                builder: builder.value,
                                array: array.value,
                            },
                            builder_type.clone(),
                            span,
                        );
                        continue;
                    }
                    let empty = thir::Block {
                        stmts: Vec::new(),
                        span: array_span,
                    };
                    let source_element = (**source).clone();
                    let (_, state) = self.traverse(
                        Source::Array {
                            array: array.value,
                            element: source_element,
                            size: None,
                            start: None,
                        },
                        vec![builder],
                        &empty,
                        span,
                        |lowerer, mut items, state| {
                            let item = items.remove(0);
                            let converted =
                                lowerer.convert(item, element, array_span, Some(position))?;
                            let pushed = lowerer.emit(
                                InstKind::BuilderPush {
                                    builder: state[0].value,
                                    value: converted.value,
                                },
                                state[0].ty.clone(),
                                span,
                            );
                            Ok(Some(vec![pushed.value]))
                        },
                    )?;
                    builder = state[0].clone();
                }
            }
        }
        Ok(Out::Value(self.emit(
            InstKind::BuilderFinish(builder.value),
            Type::Array(Box::new(element_type)),
            span,
        )))
    }
}
