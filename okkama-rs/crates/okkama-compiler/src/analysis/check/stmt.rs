//! Операторы: `let`, связывание полей и rebind, `return`, `confirm`,
//! `throw`, `next`/`last`, `defer`, постфиксное условие.

use super::expected::{Expected, ExpectedTy};
use super::{Checker, Kind};
use crate::analysis::thir::{Callee, Coercion, Constant, Expr, ExprKind, Fallback, LocalId, Stmt, StmtKind};
use crate::analysis::ty::Ty;
use crate::source::Span;
use crate::syntax::ast;

/// Итог оператора для потока блока: значение и уход управления.
#[derive(Clone, Debug)]
pub(in crate::analysis) struct Flow {
    pub ty: Option<Ty>,
    pub diverges: bool,
}

impl Flow {
    fn unit() -> Self {
        Flow {
            ty: None,
            diverges: false,
        }
    }

    fn diverged() -> Self {
        Flow {
            ty: Some(Ty::Never),
            diverges: true,
        }
    }

    fn of(expr: &Expr) -> Self {
        Flow {
            ty: expr.ty.clone(),
            diverges: expr.diverges,
        }
    }
}

/// `true`/`false`, в том числе в скобках.
pub(super) fn literal_condition(expr: &ast::Expr) -> Option<bool> {
    match strip_grouping(expr).kind {
        ast::ExprKind::Literal(ast::Literal::Bool(value)) => Some(value),
        _ => None,
    }
}

pub(crate) fn strip_grouping(expr: &ast::Expr) -> &ast::Expr {
    match &expr.kind {
        ast::ExprKind::Grouping(inner) => strip_grouping(inner),
        _ => expr,
    }
}

impl Checker<'_, '_> {
    pub(super) fn stmt(
        &mut self,
        stmt: &ast::Stmt,
        want: bool,
        expected: Expected<'_>,
    ) -> (Stmt, Flow) {
        let span = stmt.span;
        let (kind, flow) = match &stmt.kind {
            ast::StmtKind::CapBindings { fields, value } => self.cap_bindings(fields, value),
            ast::StmtKind::Let { name, ty, value, once, exit } => {
                self.let_stmt(name, ty.as_ref(), value, *once, exit.as_deref())
            }
            ast::StmtKind::Expr {
                expr,
                condition: None,
            } => {
                if !want {
                    self.unused_match(expr);
                }
                let value = self.expr(expr, want, expected);
                let flow = Flow::of(&value);
                (StmtKind::Expr(value), flow)
            }
            ast::StmtKind::Expr {
                expr,
                condition: Some(condition),
            } => self.guarded(condition, "Postfix if condition", span, |checker| {
                checker.unused_match(expr);
                let value = checker.expr(expr, false, Expected::Free);
                let flow = Flow::of(&value);
                (StmtKind::Expr(value), flow)
            }),
            ast::StmtKind::Return { value, condition: None } => self.return_stmt(value.as_ref(), span),
            ast::StmtKind::Return {
                value,
                condition: Some(condition),
            } => self.guarded(condition, "Return condition", span, |checker| {
                checker.return_stmt(value.as_ref(), span)
            }),
            ast::StmtKind::Confirm {
                condition,
                fallback,
            } => self.confirm(condition, fallback.as_ref()),
            ast::StmtKind::Block(block) => {
                let value = self.block(block, want, expected);
                let flow = Flow::of(&value);
                (StmtKind::Expr(value), flow)
            }
            ast::StmtKind::If(if_stmt) => {
                let value = self.if_stmt(if_stmt, want, expected);
                let flow = Flow::of(&value);
                (StmtKind::Expr(value), flow)
            }
            ast::StmtKind::Match(body) => {
                let value = self.match_body(body, want, expected, span);
                let flow = Flow::of(&value);
                (StmtKind::Expr(value), flow)
            }
            ast::StmtKind::Try(body) => {
                let value = self.try_body(body, want, expected, span);
                let flow = Flow::of(&value);
                (StmtKind::Expr(value), flow)
            }
            ast::StmtKind::For {
                is_async,
                source,
                bindings,
                guard,
                body,
            } => {
                // #1576: `for s -> x if c { body }` is `for s -> x { if c { body } }`: the guard is the
                // condition of an `if` around the body, so its type, the captures of a regex it matches
                // and `next`/`last` inside the body follow the rules of `if`.
                let guarded;
                let body = match guard {
                    Some(guard) => {
                        self.for_guard = Some(guard.span);
                        let span = guard.span.to(body.span);
                        guarded = ast::Block {
                            stmts: vec![ast::Stmt {
                                kind: ast::StmtKind::If(ast::IfStmt {
                                    binding: None,
                                    condition: guard.clone(),
                                    then_block: body.clone(),
                                    else_branch: None,
                                    span,
                                }),
                                span,
                            }],
                            span,
                        };
                        &guarded
                    }
                    None => body,
                };
                if *is_async {
                    self.for_await_stmt(source, bindings, body, span)
                } else {
                    self.for_stmt(source, bindings, body, want, expected, span)
                }
            },
            ast::StmtKind::Unimplemented => self.unimplemented(span),
            ast::StmtKind::Next { condition } => self.next(condition.as_ref(), span),
            ast::StmtKind::Last { value, condition } => {
                self.last(value.as_ref(), condition.as_ref(), span)
            }
            // #1535: the condition first; the value, and the assignment, only when it holds.
            ast::StmtKind::FieldBind { condition: Some(condition), .. }
            | ast::StmtKind::SelfFieldBind { condition: Some(condition), .. }
            | ast::StmtKind::SuccessorAssign { condition: Some(condition), .. } => {
                self.guarded(condition, "Postfix if condition", span, |checker| checker.assignment(&stmt.kind, span))
            }
            ast::StmtKind::FieldBind { .. } | ast::StmtKind::SelfFieldBind { .. } | ast::StmtKind::SuccessorAssign { .. } => {
                self.assignment(&stmt.kind, span)
            }
            ast::StmtKind::Defer { value } => {
                self.deferred += 1;
                let value = self.expr(value, false, Expected::Free);
                self.deferred -= 1;
                (StmtKind::Defer(value), Flow::unit())
            }
            ast::StmtKind::Throw { value, condition: None } => self.throw(value.as_ref(), span),
            ast::StmtKind::Throw {
                value,
                condition: Some(condition),
            } => self.guarded(condition, "Throw condition", span, |checker| {
                checker.throw(value.as_ref(), span)
            }),
        };
        (Stmt { kind, span }, flow)
    }

    pub(super) fn own_field(&self, name: &str) -> Option<usize> {
        let object = self.object?;
        self.reg.objects[object.0]
            .fields
            .iter()
            .position(|field| field.name == name)
    }

    pub(super) fn no_field(&mut self, name: &ast::Name) {
        let object = self.object.expect("fields belong to an object");
        let message = format!(
            "Object \"{}\" has no field \"{}\"",
            self.reg.objects[object.0].name, name.text
        );
        self.error(name.span, message);
    }

    /// Тип поля объекта тела (в терминах его параметров).
    pub(super) fn field_type(&self, field: usize) -> Ty {
        let object = self.object.expect("fields belong to an object");
        self.reg.objects[object.0].fields[field].ty.clone()
    }

    /// #1803: the same sequence as a single cap acquisition and ordinary
    /// `let x = card::field;` declarations, including the last let's value.
    fn cap_bindings(&mut self, fields: &[ast::CapBinding], value: &ast::Expr) -> (StmtKind, Flow) {
        let source = self.value(value, Expected::Free);
        let diverges = source.diverges;
        if !matches!(source.ty, Some(Ty::Cap(..) | Ty::Error)) && !diverges {
            self.error(value.span, "View bindings require an explicit view value");
        }
        let (mut binding, card) = self.selection_bind(source, value.span);
        let mut selected = std::collections::HashSet::new();
        let mut flow = Flow::unit();
        for field in fields {
            self.before.push(binding);
            let name = &field.field;
            let read = if selected.insert(&name.text) {
                self.read_cap(card.clone(), name, name.span)
            } else {
                self.error(name.span, format!("View field \"{}\" is selected more than once", name.text));
                Self::poisoned(name.span)
            };
            let local = self.declare(field.binding(), Self::ty_of(&read), false);
            self.locals[local.0].cap_shorthand = field.alias.is_none();
            flow = Flow::of(&read);
            binding = Stmt {
                kind: StmtKind::Let { local, value: read, once: false },
                span: field.span,
            };
        }
        (binding.kind, if diverges { Flow::diverged() } else { flow })
    }

    fn let_stmt(
        &mut self,
        name: &ast::Name,
        ty: Option<&ast::TypeExpr>,
        value: &ast::Expr,
        once: bool,
        exit: Option<&ast::Stmt>,
    ) -> (StmtKind, Flow) {
        // Locals declared from here on belong to the value itself (#491).
        let mark = self.locals.len();
        let declared = ty.map(|ty| self.resolve_type(ty));
        // `let xs = values...;` — новый массив из распаковки (§11.8.1).
        let checked = match (&strip_grouping(value).kind, exit) {
            // #1605: an index or key read, or a Maybe, whose miss takes the exit; the name exists after it.
            (ast::ExprKind::Index { object, index, fallback: None }, Some(exit)) => self.index(
                object,
                index,
                Some(super::variants::Fallback::Exit(exit)),
                Expected::required(declared.as_ref()),
                value.span,
            ),
            (_, Some(exit)) => self.optional_fallback(
                value,
                super::variants::Fallback::Exit(exit),
                Expected::required(declared.as_ref()),
                value.span,
            ),
            (ast::ExprKind::Unpack { operand, .. }, None) => self.unpacked(operand, value.span),
            _ => self.value(value, Expected::required(declared.as_ref())),
        };
        let checked = match &declared {
            // #790: a typed `let` is not a handoff: the local keeps `Future<^C>` and its obligation.
            Some(declared) if checked.ty.as_ref().is_some_and(|ty| ty.future_handoff(declared).is_some()) => checked,
            // Типизированная привязка `C` не гасит `^C`; роль — граница (`role.wrap`).
            Some(declared) if checked.ty.as_ref().map(Ty::taken).as_ref() != Some(declared) => {
                let actual = Self::ty_of(&checked);
                let message = format!(
                    "Cannot initialize variable \"{}\" of type {} with {}",
                    name.text,
                    self.type_name(declared),
                    self.type_name(&actual)
                );
                self.narrow_message = Some(message.clone());
                let coerced = self.try_coerce(checked, declared, "Variable");
                self.narrow_message = None;
                match coerced {
                    Ok(value) => value,
                    Err(checked) => {
                        if let Some((hint, mended)) = self.text_wanted(value.span, declared) {
                            self.error_fixed(value.span, format!("{message}. {hint}"), value.span, mended);
                        } else if !actual.is_error() && !declared.is_error() {
                            self.error(value.span, message);
                        }
                        Self::poisoned_call(value.span, vec![*checked])
                    }
                }
            }
            _ => checked,
        };
        if checked.diverges {
            let local = self.declare(name, Ty::Error, false);
            return (
                StmtKind::Let {
                    local,
                    value: checked,
                    once: false,
                },
                Flow::diverged(),
            );
        }
        let mut ty = match &checked.ty {
            Some(ty) => ty.clone(),
            None => {
                self.error(value.span, "Expression does not produce a value");
                Ty::Error
            }
        };
        // A written type is the boundary a bound action needs (§18.5, #1473).
        if declared.is_some() {
            ty.write_actions();
        }
        let local = self.declare(name, ty.clone(), false);
        if once {
            self.check_once(&checked, name.span, mark);
            self.once_locals.push(local);
        }
        (
            StmtKind::Let {
                local,
                value: checked,
                once,
            },
            Flow {
                ty: Some(ty),
                diverges: false,
            },
        )
    }

    /// Связать поле строящегося объекта или staged-поле successor.
    fn bind_field(&mut self, field: usize, value: &ast::Expr, staged: bool, compound: Option<(ast::BinaryOp, Span)>) -> (StmtKind, Flow) {
        let ty = self.field_type(field);
        let checked = if let Some((op, span)) = compound {
            // A parameter can shadow a field. The read always belongs to the receiver.
            let lhs = Self::typed(ExprKind::Field(field), ty.clone(), span);
            self.compound_value(op, lhs, value)
        } else {
            match &strip_grouping(value).kind {
                ast::ExprKind::Unpack { operand, .. } => self.unpacked(operand, value.span),
                _ => self.value(value, Expected::Required(&ty)),
            }
        };
        let object = self.object.expect("field binds belong to an object");
        let name = self.reg.objects[object.0].fields[field].name.clone();
        let diverges = checked.diverges;
        let checked = self.coerce(checked, &ty, value.span, &format!("Field \"{name}\""));
        let kind = if staged {
            StmtKind::StageField {
                field,
                value: checked,
            }
        } else {
            StmtKind::BindField {
                field,
                value: checked,
            }
        };
        (
            kind,
            if diverges {
                Flow::diverged()
            } else {
                Flow::unit()
            },
        )
    }

    fn rebind(&mut self, name: &ast::Name, value: &ast::Expr) -> (StmtKind, Flow) {
        if self.constant_binding(&name.text).is_some() {
            self.error(name.span, "The action key is a local constant and cannot be assigned");
            return (StmtKind::Expr(Self::poisoned(name.span)), Flow::unit());
        }
        let Some(local) = self.local(&name.text) else {
            let message = match (self.own_field(&name.text), self.object) {
                // A field outside its constructor (#226): fields never change.
                (Some(_), Some(object)) => format!(
                    "Field \"{}\" cannot be assigned after construction: objects are immutable; return a successor instead (`is ^{}` and `^{} = …`)",
                    name.text, self.reg.objects[object.0].name, name.text
                ),
                _ => format!("Undefined variable \"{}\"", name.text),
            };
            self.error(name.span, message);
            let _ = self.value(value, Expected::Free);
            return (StmtKind::Expr(Self::poisoned(name.span)), Flow::unit());
        };
        // A captured binding is the anonymous action's snapshot of an outer
        // value: rebinding it would only change this call's copy (#321).
        // Decided by binding identity, so shadowing locals and parameters
        // stay rebindable.
        if self.captures.iter().any(|(_, inner)| *inner == local) {
            let message = format!(
                "Cannot rebind captured variable \"{}\" inside an anonymous action: captured bindings are snapshots; return the successor instead",
                name.text
            );
            self.error(name.span, message);
            let _ = self.value(value, Expected::Free);
            return (StmtKind::Expr(Self::poisoned(name.span)), Flow::unit());
        }
        let current = self.locals[local.0].ty.taken();
        if !self.locals[local.0].rebindable && !current.is_error() {
            let message = if matches!(current, Ty::Role(..)) {
                format!(
                    "Cannot rebind variable \"{}\": role type \"{}\" cannot be rebound; bind the next state to a new name",
                    name.text,
                    self.type_name(&current)
                )
            } else {
                format!(
                    "Cannot rebind variable \"{}\": type \"{}\" has no successor actions",
                    name.text,
                    self.type_name(&current)
                )
            };
            self.error(name.span, message);
            let _ = self.value(value, Expected::Free);
            return (StmtKind::Expr(Self::poisoned(name.span)), Flow::unit());
        }
        let checked = self.value(value, Expected::Required(&current));
        let diverges = checked.diverges;
        // A rebind only takes a successor of the bound object itself (#592,
        // owner's ruling on #984): `p = p.move()`, `p = await p.next()`. A
        // fresh object or another binding's value is a new identity.
        let settled = diverges || Self::ty_of(&checked).is_error() || current.is_error();
        if !settled && !self.successor_of(&checked, local) {
            let example = match &current {
                Ty::Object(object, _) => {
                    let info = &self.reg.objects[object.0];
                    info.methods.iter().find(|method| method.successor).map_or_else(|| "move(…)".to_string(), |method| {
                        let name = method.decl.map_or(method.name.as_str(), |decl| decl.name.text.as_str());
                        if let Some(key) = method.decl.and_then(|decl| decl.keyed.as_deref())
                            .and_then(|(_, key)| self.reg.action_key(info.module, key)) {
                            format!("{name}(=> {key}{})", if method.params.is_empty() { "" } else { ", …" })
                        } else { format!("{name}(…)") }
                    })
                }
                _ => "move(…)".to_string(),
            };
            let message = format!(
                "Cannot rebind variable \"{0}\" to a new value: a rebind takes a successor of the same object ({0} = {0}.{1})",
                name.text, example
            );
            self.error(name.span, message);
            return (StmtKind::Expr(Self::poisoned(name.span)), Flow::unit());
        }
        let checked = self.coerce(
            checked,
            &current,
            value.span,
            &format!("Variable \"{}\"", name.text),
        );
        (
            StmtKind::Rebind {
                local,
                value: checked,
            },
            if diverges {
                Flow::diverged()
            } else {
                Flow::unit()
            },
        )
    }

    /// Is `value` the result of a successor action of the object bound to
    /// `local`: a successor call whose receiver is `local` itself or, along a
    /// chain (`p.move().move()`), such a call; async ones under `await`.
    fn successor_of(&self, value: &Expr, local: LocalId) -> bool {
        match &value.kind {
            ExprKind::Coerce {
                coercion: Coercion::Take,
                value,
            }
            | ExprKind::Await(value) => self.successor_of(value, local),
            ExprKind::Call {
                callee:
                    Callee::Method {
                        receiver,
                        object,
                        method,
                    },
                ..
            } if self.reg.objects[object.0].methods[*method].successor => {
                self.object_of(receiver, local)
            }
            _ => false,
        }
    }

    /// Is the receiver `expr` the object bound to `local`: the local itself
    /// (a `^C` local is read through `Take`) or one of its successors.
    fn object_of(&self, expr: &Expr, local: LocalId) -> bool {
        match &expr.kind {
            ExprKind::Local(own) => *own == local,
            ExprKind::Coerce {
                coercion: Coercion::Take,
                value,
            } => self.object_of(value, local),
            _ => self.successor_of(expr, local),
        }
    }

    /// `name = value`, `self.name = value` or `^name = value`, without its postfix condition.
    fn assignment(&mut self, kind: &ast::StmtKind, span: Span) -> (StmtKind, Flow) {
        match kind {
            ast::StmtKind::FieldBind { name, value, .. } => {
                // В конструкторе имя поля важнее одноимённой локальной привязки.
                if self.kind == Kind::Ctor
                    && let Some(field) = self.own_field(&name.text) {
                        return self.bind_field(field, value, false, None);
                    }
                self.rebind(name, value)
            }
            ast::StmtKind::SelfFieldBind {
                receiver,
                name,
                value,
                ..
            } => {
                if self.kind != Kind::Ctor {
                    self.error(*receiver, "Fields can be bound only in constructors");
                    let _ = self.value(value, Expected::Free);
                    (StmtKind::Expr(Self::poisoned(span)), Flow::unit())
                } else {
                    match self.own_field(&name.text) {
                        Some(field) => self.bind_field(field, value, false, None),
                        None => {
                            self.no_field(name);
                            let _ = self.value(value, Expected::Free);
                            (StmtKind::Expr(Self::poisoned(span)), Flow::unit())
                        }
                    }
                }
            }
            ast::StmtKind::SuccessorAssign { name, compound, value, .. } => {
                let allowed = match self.kind {
                    Kind::Destroy => {
                        self.error(span, "Successor assignment is not allowed inside destroy");
                        false
                    }
                    Kind::Successor => true,
                    _ => {
                        self.error(
                            span,
                            "`^field = value` is allowed only in successor actions",
                        );
                        false
                    }
                };
                match self.own_field(&name.text) {
                    Some(field) if allowed => self.bind_field(field, value, true, compound.map(|op| (op, name.span))),
                    found => {
                        if allowed && found.is_none() {
                            self.no_field(name);
                        }
                        let _ = self.value(value, Expected::Free);
                        (StmtKind::Expr(Self::poisoned(span)), Flow::unit())
                    }
                }
            }
            _ => unreachable!("an assignment statement"),
        }
    }

    /// `stmt if condition`; литеральное условие известно заранее.
    pub(super) fn guarded(
        &mut self,
        condition: &ast::Expr,
        what: &str,
        span: Span,
        then: impl FnOnce(&mut Self) -> (StmtKind, Flow),
    ) -> (StmtKind, Flow) {
        let (check, bound) = self.condition(condition, what);
        self.push_scope();
        self.bind_groups(bound);
        let (kind, flow) = then(self);
        self.pop_scope();
        let flow = match literal_condition(condition) {
            Some(true) => Flow {
                ty: None,
                diverges: flow.diverges,
            },
            _ if check.diverges => Flow::diverged(),
            _ => Flow::unit(),
        };
        (
            StmtKind::Guarded {
                condition: check,
                stmt: Box::new(Stmt { kind, span }),
            },
            flow,
        )
    }

    fn return_stmt(&mut self, value: Option<&ast::Expr>, span: Span) -> (StmtKind, Flow) {
        // #1246: deferred code runs while its block is already ending; it cannot leave the action. An anonymous
        // action inside the defer returns from itself as usual (it has a checker of its own).
        if self.deferred > 0 {
            self.error(span, "`return` cannot leave the action from a `defer`; the deferred code runs as its block ends");
            if let Some(expr) = value {
                let _ = self.value(expr, Expected::Free);
            }
            // No `Return` reaches later passes (a return that runs the defers would run this one again); the
            // refused statement still diverges, so a value position reports nothing more.
            let mut refused = Self::typed(ExprKind::Unreachable, Ty::Error, span);
            refused.diverges = true;
            return (StmtKind::Expr(refused), Flow::diverged());
        }
        match self.kind {
            Kind::Ctor => {
                self.error(span, "`return` is not allowed in a constructor");
                return (StmtKind::Return(None), Flow::diverged());
            }
            Kind::Successor => {
                if let Some(expr) = value {
                    self.error(
                        expr.span,
                        "A successor action cannot return a replacement value; use bare `return;`",
                    );
                }
                return (StmtKind::Return(None), Flow::diverged());
            }
            Kind::Destroy | Kind::Test => {
                self.error(span, "return is only allowed inside an action");
                return (StmtKind::Return(None), Flow::diverged());
            }
            // A constant initializer is an expression, not an action: with or
            // without a value, `return` has nowhere to go (#987).
            Kind::Const => {
                self.error(span, "`return` is not allowed in a constant initializer");
                return (StmtKind::Return(None), Flow::diverged());
            }
            Kind::Entry | Kind::Method | Kind::Default | Kind::CapField | Kind::Closure => {}
        }
        let result = self.result.clone();
        let checked = match (value, &result) {
            (Some(expr), Some(ty)) => {
                let checked = self.value(expr, Expected::Required(ty));
                Some(self.coerce(checked, ty, expr.span, "Return value"))
            }
            (None, None) => None,
            (Some(expr), None) => {
                self.error(expr.span, "A void action cannot return a value");
                let _ = self.expr(expr, false, Expected::Free);
                None
            }
            (None, Some(ty)) => {
                let message = format!("`return;` requires a value of type {}", self.type_name(ty));
                self.error(span, message);
                None
            }
        };
        (StmtKind::Return(checked), Flow::diverged())
    }

    fn confirm(
        &mut self,
        condition: &ast::Expr,
        fallback: Option<&ast::ConfirmFallback>,
    ) -> (StmtKind, Flow) {
        let (check, bound) = self.condition(condition, "Confirm condition");
        let fallback = fallback.map(|fallback| match fallback {
            ast::ConfirmFallback::Panic { value, .. } => Fallback::Panic(self.panic_message(value)),
            ast::ConfirmFallback::Throw { value, .. } => Fallback::Throw(self.thrown(value)),
        });
        self.bind_groups(bound);
        let flow = if check.diverges {
            Flow::diverged()
        } else {
            Flow::unit()
        };
        (
            StmtKind::Confirm {
                condition: check,
                fallback,
            },
            flow,
        )
    }

    /// `...` (#1402): a panic whose message names the site, the text the launch warns with. The registry keeps
    /// the site, so that it is warned of even when its body is never lowered.
    fn unimplemented(&mut self, span: Span) -> (StmtKind, Flow) {
        self.reg.unimplemented.push((self.module, span));
        let (file, line) = self.reg.unimplemented_site(self.module, span);
        let message = okkama_runtime_core::failure::unimplemented_message(&file, line);
        let message = Self::typed(ExprKind::Constant(Constant::Str(message)), Ty::Str, span);
        let panic = Self::diverged(ExprKind::Panic(Box::new(message)), span);
        let flow = Flow::of(&panic);
        (StmtKind::Expr(panic), flow)
    }

    pub(super) fn panic_message(&mut self, value: &ast::Expr) -> Expr {
        let message = self.value(value, Expected::Required(&Ty::Str));
        self.expect(&message, &Ty::Str, value.span, "Panic message");
        message
    }

    /// Можно ли бросить и поймать значение этого типа (`does Error`).
    pub(super) fn throwable(&self, ty: &Ty) -> bool {
        let error = self.reg.system.error;
        match ty.taken() {
            Ty::Role(role, _) => role == error,
            Ty::Variant(id, _) => self.reg.enums[id.0].error,
            other @ Ty::Object(..) => self
                .reg
                .roles_of(&other)
                .iter()
                .any(|role| matches!(role, Ty::Role(found, _) if *found == error)),
            Ty::Param(_) => self
                .reg
                .roles_of(&ty.taken())
                .iter()
                .any(|role| matches!(role, Ty::Role(found, _) if *found == error)),
            _ => false,
        }
    }

    pub(super) fn thrown(&mut self, value: &ast::Expr) -> Expr {
        let error = self.value(value, Expected::Free);
        let ty = Self::ty_of(&error);
        if !error.diverges && !ty.is_error() && !self.throwable(&ty) {
            let message = format!(
                "Type \"{}\" cannot be thrown; only error enums are thrown: `enum Name is Error = (...)`",
                self.type_name(&ty.taken())
            );
            self.error(value.span, message);
        }
        // `throw` потребляет successor, как `return`.
        Self::consume(error)
    }

    fn throw(&mut self, value: Option<&ast::Expr>, span: Span) -> (StmtKind, Flow) {
        match value {
            None => {
                if self.catch_depth == 0 {
                    self.error(span, "\"throw;\" is available only inside a catch body");
                }
                (StmtKind::Rethrow, Flow::diverged())
            }
            Some(value) => {
                let error = self.thrown(value);
                (StmtKind::Throw(error), Flow::diverged())
            }
        }
    }

    fn innermost_loop(&mut self, span: Span, keyword: &str) -> Option<usize> {
        let Some(frame) = self.loops.len().checked_sub(1) else {
            self.error(span, format!("`{keyword}` used outside of a loop"));
            return None;
        };
        if self.loops[frame].functional {
            self.error(
                span,
                format!("`{keyword}` cannot be used directly in a functional block"),
            );
            return None;
        }
        Some(frame)
    }

    /// Whether `next`/`last` would leave the `defer` being checked for a loop that began outside it: refused, and
    /// the statement becomes a poisoned expression, so no jump out of the defer reaches later passes (which would
    /// run the same defer again on the way out).
    fn leaves_defer(&mut self, condition: Option<&ast::Expr>, span: Span, keyword: &str) -> Option<(StmtKind, Flow)> {
        let outside = self.loops.last().is_some_and(|frame| !frame.functional && frame.deferred < self.deferred);
        if !outside {
            return None;
        }
        self.error(span, format!("`{keyword}` cannot leave a `defer` for a loop outside it"));
        Some(self.refused_jump(condition, span))
    }

    /// A refused `next`/`last` (outside a loop, directly in a functional block or leaving a `defer`): its condition is
    /// still checked, and it becomes a diverging poisoned expression, never a jump, so flow and lowering cannot bind it
    /// to an enclosing loop.
    fn refused_jump(&mut self, condition: Option<&ast::Expr>, span: Span) -> (StmtKind, Flow) {
        if let Some(condition) = condition {
            let _ = self.value(condition, Expected::Free);
        }
        let mut refused = Self::typed(ExprKind::Unreachable, Ty::Error, span);
        refused.diverges = true;
        (StmtKind::Expr(refused), Flow::diverged())
    }

    fn next(&mut self, condition: Option<&ast::Expr>, span: Span) -> (StmtKind, Flow) {
        if let Some(refused) = self.leaves_defer(condition, span, "next") {
            return refused;
        }
        if self.innermost_loop(span, "next").is_none() {
            return self.refused_jump(condition, span);
        }
        match condition {
            None => (StmtKind::Next, Flow::diverged()),
            Some(condition) => self.guarded(condition, "Next condition", span, |_| {
                (StmtKind::Next, Flow::diverged())
            }),
        }
    }

    fn last(
        &mut self,
        value: Option<&ast::Expr>,
        condition: Option<&ast::Expr>,
        span: Span,
    ) -> (StmtKind, Flow) {
        if let Some(refused) = self.leaves_defer(condition, span, "last") {
            if let Some(expr) = value {
                let _ = self.expr(expr, false, Expected::Free);
            }
            return refused;
        }
        let frame = self.innermost_loop(span, "last");
        if frame.is_none() {
            if let Some(expr) = value {
                let _ = self.expr(expr, false, Expected::Free);
            }
            return self.refused_jump(condition, span);
        }
        let leave = |checker: &mut Self| {
            let want = frame.is_some_and(|frame| checker.loops[frame].want);
            let target = frame.map_or(ExpectedTy::Free, |frame| checker.loops[frame].expected.clone());
            let checked = value.map(|expr| {
                let checked = checker.expr(expr, want, target.as_ref());
                let checked = match (&target, want) {
                    (ExpectedTy::Required(target), true) if checked.ty.is_some() && !checked.diverges => {
                        checker.coerce(checked, target, expr.span, "Loop value")
                    }
                    _ => checked,
                };
                if !checked.diverges {
                    match (&checked.ty, want) {
                        (Some(ty), true) => {
                            if let Some(frame) = frame {
                                checker.loops[frame].exits.push(ty.clone());
                            }
                        }
                        (None, true) => {
                            checker.error(expr.span, "Expression does not produce a value");
                        }
                        _ => {}
                    }
                }
                checked
            });
            if value.is_none() {
                let keeps = frame.is_some_and(|frame| checker.loops[frame].bare_last_ok);
                if want && !keeps {
                    checker.error(span, "Bare `last` cannot produce the value of this loop");
                }
                if let Some(frame) = frame {
                    checker.loops[frame].plain_exit = true;
                }
            }
            (StmtKind::Last(checked), Flow::diverged())
        };
        match condition {
            None => leave(self),
            Some(condition) => self.guarded(condition, "Last condition", span, leave),
        }
    }

    /// Блок `if` в позиции оператора: `else if` — вложенный `if`.
    pub(super) fn if_stmt(
        &mut self,
        stmt: &ast::IfStmt,
        want: bool,
        expected: Expected<'_>,
    ) -> Expr {
        if let Some(name) = &stmt.binding {
            return self.if_let(stmt, name, want, expected);
        }
        let else_part = match &stmt.else_branch {
            None => None,
            Some(ast::ElseBranch::Block(block)) => Some(ElsePart::Block(block)),
            Some(ast::ElseBranch::If(nested)) => Some(ElsePart::If(nested)),
        };
        self.if_parts(
            &stmt.condition,
            &stmt.then_block,
            else_part,
            want,
            expected,
            stmt.span,
        )
    }

    pub(super) fn else_part(
        &mut self,
        part: ElsePart<'_>,
        want: bool,
        expected: Expected<'_>,
    ) -> Expr {
        match part {
            ElsePart::Block(block) => self.block(block, want, expected),
            ElsePart::If(nested) => {
                let value = self.if_stmt(nested, want, expected);
                let span = value.span;
                let (ty, diverges) = (value.ty.clone(), value.diverges);
                Expr {
                    kind: ExprKind::Block(crate::analysis::thir::Block {
                        stmts: vec![Stmt {
                            kind: StmtKind::Expr(value),
                            span,
                        }],
                        span,
                    }),
                    ty,
                    diverges,
                    span,
                }
            }
        }
    }
}

#[derive(Copy, Clone)]
pub(super) enum ElsePart<'a> {
    Block(&'a ast::Block),
    If(&'a ast::IfStmt),
}

impl Checker<'_, '_> {
    /// `once let` (#491): it lives in an object's action, and its value reads
    /// only fields, `self`, constants and earlier `once let`s. A parameter or
    /// an ordinary local would make the kept value wrong for the next call.
    fn check_once(&mut self, value: &Expr, span: Span, mark: usize) {
        // A once local is a hidden object field. Effect checks trust action
        // calls, so a fresh Cell returned by an action must be refused here.
        if self.reg.standard.cell.is_some_and(|cell| Self::ty_of(value).holds_object(cell)) {
            self.error(span, "A once let cannot hold a Cell: a cell stays in synchronous code; share state between tasks with Atomic");
        }
        if !matches!(self.kind, Kind::Method | Kind::Successor) {
            self.error(span, "once let is only allowed in an object's action");
            return;
        }
        if self.body_scope != Some(self.scopes.len()) {
            self.error(span, "once let must be a statement of the action's body, not of a nested block");
            return;
        }
        for id in 0..mark.min(self.locals.len()) {
            let local = LocalId(id);
            if self.once_locals.contains(&local) || super::super::thir::expr_mentions(value, local) == 0 {
                continue;
            }
            let name = self.locals[id].name.clone();
            self.error(
                span,
                format!(
                    "once let cannot depend on \"{name}\": its value may read only fields, self, constants and other once lets"
                ),
            );
            return;
        }
        let waits = |expr: &Expr| matches!(expr.kind, ExprKind::Await(_) | ExprKind::Spawn(_));
        if let Some(at) = super::super::thir::first_in(value, &waits) {
            self.error(at, "once let cannot await or spawn: its value is computed once and kept");
        }
    }
}
