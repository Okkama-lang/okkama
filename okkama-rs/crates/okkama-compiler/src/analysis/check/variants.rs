//! Nominal variant construction, pattern bindings, and optional fallback.
use super::expected::Expected;
use super::generics::Inference;
use super::stmt::strip_grouping;
use super::{Block, Checker, Expr, ExprKind, Stmt, StmtKind};
use crate::analysis::{
    patterns::{self, point, Budget, Domain, Head, Pattern, Signature},
    registry::{EnumInfo, Registry},
    thir::{Constant, Match, MatchArm, Pat, PatKind, VariantTree},
    ty::{EnumId, Ty},
};
use crate::{source::Span, syntax::ast};

/// The registry's enums as the pattern algorithms see them (#288): a
/// variant's cases, a payload-free enum's cases and bool's `false`, `true`
/// (#1241); any other type has no finite set of cases.
struct Variants<'r, 'a> {
    reg: &'r Registry<'a>,
    array_limit: Option<usize>,
}

impl Signature for Variants<'_, '_> {
    type Ty = Ty;

    fn cases(&self, ty: &Ty) -> Option<usize> {
        match ty {
            Ty::Variant(id, _) | Ty::Enum(id) => Some(self.reg.enums[id.0].cases.len()),
            Ty::Bool => Some(2),
            // #1601: the final constructor represents every length at or above the limit.
            Ty::Array(_) => self.array_limit.map(|limit| limit + 1),
            _ => None,
        }
    }

    fn fields(&self, ty: &Ty, case: usize) -> Vec<Ty> {
        if let (Ty::Array(element), Some(_)) = (ty, self.array_limit) { return vec![*element.clone(); case]; }
        let Ty::Variant(id, types) = ty else {
            return Vec::new();
        };
        let decl = &self.reg.enums[id.0];
        let env: Vec<_> = decl.params.iter().copied().zip(types.iter().cloned()).collect();
        decl.payloads[case].iter().map(|(_, field)| field.subst(&env)).collect()
    }

    fn domain(&self, ty: &Ty) -> Option<Domain> {
        match ty {
            Ty::Int => Some(Domain::Int),
            Ty::Byte => Some(Domain::Byte),
            Ty::Char => Some(Domain::Char),
            _ => None,
        }
    }
}

impl Checker<'_, '_> {
    pub(super) fn variant_receiver(
        &mut self,
        receiver: &ast::Expr,
    ) -> Option<(EnumId, Option<Vec<Ty>>)> {
        if let ast::ExprKind::TypeValue(ty) = &strip_grouping(receiver).kind {
            return match self.resolve_type(ty) {
                Ty::Variant(id, args) => Some((id, Some(args))),
                _ => None,
            };
        }
        let id = self.enum_receiver(receiver)?;
        self.reg.enums[id.0].variant.then_some((id, None))
    }

    pub(super) fn variant_construct(
        &mut self,
        id: EnumId,
        explicit: Option<Vec<Ty>>,
        name: &ast::Name,
        args: &[ast::Argument],
        expected: Expected<'_>,
        span: Span,
    ) -> Expr {
        let decl = self.reg.enums[id.0].clone();
        let Some(case) = decl.cases.iter().position(|c| c == &name.text) else {
            self.error(
                name.span,
                format!("Enum {} has no case {}", decl.name, name.text),
            );
            return Self::poisoned(span);
        };
        let fields = &decl.payloads[case];
        if args.len() != fields.len() || args.iter().any(|a| a.name.is_some()) {
            self.error(
                span,
                format!(
                    "Variant {}.{} expects {} positional payload field(s)",
                    decl.name,
                    name.text,
                    fields.len()
                ),
            );
            return Self::poisoned(span);
        }
        let outer = match expected.ty() {
            Some(Ty::Variant(other, args)) if *other == id => Some(args),
            _ => None,
        };
        // A hint is kept apart (#1553): the payload decides first, the hint
        // what the payload leaves open (`Maybe.none`).
        let hinted = outer.filter(|_| explicit.is_none() && matches!(expected, Expected::Hint(_)));
        let context = explicit.or_else(|| outer.filter(|_| hinted.is_none()).cloned());
        let mut inference = Inference {
            object: decl.name.clone(),
            params: decl.params.clone(),
            bindings: vec![None; decl.params.len()],
            conflict: None,
        };
        if let Some(context) = context {
            for (slot, ty) in inference.bindings.iter_mut().zip(context) {
                *slot = Some(ty);
            }
        }
        let mut values = Vec::new();
        for (arg, (_, pattern)) in args.iter().zip(fields) {
            let env: Vec<_> = inference
                .params
                .iter()
                .zip(&inference.bindings)
                .filter_map(|(p, t)| t.clone().map(|t| (*p, t)))
                .collect();
            let target = pattern.subst(&env);
            // A parameter of this enum not inferred yet is no expected type:
            // the argument itself gives the evidence (#304), and the coercion
            // below checks it against the solved specialization.
            let unresolved: Vec<_> = inference
                .params
                .iter()
                .zip(&inference.bindings)
                .filter(|(_, binding)| binding.is_none())
                .map(|(param, _)| *param)
                .collect();
            let soft = hinted.map(|types| {
                let env: Vec<_> = decl.params.iter().copied().zip(types.iter().cloned()).collect();
                target.subst(&env)
            });
            let boundary = match &soft {
                _ if !target.mentions(&unresolved) => Expected::Required(&target),
                Some(soft) => Expected::Hint(soft),
                None => Expected::Free,
            };
            let value = self.value(&arg.value, boundary);
            self.unify(&mut inference, pattern, &Self::ty_of(&value).taken());
            values.push(value);
        }
        if let Some(message) = inference.conflict {
            self.error(span, message);
            return Self::poisoned(span);
        }
        for (slot, ty) in inference.bindings.iter_mut().zip(hinted.into_iter().flatten()) {
            slot.get_or_insert_with(|| ty.clone());
        }
        // `void` stands only for an object's result (#1295): a variant's
        // parameter is not inferred from a void future or action.
        let Some(types): Option<Vec<Ty>> =
            inference.bindings.into_iter().map(|binding| binding.filter(|ty| *ty != Ty::Void)).collect()
        else {
            self.error(span, format!("Cannot infer type arguments for {}.{}; provide an expected type or explicit type arguments", decl.name, name.text));
            return Self::poisoned(span);
        };
        self.check_cell_arguments(&types, span);
        self.reg.note_equality_instance(&Ty::Variant(id, types.clone()), span);
        let env: Vec<_> = decl.params.iter().copied().zip(types.clone()).collect();
        for (value, (_, pattern)) in values.iter_mut().zip(fields) {
            let target = pattern.subst(&env);
            *value = self.coerce(value.clone(), &target, value.span, "Variant payload");
        }
        Self::typed(
            ExprKind::VariantNew { case, values },
            Ty::Variant(id, types),
            span,
        )
    }

    pub(super) fn variant_temp(&mut self, value: Expr) -> (Stmt, Expr) {
        let span = value.span;
        let ty = Self::ty_of(&value);
        let name = ast::Name {
            text: format!("$variant{}", self.locals.len()),
            span,
        };
        let local = self.declare(&name, ty.clone(), false);
        (
            Stmt {
                span,
                kind: StmtKind::Let { local, value, once: false },
            },
            Self::typed(ExprKind::Local(local), ty, span),
        )
    }

    /// `if let name = source { … } else { … }` (#1604): sugar for the match
    /// `case Maybe.some(name) { … } case Maybe.none { … }`, built from the
    /// same arms, so binding, scope and coverage follow the match. The source
    /// is evaluated once; its type must be a `Maybe`.
    pub(super) fn if_let(
        &mut self,
        stmt: &ast::IfStmt,
        name: &ast::Name,
        want: bool,
        expected: Expected<'_>,
    ) -> Expr {
        let source = Self::consume(self.value(&stmt.condition, Expected::Free));
        let ty = Self::ty_of(&source).taken();
        let span = stmt.span;
        let at = stmt.condition.span;
        let pattern = |case: &str, args: Vec<ast::Argument>| {
            let receiver = ast::Expr { kind: ast::ExprKind::Name(ast::Name { text: "Maybe".into(), span: at }), span: at };
            let callee = ast::Expr {
                kind: ast::ExprKind::Get { object: Box::new(receiver), name: ast::Name { text: case.into(), span: at } },
                span: at,
            };
            if args.is_empty() {
                callee
            } else {
                ast::Expr { kind: ast::ExprKind::Call { key: None, callee: Box::new(callee), args }, span: at }
            }
        };
        let otherwise = match &stmt.else_branch {
            None => ast::Block { stmts: Vec::new(), span: stmt.then_block.span },
            Some(ast::ElseBranch::Block(block)) => block.clone(),
            Some(ast::ElseBranch::If(nested)) => ast::Block {
                stmts: vec![ast::Stmt { kind: ast::StmtKind::If((**nested).clone()), span: nested.span }],
                span: nested.span,
            },
        };
        match ty {
            Ty::Variant(id, args) if id == EnumId(0) => {
                let bound = ast::Argument {
                    name: None,
                    value: ast::Expr { kind: ast::ExprKind::Name(name.clone()), span: name.span },
                    span: name.span,
                    shorthand: false,
                };
                let body = ast::MatchBody {
                    subject: stmt.condition.clone(),
                    cases: vec![
                        ast::MatchCase {
                            patterns: vec![pattern("some", vec![bound])],
                            guard: None,
                            body: stmt.then_block.clone(),
                            compact: false,
                            span: name.span.to(stmt.then_block.span),
                        },
                        ast::MatchCase {
                            patterns: vec![pattern("none", Vec::new())],
                            guard: None,
                            body: otherwise,
                            compact: false,
                            span: at,
                        },
                    ],
                    else_block: None,
                    else_compact: false,
                    else_case: false,
                    else_keyword: span,
                    span,
                };
                self.variant_match(&body, source, id, args, want, expected, span)
            }
            other => {
                if !other.is_error() {
                    let found = self.type_name(&other);
                    self.error(
                        at,
                        format!("`if let` needs a Maybe, and this is {found}; for a bool, write `if condition {{ … }}`, for other values use match"),
                    );
                }
                // The blocks are still checked, the name standing for an unknown value.
                self.push_scope();
                self.declare(name, Ty::Error, false);
                let then_value = self.block(&stmt.then_block, want, expected);
                self.pop_scope();
                let else_value = self.block(&otherwise, want, expected);
                let stmts = [source, then_value, else_value]
                    .into_iter()
                    .map(|value| Stmt { span: value.span, kind: StmtKind::Expr(value) })
                    .collect();
                Self::unit(ExprKind::Block(Block { stmts, span }), span)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn variant_match(
        &mut self,
        body: &ast::MatchBody,
        subject: Expr,
        id: EnumId,
        types: Vec<Ty>,
        want: bool,
        expected: Expected<'_>,
        span: Span,
    ) -> Expr {
        let decl = self.reg.enums[id.0].clone();
        let subject_ty = Ty::Variant(id, types);
        self.push_scope();
        let (binding, subject) = self.variant_temp(subject);
        let mut arms = Vec::new();
        let mut outs = Vec::new();
        for arm in &body.cases {
            self.push_scope();
            let mut pats = Vec::new();
            let mut bindings = Vec::new();
            let alternatives = arm.patterns.len() > 1;
            for pattern in &arm.patterns {
                // #1601: an explicit remainder also closes structural payload matches.
                if !alternatives && Self::is_wildcard(pattern) {
                    pats.push(Pat { kind: PatKind::Wild, ty: subject_ty.clone(), span: pattern.span });
                    continue;
                }
                match self.case_pattern(pattern, &subject_ty, &subject, alternatives, &mut bindings) {
                    Some(pat) => pats.push(pat),
                    // The names of a refused pattern exist, with an error type: no undefined variable after it.
                    None => self.poison_pattern(strip_grouping(pattern), &mut bindings),
                }
            }
            let mut guard = arm.guard.as_ref().map(|condition| self.case_guard(condition, &bindings));
            let out = self.block(&arm.body, want, expected);
            Self::trim_array_rests(&mut bindings, &out, &mut guard);
            outs.push(out.clone());
            let mut block = self.block_of(out);
            bindings.append(&mut block.stmts);
            block.stmts = bindings;
            arms.push(MatchArm { pats, guard, body: block });
            self.pop_scope();
        }
        let (exhaustive, tree) = self.variant_coverage(&decl, &subject_ty, &arms, body, span);
        let other = body
            .else_block
            .as_ref()
            .map(|b| self.block(b, want, expected));
        if let Some(other) = &other {
            outs.push(other.clone());
        }
        let (ty, diverges) = self.join(&outs.iter().collect::<Vec<_>>(), want, span);
        let result = Expr {
            kind: ExprKind::Match(Box::new(Match {
                // #1601: structural rows inspect the original variant, not only its tag.
                subject: if tree.is_some() { Self::typed(ExprKind::VariantTag(Box::new(subject)), Ty::Int, span) } else { subject },
                arms,
                else_block: other.map(|e| self.block_of(e)),
                exhaustive: exhaustive && body.else_block.is_none(),
                tree,
            })),
            ty: ty.clone(),
            diverges,
            span,
        };
        self.pop_scope();
        Expr {
            kind: ExprKind::Block(Block {
                stmts: vec![
                    binding,
                    Stmt {
                        kind: StmtKind::Expr(result),
                        span,
                    },
                ],
                span,
            }),
            ty,
            diverges,
            span,
        }
    }

    /// Why a pattern is not a case of the value's enum `id` when it writes that enum's name and the file only lacks its
    /// import (#1856). `None` when the name means something here, or is another one.
    fn unimported_enum(&mut self, receiver: &ast::Expr, id: EnumId) -> Option<String> {
        let ast::ExprKind::Name(name) = &strip_grouping(receiver).kind else { return None };
        if self.local(&name.text).is_some() {
            return None;
        }
        let (decl, module) = (&self.reg.enums[id.0], &self.reg.modules[self.module]);
        if decl.name != name.text || module.scope.types.contains_key(&name.text) {
            return None;
        }
        let from = &self.reg.modules[decl.module];
        if from.hidden.contains(&decl.name) {
            return Some(format!("Enum {} is hidden in module \"{}\", so its cases have no name here", decl.name, from.name));
        }
        // As the file already names the module; a folder's import takes a name too.
        let import = module.imports.iter().find(|(file, _)| *file == decl.module);
        let path = import.map_or(from.name.as_str(), |(_, import)| import.path.literal.value.as_str());
        Some(format!("Enum {0} is not imported: add `import \"{path}\" take {0};`", decl.name))
    }

    /// The top pattern of a variant arm, `Enum.case(p, …)` of the subject's
    /// enum. `None` when it is reported and left out; its bindings become
    /// `let`s reading the payloads from `at`, the subject (#288).
    fn case_pattern(
        &mut self,
        pattern: &ast::Expr,
        ty: &Ty,
        at: &Expr,
        alternatives: bool,
        bindings: &mut Vec<Stmt>,
    ) -> Option<Pat> {
        let Ty::Variant(id, types) = ty else {
            unreachable!("a variant match")
        };
        let (callee, args) = match &strip_grouping(pattern).kind {
            ast::ExprKind::Call { key: Some(key), .. } => {
                self.error(key.span, "A static key is not allowed in a pattern");
                return None;
            }
            ast::ExprKind::Call { callee, args, .. } => (&**callee, &args[..]),
            _ => (pattern, &[][..]),
        };
        let case = match &strip_grouping(callee).kind {
            // #1607: `.name` is a case of the subject's enum.
            ast::ExprKind::ImpliedCase(name) => self.implied_case(name, callee.span, ty)?.1,
            ast::ExprKind::Get { object, name } => {
                match self.variant_receiver(object) {
                    Some((other, explicit)) if other == *id => {
                        if explicit.is_some_and(|explicit| explicit != *types) {
                            self.error(pattern.span, "Pattern has different enum type arguments");
                        }
                    }
                    _ => {
                        let message = self.unimported_enum(object, *id).unwrap_or_else(|| {
                            format!(
                                "Pattern {} cannot match a value of type {}",
                                self.pattern_text(pattern),
                                self.type_name(ty)
                            )
                        });
                        self.error(pattern.span, message);
                        return None;
                    }
                }
                let Some(case) = self.reg.enums[id.0].cases.iter().position(|c| c == &name.text) else {
                    self.error(name.span, "Unknown enum variant");
                    return None;
                };
                case
            }
            _ => {
                self.error(pattern.span, "Expected an enum variant pattern");
                return None;
            }
        };
        let fields = self.payload_types(ty, case);
        // A reported pattern still names its case, so the case counts as covered.
        let reported = |fields: &[(String, Ty)]| PatKind::Case {
            id: *id,
            args: types.clone(),
            case,
            fields: fields.iter().map(|(_, ty)| Pat { kind: PatKind::Error, ty: ty.clone(), span: pattern.span }).collect(),
        };
        if args.len() != fields.len() {
            self.error(pattern.span, "Wrong number of variant pattern bindings");
            return Some(Pat { kind: reported(&fields), ty: ty.clone(), span: pattern.span });
        }
        if alternatives && !args.is_empty() {
            self.error(pattern.span, "Payload patterns require a separate case arm");
            return Some(Pat { kind: reported(&fields), ty: ty.clone(), span: pattern.span });
        }
        let fields = self.payload_patterns(id.0, case, args, &fields, at, true, bindings);
        Some(Pat {
            kind: PatKind::Case { id: *id, args: types.clone(), case, fields },
            ty: ty.clone(),
            span: pattern.span,
        })
    }

    /// The guard of a case, `if condition` (#1242): a `bool` over the case's
    /// bindings. The guard block reads them again before the condition; they
    /// only read payloads, so nothing moves before the guard holds. It may
    /// call actions and throw, but not await: the decision tree has no
    /// suspension points.
    pub(super) fn case_guard(&mut self, condition: &ast::Expr, bindings: &[Stmt]) -> Block {
        let (value, bound) = self.condition(condition, "Guard");
        self.guard_block(value, bound, bindings, condition.span)
    }

    /// A checked guard with the groups it makes certain: they are variables in the case's body.
    pub(super) fn guard_block(&mut self, value: Expr, bound: Vec<super::regex::Bound>, bindings: &[Stmt], span: Span) -> Block {
        self.bind_groups(bound);
        if let Some(at) = crate::analysis::thir::first_in(&value, &|expr| matches!(expr.kind, ExprKind::Await(_))) {
            self.error(at, "Guards cannot await; await before the match");
        }
        let mut stmts = bindings.to_vec();
        stmts.push(Stmt { kind: StmtKind::Expr(value), span });
        Block { stmts, span }
    }

    /// The payload field names and types of `case` of the variant `ty`.
    pub(super) fn payload_types(&self, ty: &Ty, case: usize) -> Vec<(String, Ty)> {
        let Ty::Variant(id, types) = ty else {
            return Vec::new();
        };
        let decl = &self.reg.enums[id.0];
        let env: Vec<_> = decl.params.iter().copied().zip(types.iter().cloned()).collect();
        decl.payloads[case].iter().map(|(name, field)| (name.clone(), field.subst(&env))).collect()
    }

    /// One pattern per payload field of `case` of enum `id`; field `i` is
    /// read from `at` as variant field `offset + i`. `nested`: a field may
    /// hold a case pattern (a `match`); a `catch` binds names and `_` only.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn payload_patterns(
        &mut self,
        id: usize,
        case: usize,
        args: &[ast::Argument],
        fields: &[(String, Ty)],
        at: &Expr,
        nested: bool,
        bindings: &mut Vec<Stmt>,
    ) -> Vec<Pat> {
        let offset = 1 + self.reg.enums[id].payloads[..case].iter().map(Vec::len).sum::<usize>();
        let mut pats = Vec::new();
        for (index, (arg, (field, ty))) in args.iter().zip(fields).enumerate() {
            if arg.name.is_some() {
                self.error(arg.span, "Pattern bindings are positional");
            }
            let value = Self::typed(
                ExprKind::VariantGet {
                    value: Box::new(at.clone()),
                    field: offset + index,
                },
                ty.clone(),
                arg.span,
            );
            pats.push(self.payload_pattern(&arg.value, arg.span, field, ty, value, nested, bindings));
        }
        pats
    }

    /// A pattern for payload `field` of type `ty`, whose value `at` reads:
    /// `_`, a binding, or (when `nested`) a case of a variant at any depth (#288).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn payload_pattern(
        &mut self,
        pattern: &ast::Expr,
        span: Span,
        field: &str,
        ty: &Ty,
        at: Expr,
        nested: bool,
        bindings: &mut Vec<Stmt>,
    ) -> Pat {
        let pat = |kind: PatKind| Pat { kind, ty: ty.clone(), span };
        // No grouping: `((x))` is refused as before nesting (#288).
        let inner = pattern;
        let (callee, args) = match &inner.kind {
            // #1601: brackets always denote structure, including variant payloads.
            ast::ExprKind::Array { elements } => return self.array_pattern(elements, ty, at, span, bindings),
            ast::ExprKind::Name(name) if name.text == "_" => return pat(PatKind::Wild),
            ast::ExprKind::Name(name) => {
                // #1244: a pattern never rebinds a constant. A name that is a constant of the module is refused, not
                // silently turned into a new binding that hides it; the binding is still declared, with the error
                // type, so the arm reports nothing more.
                let bound = if self.reg.find_const(self.module, &name.text).is_some() {
                    self.error(
                        name.span,
                        format!("Constant \"{}\" cannot be rebound by a pattern; bind another name", name.text),
                    );
                    Ty::Error
                } else {
                    ty.clone()
                };
                let local = self.declare(name, bound, false);
                bindings.push(Stmt {
                    kind: StmtKind::Let { local, value: at, once: false },
                    span,
                });
                return pat(PatKind::Bind(local));
            }
            _ if !nested => {
                self.error(span, "Expected a binding or _ in variant pattern");
                self.poison_pattern(pattern, bindings);
                return pat(PatKind::Error);
            }
            // #1241: an int (with a leading `-`), string, char or bool literal.
            ast::ExprKind::Literal(_) => return self.literal_pattern(pattern, span, field, ty),
            ast::ExprKind::Unary { op: ast::UnaryOp::Negate, operand, .. }
                if matches!(operand.kind, ast::ExprKind::Literal(ast::Literal::Int(_) | ast::Literal::Float(_))) =>
            {
                return self.literal_pattern(pattern, span, field, ty);
            }
            // #1603: an interval over an int, a char or a byte payload.
            ast::ExprKind::Range { .. } | ast::ExprKind::Interval { .. } => {
                if let Some(interval) = self.interval_pattern(pattern, ty) {
                    return interval;
                }
                self.error(span, "Expected a binding or _ in variant pattern");
                return pat(PatKind::Error);
            }
            // #1603: in an int, char or byte field a conversion such as `byte(0)`, or an operator over constants,
            // is a constant; `Enum.case(…)` still goes to the variant check and its message.
            ast::ExprKind::Call { callee, .. } | ast::ExprKind::Binary { left: callee, .. }
                if matches!(callee.kind, ast::ExprKind::Name(_) | ast::ExprKind::Literal(_))
                    && (Variants { reg: self.reg, array_limit: None }).domain(ty).is_some() =>
            {
                return self.literal_pattern(pattern, span, field, ty);
            }
            ast::ExprKind::Call { key: Some(key), .. } => {
                self.error(key.span, "A static key is not allowed in a pattern");
                return pat(PatKind::Error);
            }
            ast::ExprKind::Call { callee, args, .. } => (&**callee, &args[..]),
            ast::ExprKind::Get { .. } | ast::ExprKind::ImpliedCase(_) => (inner, &[][..]),
            _ => {
                self.error(span, "Expected a binding or _ in variant pattern");
                self.poison_pattern(pattern, bindings);
                return pat(PatKind::Error);
            }
        };
        let checked = 'checked: {
            // #1607: `.name` is a case of the field's own enum, after substitution.
            if let ast::ExprKind::ImpliedCase(name) = &strip_grouping(callee).kind {
                if ty.is_error() {
                    break 'checked None;
                }
                let Some((id, case)) = self.implied_case(name, callee.span, ty) else {
                    break 'checked None;
                };
                let Ty::Variant(_, types) = ty else {
                    if matches!(inner.kind, ast::ExprKind::Call { .. }) {
                        self.error(span, "Wrong number of variant pattern bindings");
                        break 'checked None;
                    }
                    let value = Self::typed(ExprKind::EnumCase { ty: id, case }, ty.clone(), span);
                    break 'checked Some(pat(PatKind::Value(value)));
                };
                let fields = self.payload_types(ty, case);
                if args.len() != fields.len() {
                    self.error(span, "Wrong number of variant pattern bindings");
                    break 'checked None;
                }
                let fields = self.payload_patterns(id.0, case, args, &fields, &at, true, bindings);
                break 'checked Some(pat(PatKind::Case { id, args: types.clone(), case, fields }));
            }
            let ast::ExprKind::Get { object, name } = &strip_grouping(callee).kind else {
                self.error(span, "Expected a binding or _ in variant pattern");
                break 'checked None;
            };
            if ty.is_error() {
                break 'checked None;
            }
            let receiver = self.variant_receiver(object);
            let (id, types) = match (ty, receiver) {
                (Ty::Variant(id, types), Some((other, explicit))) if other == *id => {
                    if explicit.is_some_and(|explicit| explicit != *types) {
                        self.error(span, "Pattern has different enum type arguments");
                    }
                    (*id, types.clone())
                }
                // A case of a payload-free enum (#1241), compared like a scalar `match` compares it.
                (Ty::Enum(id), None) if self.enum_receiver(object) == Some(*id) => {
                    if matches!(inner.kind, ast::ExprKind::Call { .. }) {
                        self.error(span, "Wrong number of variant pattern bindings");
                        break 'checked None;
                    }
                    let Some(case) = self.reg.enums[id.0].cases.iter().position(|c| c == &name.text) else {
                        self.error(name.span, "Unknown enum variant");
                        break 'checked None;
                    };
                    let value = Self::typed(ExprKind::EnumCase { ty: *id, case }, ty.clone(), span);
                    break 'checked Some(pat(PatKind::Value(value)));
                }
                // Not a case of any enum (`q.string()`, `x.field`): no pattern.
                (_, None) if self.enum_receiver(object).is_none() => {
                    let unimported = match ty {
                        Ty::Variant(id, _) | Ty::Enum(id) => self.unimported_enum(object, *id),
                        _ => None,
                    };
                    self.error(span, unimported.as_deref().unwrap_or("Expected a binding or _ in variant pattern"));
                    break 'checked None;
                }
                // A role is never taken apart into an implementation (#1438).
                (Ty::Role(..), Some((other, _))) => {
                    let message = self.role_pattern_message(pattern, ty, other);
                    self.error(span, message);
                    break 'checked None;
                }
                _ => {
                    let message = format!(
                        "Pattern {} cannot match payload \"{field}\" of type {}",
                        self.pattern_text(pattern),
                        self.type_name(ty)
                    );
                    self.error(span, message);
                    break 'checked None;
                }
            };
            let Some(case) = self.reg.enums[id.0].cases.iter().position(|c| c == &name.text) else {
                self.error(name.span, "Unknown enum variant");
                break 'checked None;
            };
            let fields = self.payload_types(ty, case);
            if args.len() != fields.len() {
                self.error(span, "Wrong number of variant pattern bindings");
                break 'checked None;
            }
            let fields = self.payload_patterns(id.0, case, args, &fields, &at, true, bindings);
            Some(pat(PatKind::Case { id, args: types, case, fields }))
        };
        // The names inside a refused pattern exist, with an error type, so the
        // branch reports no undefined variable for them.
        checked.unwrap_or_else(|| {
            self.poison_bindings(args, bindings);
            pat(PatKind::Error)
        })
    }

    /// Check one array level and build only the expressions its bindings read (#1601).
    /// Alternatives share one arm body, so no alternative may introduce array bindings (#1572).
    pub(super) fn array_pattern_binds(pattern: &ast::Expr) -> bool {
        match &pattern.kind {
            ast::ExprKind::Name(name) => name.text != "_",
            ast::ExprKind::Array { elements } => elements.iter().any(Self::array_pattern_binds),
            ast::ExprKind::Unpack { operand } | ast::ExprKind::Grouping(operand) => Self::array_pattern_binds(operand),
            ast::ExprKind::Call { callee, args, .. } if matches!(strip_grouping(callee).kind, ast::ExprKind::Get { .. } | ast::ExprKind::ImpliedCase(_)) => args.iter().any(|arg| Self::array_pattern_binds(&arg.value)),
            _ => false,
        }
    }

    pub(super) fn array_pattern(&mut self, elements: &[ast::Expr], ty: &Ty, at: Expr, span: Span, bindings: &mut Vec<Stmt>) -> Pat {
        let Ty::Array(element_ty) = ty else {
            if !ty.is_error() {
                let found = self.type_name(ty);
                self.error(span, format!("An array pattern matches an array, and this value is {found}"));
            }
            for element in elements { self.poison_pattern(element, bindings); }
            return Pat { kind: PatKind::Error, ty: ty.clone(), span };
        };
        let rest = elements.iter().position(|e| matches!(e.kind, ast::ExprKind::Unpack { .. }));
        let fixed = elements.len() - usize::from(rest.is_some());
        let integer = |n: usize| Self::typed(ExprKind::Constant(Constant::Int(n.to_string())), Ty::Int, span);
        let size = Self::typed(ExprKind::Call {
            callee: crate::analysis::thir::Callee::Builtin { receiver: Box::new(at.clone()), op: crate::analysis::thir::Builtin::ArraySize },
            args: Vec::new(), order: None, defaulted: Box::default(),
        }, Ty::Int, span);
        let mut fields = Vec::new();
        for (i, item) in elements.iter().enumerate() {
            if let ast::ExprKind::Unpack { operand } = &item.kind {
                if Some(i) != rest { self.error(item.span, "Only one rest pattern is allowed per array level"); }
                if !matches!(operand.kind, ast::ExprKind::Name(_)) {
                    self.error(item.span, "An array rest pattern is name... or _...");
                    continue;
                }
                if Self::is_wildcard(operand) { continue; }
                let end = self.binary_values(ast::BinaryOp::Subtract, size.clone(), integer(fixed - i), span);
                let slice = Self::typed(ExprKind::Call {
                    callee: crate::analysis::thir::Callee::Builtin { receiver: Box::new(at.clone()), op: crate::analysis::thir::Builtin::ArraySlice },
                    args: vec![integer(i), end], order: None, defaulted: Box::default(),
                }, ty.clone(), item.span);
                self.payload_pattern(operand, operand.span, "rest", ty, slice, true, bindings);
                continue;
            }
            let index = if rest.is_some_and(|r| i > r) {
                self.binary_values(ast::BinaryOp::Subtract, size.clone(), integer(elements.len() - i), span)
            } else { integer(i) };
            let value = Self::typed(ExprKind::Index { object: Box::new(at.clone()), index: Box::new(index), fallback: None }, *element_ty.clone(), item.span);
            // Computations in brackets need an explicit equality migration (#1601).
            let variant = match &item.kind {
                ast::ExprKind::Get { object, .. } => self.enum_receiver(object).is_some() || self.variant_pattern_enum(item).is_some(),
                ast::ExprKind::Call { callee, .. } => matches!(callee.kind, ast::ExprKind::ImpliedCase(_))
                    || matches!(&callee.kind, ast::ExprKind::Name(name) if name.text == "byte" && **element_ty == Ty::Byte)
                    || self.variant_pattern_enum(item).is_some(),
                _ => false,
            };
            let supported = variant
                || matches!(item.kind, ast::ExprKind::Name(_) | ast::ExprKind::Literal(_) | ast::ExprKind::Array { .. } | ast::ExprKind::ImpliedCase(_) | ast::ExprKind::Range { .. } | ast::ExprKind::Interval { .. })
                || matches!(&item.kind, ast::ExprKind::Unary { op: ast::UnaryOp::Negate, operand, .. } if matches!(operand.kind, ast::ExprKind::Literal(_)));
            if !supported {
                self.error(item.span, "Computed elements are not structural array patterns; write `let expected = [...]; case expected` or `case _ if xs == [...]`");
                fields.push(Pat { kind: PatKind::Error, ty: *element_ty.clone(), span: item.span });
            } else {
                fields.push(self.payload_pattern(item, item.span, "array item", element_ty, value, true, bindings));
            }
        }
        Pat { kind: PatKind::Array { fields, rest }, ty: ty.clone(), span }
    }

    /// An unused named rest never materializes a slice (#1601).
    pub(super) fn trim_array_rests(bindings: &mut Vec<Stmt>, out: &Expr, guard: &mut Option<Block>) {
        let unused = |stmt: &Stmt, expr: &Expr| match &stmt.kind {
            StmtKind::Let { local, value: Expr { kind: ExprKind::Call { callee: crate::analysis::thir::Callee::Builtin { op: crate::analysis::thir::Builtin::ArraySlice, .. }, .. }, .. }, .. } =>
                crate::analysis::thir::first_in(expr, &|e| match &e.kind {
                    ExprKind::Local(found) => found == local,
                    ExprKind::Closure { captures, .. } => captures.iter().any(|(outer, _)| outer == local),
                    _ => false,
                }).is_none(),
            _ => false,
        };
        bindings.retain(|stmt| !unused(stmt, out));
        if let Some(guard) = guard
            && let Some(Stmt { kind: StmtKind::Expr(condition), .. }) = guard.stmts.last().cloned()
        {
            guard.stmts.retain(|stmt| !unused(stmt, &condition));
        }
    }

    /// A literal for payload `field` of type `ty` (#1241): the payload equals
    /// it by the scalar `==`. A float is refused: NaN and `-0.0` make its
    /// equality a trap.
    fn literal_pattern(&mut self, pattern: &ast::Expr, span: Span, field: &str, ty: &Ty) -> Pat {
        let pat = |kind: PatKind| Pat { kind, ty: ty.clone(), span };
        let float = |kind: &ast::ExprKind| matches!(kind, ast::ExprKind::Literal(ast::Literal::Float(_)));
        let written_float = match &pattern.kind {
            ast::ExprKind::Unary { operand, .. } => float(&operand.kind),
            kind => float(kind),
        };
        if written_float || *ty == Ty::Float {
            self.error(span, "Float patterns are not supported; compare in the case body");
            return pat(PatKind::Error);
        }
        let mut value = self.value(pattern, Expected::Required(ty));
        let found = Self::ty_of(&value);
        if ty.is_error() || found.is_error() {
            return pat(PatKind::Error);
        }
        // #1603: a constant int, char or byte (`byte(0)`, `ns.LIMIT`) is its value, beside intervals.
        if (Variants { reg: self.reg, array_limit: None }).domain(ty).is_some()
            && found.taken() == *ty
            && !matches!(value.kind, ExprKind::Constant(_))
            && let Ok(constant) = super::consts::constant_scalar(self.reg, &value)
        {
            value = Self::typed(ExprKind::Constant(constant), ty.clone(), value.span);
        }
        match &value.kind {
            ExprKind::Constant(Constant::Float(_)) => {
                self.error(span, "Float patterns are not supported; compare in the case body");
                pat(PatKind::Error)
            }
            ExprKind::Constant(_) if found.taken() == *ty => pat(PatKind::Value(value)),
            _ => {
                let message = format!(
                    "Pattern {} cannot match payload \"{field}\" of type {}",
                    self.pattern_text(pattern),
                    self.type_name(ty)
                );
                self.error(span, message);
                pat(PatKind::Error)
            }
        }
    }

    /// An interval pattern (#1603) over a subject of type `ty`: `a..b`, `a..=b`, `..b`, `..=b` or `a..`, its bounds
    /// constants of exactly that type, compared and never enumerated. `None` when the pattern is no interval, or is a
    /// closed range over a subject that is not an int, a char or a byte: there it is a range value, matched by `==`.
    /// A refused interval is a `PatKind::Error`, already reported.
    pub(super) fn interval_pattern(&mut self, pattern: &ast::Expr, ty: &Ty) -> Option<Pat> {
        let (start, end, inclusive, open) = match &pattern.kind {
            ast::ExprKind::Range { start, end, inclusive, .. } => (Some(&**start), Some(&**end), *inclusive, false),
            ast::ExprKind::Interval { start, end, inclusive, .. } => (start.as_deref(), end.as_deref(), *inclusive, true),
            _ => return None,
        };
        let span = pattern.span;
        let refused = |ty: &Ty| Some(Pat { kind: PatKind::Error, ty: ty.clone(), span });
        let sig = Variants { reg: self.reg, array_limit: None };
        let Some(domain) = sig.domain(ty) else {
            if !open && !ty.is_error() {
                return None;
            }
            if !ty.is_error() {
                let message = format!(
                    "An interval pattern matches an int, a char or a byte, and the subject is {}; use a guard: `case _ if …`",
                    self.type_name(ty)
                );
                self.error(span, message);
            }
            return refused(ty);
        };
        let mut bounds = Vec::new();
        for bound in [start, end] {
            let Some(bound) = bound else {
                bounds.push(None);
                continue;
            };
            let value = self.value(bound, Expected::Required(ty));
            let found = Self::ty_of(&value).taken();
            if found.is_error() {
                return refused(ty);
            }
            if found != *ty {
                let message = format!(
                    "Interval bound {} is {}, and the match is on {}; both bounds have the subject's type",
                    self.pattern_text(bound),
                    self.type_name(&found),
                    self.type_name(ty)
                );
                self.error(bound.span, message);
                return refused(ty);
            }
            match super::consts::constant_scalar(self.reg, &value) {
                Ok(constant) => bounds.push(Some(Self::typed(ExprKind::Constant(constant), ty.clone(), bound.span))),
                Err(reason) => {
                    // A reason that starts in lower case says why the bound is no constant; any other is a fault.
                    let message = if reason.starts_with(|c: char| c.is_lowercase()) {
                        format!(
                            "An interval bound is a constant, and this one is not: {reason}. For a limit known at run time, use a guard: `case _ if …`"
                        )
                    } else {
                        format!("Interval bound: {reason}")
                    };
                    self.error(bound.span, message);
                    return refused(ty);
                }
            }
        }
        let number = |bound: &Option<Expr>| match bound.as_ref().map(|bound| &bound.kind) {
            Some(ExprKind::Constant(constant)) => point(constant),
            _ => None,
        };
        let (lo, hi) = (number(&bounds[0]), number(&bounds[1]));
        let last = if inclusive { hi.clone() } else { hi.as_ref().map(|hi| okkama_runtime_core::integer::subtract(hi, &okkama_runtime_core::IntValue::from_i64(1))) };
        if patterns::empty_in(domain, &lo, &last) {
            let text = self.pattern_text(pattern);
            let message = match (&lo, &hi) {
                (Some(lo), Some(hi)) if !inclusive && okkama_runtime_core::integer::compare(lo, hi).is_eq() => format!(
                    "Interval {text} holds no value: its end is excluded; for the single value write `{}..={}`",
                    self.pattern_text(start.expect("a closed interval")),
                    self.pattern_text(end.expect("a closed interval"))
                ),
                (Some(lo), Some(hi)) if okkama_runtime_core::integer::compare(lo, hi).is_gt() => {
                    format!("Interval {text} holds no value: its start is above its end")
                }
                _ => format!("Interval {text} holds no {} value", self.type_name(ty)),
            };
            self.error(span, message);
            return refused(ty);
        }
        let mut bounds = bounds.into_iter();
        let (lo, hi) = (bounds.next().flatten(), bounds.next().flatten());
        Some(Pat { kind: PatKind::Interval { lo, hi, inclusive }, ty: ty.clone(), span })
    }

    /// Is the pattern `_`?
    pub(super) fn is_wildcard(pattern: &ast::Expr) -> bool {
        matches!(&pattern.kind, ast::ExprKind::Name(name) if name.text == "_")
    }

    /// The variant enum a pattern names (`Enum.case(…)` or `Enum.case` of a
    /// variant), whatever the subject: a pattern that takes a variant apart.
    pub(super) fn variant_pattern_enum(&mut self, pattern: &ast::Expr) -> Option<EnumId> {
        let callee = match &strip_grouping(pattern).kind {
            ast::ExprKind::Call { callee, .. } => &**callee,
            _ => pattern,
        };
        let ast::ExprKind::Get { object, .. } = &strip_grouping(callee).kind else {
            return None;
        };
        self.variant_receiver(object).map(|(id, _)| id)
    }

    /// Why a variant pattern on a value of role type `role` is refused
    /// (#1438): a role is never taken apart into one of its implementations.
    fn role_pattern_message(&mut self, pattern: &ast::Expr, role: &Ty, id: EnumId) -> String {
        format!(
            "Variant pattern {} cannot take apart a value of role type {}; match on a value of the enum type {}",
            self.pattern_text(pattern),
            self.type_name(role),
            self.reg.enums[id.0].name
        )
    }

    /// A variant pattern in a `match` over a value that is no variant: a
    /// role (#1438) or any other type (#1823). It is reported at the pattern
    /// instead of being read as a value whose names are undefined. Its names
    /// exist, with an error type, as `let`s in `bindings`. `false` when the
    /// pattern is an ordinary value. `map` is the map whose subscript is the
    /// subject, as written.
    pub(super) fn foreign_variant_pattern(
        &mut self,
        pattern: &ast::Expr,
        map: Option<&str>,
        subject: &Ty,
        bindings: &mut Vec<Stmt>,
    ) -> bool {
        let Some(id) = self.variant_pattern_enum(pattern) else {
            return false;
        };
        let message = match subject {
            Ty::Role(..) => Some(self.role_pattern_message(pattern, subject, id)),
            // The subject is reported already, or gives no value to match.
            Ty::Error | Ty::Never => None,
            _ => Some(self.foreign_pattern_message(pattern, map, subject, id)),
        };
        if let Some(message) = message {
            self.error(pattern.span, message);
        }
        self.poison_pattern(strip_grouping(pattern), bindings);
        true
    }

    /// Why a variant pattern on a value of another type is refused (#1823). `map[key]` is that value itself, which is
    /// where a `Maybe` is expected most often.
    fn foreign_pattern_message(&mut self, pattern: &ast::Expr, map: Option<&str>, subject: &Ty, id: EnumId) -> String {
        let mut message = format!(
            "Pattern {} cannot match a value of type {}",
            self.pattern_text(pattern),
            self.type_name(subject)
        );
        if self.reg.enums[id.0].name == "Maybe" && let Some(map) = map {
            message.push_str(&format!(
                "; a subscript gives the value itself: ask `{map}.has(key)`, or name another value with `{map}[key] else …`"
            ));
        }
        message
    }

    /// `.name` in a pattern (#1607): the case of the enum `ty`, the type the
    /// pattern's position expects (the subject's, or a payload field's after
    /// substitution). Nothing else is searched: another type is an error.
    pub(super) fn implied_case(&mut self, name: &ast::Name, span: Span, ty: &Ty) -> Option<(EnumId, usize)> {
        let id = match ty.taken() {
            Ty::Variant(id, _) | Ty::Enum(id) => id,
            Ty::Error => return None,
            other => {
                let found = self.type_name(&other);
                self.error(
                    span,
                    format!("Case `.{}` needs an enum at this place, and the value here is {found}; write the case with its enum", name.text),
                );
                return None;
            }
        };
        let cases = &self.reg.enums[id.0].cases;
        if let Some(case) = cases.iter().position(|c| c == &name.text) {
            return Some((id, case));
        }
        let mut close: Vec<(usize, &String)> = cases
            .iter()
            .map(|case| (crate::diagnostics::edit_distance(case, &name.text), case))
            .filter(|(distance, _)| {
                let length = name.text.chars().count();
                *distance < length && *distance <= if length <= 4 { 1 } else { 2 }
            })
            .collect();
        close.sort();
        let hint = match close.first() {
            Some((_, case)) => format!("; did you mean `.{case}`?"),
            None => format!("; its cases: {}", cases.iter().map(|case| format!(".{case}")).collect::<Vec<_>>().join(", ")),
        };
        let owner = self.type_name(&ty.taken());
        self.error(name.span, format!("{owner} has no case \"{}\"{hint}", name.text));
        None
    }

    /// `let`s of the names inside a refused payload pattern, with an error type.
    fn poison_bindings(&mut self, args: &[ast::Argument], bindings: &mut Vec<Stmt>) {
        for arg in args {
            self.poison_pattern(&arg.value, bindings);
        }
    }

    pub(super) fn poison_pattern(&mut self, pattern: &ast::Expr, bindings: &mut Vec<Stmt>) {
        match &pattern.kind {
            ast::ExprKind::Name(name) if name.text != "_" => {
                let local = self.declare(name, Ty::Error, false);
                bindings.push(Stmt {
                    kind: StmtKind::Let { local, value: Self::poisoned(pattern.span), once: false },
                    span: pattern.span,
                });
            }
            ast::ExprKind::Array { elements } => { for element in elements { self.poison_pattern(element, bindings); } }
            ast::ExprKind::Unpack { operand } => self.poison_pattern(operand, bindings),
            ast::ExprKind::Grouping(inner) => self.poison_pattern(inner, bindings),
            ast::ExprKind::Call { args, .. } => self.poison_bindings(args, bindings),
            _ => {}
        }
    }

    /// A pattern as written, for a message.
    fn pattern_text(&mut self, pattern: &ast::Expr) -> String {
        match &pattern.kind {
            ast::ExprKind::Grouping(inner) => self.pattern_text(inner),
            ast::ExprKind::Name(name) => name.text.clone(),
            ast::ExprKind::ImpliedCase(name) => format!(".{}", name.text),
            ast::ExprKind::Get { object, name } => format!("{}.{}", self.pattern_text(object), name.text),
            ast::ExprKind::Call { callee, args, .. } => {
                let args: Vec<String> = args.iter().map(|arg| self.pattern_text(&arg.value)).collect();
                format!("{}({})", self.pattern_text(callee), args.join(", "))
            }
            ast::ExprKind::TypeValue(ty) => {
                let resolved = self.resolve_type(ty);
                self.type_name(&resolved)
            }
            ast::ExprKind::Literal(literal) => match literal {
                ast::Literal::Int(int) => {
                    let prefix = match int.radix {
                        crate::syntax::token::Radix::Binary => "0b",
                        crate::syntax::token::Radix::Decimal => "",
                        crate::syntax::token::Radix::Hexadecimal => "0x",
                    };
                    format!("{prefix}{}", int.digits)
                }
                ast::Literal::Float(float) => float.text(),
                ast::Literal::String(text) => format!("{:?}", text.value),
                ast::Literal::Char(ch) => format!("{ch:?}"),
                ast::Literal::Bool(value) => value.to_string(),
            },
            ast::ExprKind::Unary { op: ast::UnaryOp::Negate, operand, .. } => format!("-{}", self.pattern_text(operand)),
            // #1603: an interval as written.
            ast::ExprKind::Range { .. } | ast::ExprKind::Interval { .. } | ast::ExprKind::Binary { .. } => {
                self.reg.source_text(self.module, pattern.span).unwrap_or("…").to_string()
            }
            _ => "…".to_string(),
        }
    }

    /// A pattern as checked, with its bindings' names, for a message.
    fn typed_pat_text(&self, pat: &Pat) -> String {
        match &pat.kind {
            PatKind::Case { id, case, fields, .. } => {
                let decl = &self.reg.enums[id.0];
                let name = format!("{}.{}", decl.name, decl.cases[*case]);
                if fields.is_empty() {
                    return name;
                }
                let fields: Vec<String> = fields.iter().map(|field| self.typed_pat_text(field)).collect();
                format!("{name}({})", fields.join(", "))
            }
            PatKind::Array { fields, rest } => {
                let mut items: Vec<_> = fields.iter().map(|p| self.typed_pat_text(p)).collect();
                if let Some(at) = rest { items.insert(*at, "_...".into()); }
                format!("[{}]", items.join(", "))
            }
            PatKind::Bind(local) => self.locals[local.0].name.clone(),
            PatKind::Interval { lo, hi, inclusive } => {
                let text = |bound: &Option<Expr>| match bound.as_ref().map(|bound| &bound.kind) {
                    Some(ExprKind::Constant(value)) => constant_text(value),
                    _ => String::new(),
                };
                format!("{}{}{}", text(lo), if *inclusive { "..=" } else { ".." }, text(hi))
            }
            PatKind::Value(value) => match Self::scalar_pattern(pat) {
                Some(pattern) => self.pat_text(&pattern, &pat.ty),
                None => match &value.kind {
                    ExprKind::Local(local) => self.locals[local.0].name.clone(),
                    _ => "_".to_string(),
                },
            },
            PatKind::Wild | PatKind::Error => "_".to_string(),
        }
    }

    /// A pattern the algorithms built, for a message: `Pair.both(Maybe.none, _)`.
    fn pat_text(&self, pattern: &Pattern, ty: &Ty) -> String {
        let (case, fields, id) = match (pattern, ty) {
            (Pattern::Lit { value, .. }, _) => return constant_text(value),
            // #1603: one value of the interval names it, its lower end when it has one.
            (Pattern::Range { lo, hi, .. }, ty) => {
                let Some(value) = lo.as_ref().or(hi.as_ref()) else {
                    return "_".to_string();
                };
                return match ty {
                    Ty::Char => value
                        .to_string()
                        .parse::<u32>()
                        .ok()
                        .and_then(char::from_u32)
                        .map_or_else(|| "_".to_string(), |ch| format!("{ch:?}")),
                    Ty::Byte => format!("byte({value})"),
                    _ => value.to_string(),
                };
            }
            (Pattern::Case { case, .. }, Ty::Bool) => return (*case == 1).to_string(),
            (Pattern::Case { case, .. }, Ty::Enum(id)) => {
                let decl = &self.reg.enums[id.0];
                return format!("{}.{}", decl.name, decl.cases[*case]);
            }
            (Pattern::Case { case, fields, .. }, Ty::Variant(id, _)) => (case, fields, id),
            _ => return "_".to_string(),
        };
        let decl = &self.reg.enums[id.0];
        let name = format!("{}.{}", decl.name, decl.cases[*case]);
        if fields.is_empty() {
            return name;
        }
        let types = self.payload_types(ty, *case);
        let fields: Vec<String> =
            fields.iter().zip(&types).map(|(field, (_, ty))| self.pat_text(field, ty)).collect();
        format!("{name}({})", fields.join(", "))
    }

    /// Exhaustiveness, redundancy and the decision tree of a variant match
    /// (#288): whether the arms cover every value, and the tree lowering follows.
    fn variant_coverage(
        &mut self,
        decl: &EnumInfo,
        ty: &Ty,
        arms: &[MatchArm],
        body: &ast::MatchBody,
        span: Span,
    ) -> (bool, Option<Box<VariantTree>>) {
        if arms.iter().flat_map(|arm| &arm.pats).any(Self::contains_array) {
            return (self.structural_coverage(ty, arms, body, span), None);
        }
        let mut rows = Vec::new();
        let mut owners = Vec::new();
        let mut reported = Vec::new();
        let mut guarded = Vec::new();
        let mut pats = Vec::new();
        for (arm, found) in arms.iter().enumerate() {
            for pat in &found.pats {
                rows.push(Self::pattern(pat));
                owners.push(arm);
                reported.push(Self::reported(pat));
                guarded.push(found.guard.is_some());
                pats.push(pat);
            }
        }
        let sig = Variants { reg: self.reg, array_limit: None };
        let mut budget = Budget::new();
        let checked = patterns::check(&sig, ty, &rows, &reported, &guarded, body.else_block.is_none(), &mut budget)
            .and_then(|report| Ok((report, patterns::decide(&sig, ty, &rows, &guarded, &mut budget)?)));
        let Ok((report, tree)) = checked else {
            self.error(span, "Match is too complex to check; split it into nested matches");
            return (true, None);
        };
        // The witnesses name one gap per missing case of a column, not every gap: a nested list ends with "…"
        // unless the arms and the witnesses together cover every value.
        let partial = report.missing.len() > patterns::WITNESSES || (!report.missing.is_empty() && {
            let mut closed = rows.clone();
            closed.extend(report.missing.iter().cloned());
            let flags = vec![false; closed.len()];
            let mut closed_guarded = guarded.clone();
            closed_guarded.resize(closed.len(), false);
            !patterns::check(&sig, ty, &closed, &flags, &closed_guarded, false, &mut Budget::new())
                .is_ok_and(|again| again.exhaustive)
        });
        let nested = rows.iter().any(Pattern::nested);
        for &row in &report.redundant {
            let message = self.redundant_message(&rows, &guarded, row, pats[row]);
            self.error(pats[row].span, message);
        }
        let exhaustive = report.exhaustive;
        // #286: an `else` after cases that cover every variant can never run.
        if report.covered && let Some(block) = &body.else_block {
            self.error(block.span, "Unreachable else: the cases already cover every value");
        }
        if !exhaustive && body.else_block.is_none() {
            let missing: Vec<String> = if nested {
                let mut named: Vec<String> =
                    report.missing.iter().take(patterns::WITNESSES).map(|witness| self.pat_text(witness, ty)).collect();
                if partial {
                    named.push("…".to_string());
                }
                named
            } else {
                // A guarded row covers nothing (#1242).
                decl.cases
                    .iter()
                    .enumerate()
                    .filter(|(case, _)| {
                        !rows.iter().zip(&guarded).any(|(row, guarded)| {
                            !guarded && matches!(row, Pattern::Case { case: seen, .. } if seen == case)
                        })
                    })
                    .map(|(_, name)| name.clone())
                    .collect()
            };
            self.error(span, format!("Non-exhaustive match: missing {}", missing.join(", ")));
        }
        (exhaustive, Some(Box::new(VariantTree { tree, rows: owners })))
    }

    pub(super) fn contains_array(pat: &Pat) -> bool {
        match &pat.kind {
            PatKind::Array { .. } => true,
            PatKind::Case { fields, .. } => fields.iter().any(Self::contains_array),
            _ => false,
        }
    }

    /// Exact lengths below the boundary and one stable >= boundary constructor (#1601).
    /// Above twice the largest fixed width no prefix can overlap any suffix in this match.
    pub(super) fn structural_coverage(&mut self, ty: &Ty, arms: &[MatchArm], body: &ast::MatchBody, span: Span) -> bool {
        fn width(pat: &Pat) -> usize {
            match &pat.kind {
                PatKind::Array { fields, .. } => fields.len().max(fields.iter().map(width).max().unwrap_or(0)),
                PatKind::Case { fields, .. } => fields.iter().map(width).max().unwrap_or(0),
                _ => 0,
            }
        }
        fn expand(pat: &Pat, limit: usize) -> Option<Vec<Pattern>> {
            let (fields, lengths) = match &pat.kind {
                PatKind::Array { fields, rest } => {
                    let choices = fields.iter().map(|p| expand(p, limit)).collect::<Option<Vec<_>>>()?;
                    return patterns::array_constructors(choices, *rest, limit, pat.span).ok();
                }
                PatKind::Case { fields, case, .. } => (fields, vec![*case]),
                _ => return Some(vec![Checker::pattern(pat)]),
            };
            let mut out = Vec::new();
            for case in lengths {
                let choices: Vec<Vec<Pattern>> = fields.iter().map(|p| expand(p, limit)).collect::<Option<_>>()?;
                let mut combinations = vec![Vec::new()];
                for choice in choices {
                    let mut next = Vec::new();
                    for prefix in combinations {
                        for item in &choice {
                            if next.len() >= 4096 { return None; }
                            let mut row = prefix.clone(); row.push(item.clone()); next.push(row);
                        }
                    }
                    combinations = next;
                }
                for fields in combinations {
                    out.push(Pattern::Case { case, fields, span: pat.span });
                    if out.len() > 4096 { return None; }
                }
            }
            Some(out)
        }
        let limit = arms.iter().flat_map(|a| &a.pats).map(width).max().unwrap_or(0) * 2 + 1;
        if limit > 256 {
            self.error(span, "Match is too complex to check; split it into nested matches");
            return false;
        }
        let mut rows = Vec::new();
        let mut guarded = Vec::new();
        let mut reported = Vec::new();
        let mut groups = Vec::new();
        for arm in arms {
            for pat in &arm.pats {
                let Some(expanded) = expand(pat, limit) else {
                    self.error(span, "Match is too complex to check; split it into nested matches"); return false;
                };
                let opaque = matches!(pat.kind, PatKind::Value(_)) && Self::scalar_pattern(pat).is_none();
                let start = rows.len();
                for row in expanded {
                    rows.push(row); guarded.push(arm.guard.is_some() || opaque); reported.push(Self::reported(pat));
                }
                groups.push((start..rows.len(), pat));
            }
        }
        let sig = Variants { reg: self.reg, array_limit: Some(limit) };
        let Ok(report) = patterns::check(&sig, ty, &rows, &reported, &guarded, false, &mut Budget::new()) else {
            self.error(span, "Match is too complex to check; split it into nested matches"); return false;
        };
        for (range, pat) in groups {
            if !Self::reported(pat) && range.clone().all(|row| report.redundant.contains(&row)) {
                let text = self.typed_pat_text(pat);
                self.error(pat.span, format!("Unreachable pattern {text}: earlier cases already cover it"));
            }
        }
        if report.covered && let Some(other) = &body.else_block {
            self.error(other.span, "Unreachable else: the cases already cover every value");
        }
        if !report.covered && body.else_block.is_none() {
            self.error(span, "Non-exhaustive match: array element or length tests may fail; add else or case _");
        }
        report.covered
    }

    /// A checked pattern as the pattern algorithms see it.
    fn pattern(pat: &Pat) -> Pattern {
        match &pat.kind {
            PatKind::Case { case, fields, .. } => Pattern::Case {
                case: *case,
                fields: fields.iter().map(Self::pattern).collect(),
                span: pat.span,
            },
            // #1601: array rows are expanded by structural_coverage before usefulness.
            PatKind::Array { .. } => Pattern::Wild,
            PatKind::Value(_) | PatKind::Interval { .. } => Self::scalar_pattern(pat).unwrap_or(Pattern::Wild),
            PatKind::Wild | PatKind::Bind(_) | PatKind::Error => Pattern::Wild,
        }
    }

    /// A value pattern of type `pat.ty` as the algorithms see it (#1241): a
    /// bool or a case of the payload-free enum is a case, another constant
    /// but a float a literal. `None` for any other value (a local, a call, a
    /// float): it may equal any value.
    fn scalar_pattern(pat: &Pat) -> Option<Pattern> {
        let span = pat.span;
        // #1603: an interval, its bounds as numbers of its domain, both included.
        if let PatKind::Interval { lo, hi, inclusive } = &pat.kind {
            let number = |bound: &Option<Expr>| match bound.as_ref().map(|bound| &bound.kind) {
                Some(ExprKind::Constant(value)) => point(value),
                _ => None,
            };
            let lo = number(lo);
            let hi = number(hi).map(|hi| if *inclusive { hi } else { okkama_runtime_core::integer::subtract(&hi, &okkama_runtime_core::IntValue::from_i64(1)) });
            return Some(Pattern::Range { lo, hi, span });
        }
        let PatKind::Value(value) = &pat.kind else {
            return None;
        };
        match (&value.kind, &pat.ty) {
            (ExprKind::EnumCase { ty, case }, Ty::Enum(id)) if ty == id => Some(Pattern::Case { case: *case, fields: Vec::new(), span }),
            (ExprKind::Constant(Constant::Bool(value)), Ty::Bool) => {
                Some(Pattern::Case { case: usize::from(*value), fields: Vec::new(), span })
            }
            (ExprKind::Constant(Constant::Float(_)), _) | (_, Ty::Bool | Ty::Enum(_)) => None,
            (ExprKind::Constant(value), _) => Some(Pattern::Lit { value: value.clone(), span }),
            _ => None,
        }
    }

    /// Why row `row` is redundant: a repeat of the case or literal an earlier
    /// unguarded row tests and nothing below it is a duplicate (#286), any
    /// other cover makes it unreachable (#288). One wording for variant and
    /// scalar matches (#1241).
    fn redundant_message(&self, rows: &[Pattern], guarded: &[bool], row: usize, pat: &Pat) -> String {
        let head = |pattern: &Pattern| match pattern {
            Pattern::Case { case, .. } if !pattern.nested() => Some(Head::Case(*case)),
            Pattern::Lit { value, .. } => Some(Head::Lit(value.clone())),
            _ => None,
        };
        let found = head(&rows[row]);
        let duplicate =
            found.is_some() && rows[..row].iter().zip(guarded).any(|(earlier, guarded)| !guarded && head(earlier) == found);
        match found {
            Some(Head::Case(_)) if duplicate && !matches!(pat.ty, Ty::Bool) => "Duplicate variant pattern".to_string(),
            Some(_) if duplicate => "Duplicate case pattern".to_string(),
            _ => format!("Unreachable case: earlier cases already cover {}", self.typed_pat_text(pat)),
        }
    }

    /// Redundancy and coverage of a scalar `match` by the variant checker
    /// (#1241): its rows are flat, so the check takes no budget. A value
    /// pattern the algorithms cannot see into is checked like a guarded `_`
    /// and never reported. Whether the unguarded rows cover every value.
    pub(super) fn scalar_coverage(&mut self, ty: &Ty, arms: &[MatchArm]) -> bool {
        let (rows, guarded, opaque, pats) = Self::scalar_rows(arms);
        let sig = Variants { reg: self.reg, array_limit: None };
        let reported = vec![false; rows.len()];
        // A flat match of cases and literals is checked outside the budget; intervals (#1603) take the walk.
        let Ok(report) = patterns::check(&sig, ty, &rows, &reported, &guarded, false, &mut Budget::new()) else {
            let span = pats.first().map_or(Span::empty(0), |pat| pat.span);
            self.error(span, "Match is too complex to check; split it into nested matches");
            return true;
        };
        for &row in &report.redundant {
            if !opaque[row] {
                let mut message = self.redundant_message(&rows, &guarded, row, pats[row]);
                // #1603: an interval or a literal names the earlier cases that cover it.
                if matches!(rows[row], Pattern::Range { .. } | Pattern::Lit { .. }) && message.starts_with("Unreachable") {
                    let covering: Vec<String> = (0..row)
                        .filter(|&earlier| {
                            !guarded[earlier] && !report.redundant.contains(&earlier) && patterns::overlap(&rows[earlier], &rows[row])
                        })
                        .map(|earlier| self.typed_pat_text(pats[earlier]))
                        .collect();
                    if !covering.is_empty() {
                        message.push_str(&format!(" ({})", covering.join(", ")));
                    }
                }
                self.error(pats[row].span, message);
            }
        }
        report.covered
    }

    /// The rows of a scalar match for the variant checker: each pattern, whether a guard (or an opaque value)
    /// keeps it from covering, whether the checker cannot see into it, and the pattern itself.
    fn scalar_rows(arms: &[MatchArm]) -> (Vec<Pattern>, Vec<bool>, Vec<bool>, Vec<&Pat>) {
        let (mut rows, mut guarded, mut opaque, mut pats) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for arm in arms {
            for pat in &arm.pats {
                // A guarded remainder (`case _ if`) is a wildcard: it covers
                // nothing, and earlier cases covering every value make it unreachable.
                let row = match pat.kind {
                    PatKind::Wild => Some(Pattern::Wild),
                    _ => Self::scalar_pattern(pat),
                };
                opaque.push(row.is_none());
                guarded.push(arm.guard.is_some() || row.is_none());
                rows.push(row.unwrap_or(Pattern::Wild));
                pats.push(pat);
            }
        }
        (rows, guarded, opaque, pats)
    }

    /// The values a scalar match with intervals (#1603) leaves out, as written, or `None` when it has no
    /// interval: the gaps between them are few and nameable.
    pub(super) fn scalar_missing(&self, ty: &Ty, arms: &[MatchArm]) -> Option<Vec<String>> {
        if !arms.iter().flat_map(|arm| &arm.pats).any(|pat| matches!(pat.kind, PatKind::Interval { .. })) {
            return None;
        }
        let (rows, guarded, _, _) = Self::scalar_rows(arms);
        let sig = Variants { reg: self.reg, array_limit: None };
        let reported = vec![false; rows.len()];
        let report = patterns::check(&sig, ty, &rows, &reported, &guarded, true, &mut Budget::new()).ok()?;
        let mut missing: Vec<String> =
            report.missing.iter().take(patterns::WITNESSES).map(|witness| self.pat_text(witness, ty)).collect();
        if report.missing.len() > patterns::WITNESSES {
            missing.push("…".to_string());
        }
        (!missing.is_empty()).then_some(missing)
    }

    /// Does the pattern hold one already reported?
    fn reported(pat: &Pat) -> bool {
        match &pat.kind {
            PatKind::Error => true,
            PatKind::Case { fields, .. } | PatKind::Array { fields, .. } => fields.iter().any(Self::reported),
            PatKind::Wild | PatKind::Bind(_) | PatKind::Value(_) | PatKind::Interval { .. } => false,
        }
    }

    /// An arm of a match on a variant's tag: case `case` runs `body`.
    fn tag_arm(case: usize, body: Block, span: Span) -> MatchArm {
        let value = Self::typed(ExprKind::Constant(Constant::Int(case.to_string())), Ty::Int, span);
        MatchArm {
            pats: vec![Pat { kind: PatKind::Value(value), ty: Ty::Int, span }],
            guard: None,
            body,
        }
    }

    /// A written constructor of a generic variant without type arguments
    /// (`Maybe.none`, `(Maybe.some(x))`): its specialization may need an expected type (#1457).
    pub(super) fn generic_constructor(&mut self, syntax: &ast::Expr) -> bool {
        let syntax = strip_grouping(syntax);
        let callee = match &syntax.kind {
            ast::ExprKind::Call { callee, .. } => strip_grouping(callee),
            _ => syntax,
        };
        let ast::ExprKind::Get { object, name } = &callee.kind else { return false; };
        if matches!(strip_grouping(object).kind, ast::ExprKind::TypeValue(_)) {
            return false;
        }
        let Some(id) = self.enum_receiver(object) else { return false; };
        let decl = &self.reg.enums[id.0];
        decl.variant && !decl.params.is_empty() && decl.cases.iter().any(|case| case == &name.text)
    }

    /// Resolve the written constructor, never a constant-inlined checked value.
    pub(super) fn explicit_variant_case(&mut self, syntax: &ast::Expr, checked: &Expr) -> Option<usize> {
        let Ty::Variant(expected, _) = Self::ty_of(checked).taken() else { return None; };
        let syntax = strip_grouping(syntax);
        let callee = match &syntax.kind {
            ast::ExprKind::Call { callee, .. } => strip_grouping(callee),
            _ => syntax,
        };
        let ast::ExprKind::Get { object, name } = &callee.kind else { return None; };
        let (id, _) = self.variant_receiver(object)?;
        if id != expected {
            return None;
        }
        self.reg.enums[id.0].cases.iter().position(|case| case == &name.text)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn variant_compare(
        &mut self,
        lhs: Expr,
        rhs: Expr,
        id: EnumId,
        types: Vec<Ty>,
        negate: bool,
        span: Span,
        selected: Option<usize>,
    ) -> Expr {
        let decl = self.reg.enums[id.0].clone();
        let env: Vec<_> = decl.params.iter().copied().zip(types).collect();
        self.push_scope();
        let (left_binding, left) = self.variant_temp(lhs);
        let (right_binding, right) = self.variant_temp(rhs);
        let tag = |value: Expr| Self::typed(ExprKind::VariantTag(Box::new(value)), Ty::Int, span);
        let same_tag = self.binary_values(
            ast::BinaryOp::Equal,
            tag(left.clone()),
            tag(right.clone()),
            span,
        );
        let mut cases = Vec::new();
        let mut offset = 1;
        for (case, fields) in decl.payloads.iter().enumerate() {
            if selected.is_some_and(|selected| selected != case) {
                offset += fields.len();
                continue;
            }
            let mut equal = Self::typed(ExprKind::Constant(Constant::Bool(true)), Ty::Bool, span);
            for (_, ty) in fields {
                let ty = ty.subst(&env);
                let a = Self::typed(
                    ExprKind::VariantGet {
                        value: Box::new(left.clone()),
                        field: offset,
                    },
                    ty.clone(),
                    span,
                );
                let b = Self::typed(
                    ExprKind::VariantGet {
                        value: Box::new(right.clone()),
                        field: offset,
                    },
                    ty,
                    span,
                );
                let field_equal = self.binary_values(ast::BinaryOp::Equal, a, b, span);
                equal = Self::typed(
                    ExprKind::Logical {
                        and: true,
                        left: Box::new(equal),
                        right: Box::new(field_equal),
                    },
                    Ty::Bool,
                    span,
                );
                offset += 1;
            }
            cases.push(Self::tag_arm(case, self.block_of(equal), span));
        }
        let fields_equal = Self::typed(
            ExprKind::Match(Box::new(Match {
                subject: tag(left),
                arms: cases,
                else_block: selected.map(|_| self.block_of(Self::typed(ExprKind::Constant(Constant::Bool(false)), Ty::Bool, span))),
                exhaustive: selected.is_none(),
                tree: None,
            })),
            Ty::Bool,
            span,
        );
        let mut result = Self::typed(
            ExprKind::Logical {
                and: true,
                left: Box::new(same_tag),
                right: Box::new(fields_equal),
            },
            Ty::Bool,
            span,
        );
        if negate {
            result = Self::typed(
                ExprKind::Unary {
                    op: crate::analysis::thir::UnaryOp::Not,
                    operand: Box::new(result),
                },
                Ty::Bool,
                span,
            );
        }
        self.pop_scope();
        Self::typed(
            ExprKind::Block(Block {
                stmts: vec![
                    left_binding,
                    right_binding,
                    Stmt {
                        kind: StmtKind::Expr(result),
                        span,
                    },
                ],
                span,
            }),
            Ty::Bool,
            span,
        )
    }

    pub(super) fn variant_method(
        &mut self,
        target: Expr,
        id: EnumId,
        types: Vec<Ty>,
        name: &ast::Name,
        args: &[ast::Argument],
        span: Span,
    ) -> Expr {
        // `text()` error enum — слот роли Error (порождённый текст варианта).
        if self.reg.enums[id.0].error && name.text == "text" {
            let error = Ty::role(self.reg.system.error);
            let target = self.coerce(target, &error, span, "Error value");
            let role = self.reg.system.error;
            return self.role_method(target, role, Vec::new(), name, args, span);
        }
        let output = match (id.0, name.text.as_str(), args.len()) {
            (1, "fold", 0) => EnumId(0),
            (0, "as_presence", 0) => EnumId(1),
            _ => {
                self.error(
                    span,
                    "Unknown variant action; use match to inspect its payload",
                );
                return Self::poisoned(span);
            }
        };
        let ty = Ty::Variant(output, types.clone());
        self.push_scope();
        let (binding, local) = self.variant_temp(target);
        let payload = Self::typed(
            ExprKind::VariantGet {
                value: Box::new(local.clone()),
                field: 1,
            },
            types[0].clone(),
            span,
        );
        let some = Self::typed(
            ExprKind::VariantNew {
                case: 0,
                values: vec![payload],
            },
            ty.clone(),
            span,
        );
        let none = Self::typed(
            ExprKind::VariantNew {
                case: 1,
                values: Vec::new(),
            },
            ty.clone(),
            span,
        );
        let result = Self::typed(
            ExprKind::Match(Box::new(Match {
                subject: Self::typed(ExprKind::VariantTag(Box::new(local)), Ty::Int, span),
                arms: vec![Self::tag_arm(0, self.block_of(some), span)],
                else_block: Some(self.block_of(none)),
                exhaustive: false,
                tree: None,
            })),
            ty.clone(),
            span,
        );
        self.pop_scope();
        Self::typed(
            ExprKind::Block(Block {
                stmts: vec![
                    binding,
                    Stmt {
                        kind: StmtKind::Expr(result),
                        span,
                    },
                ],
                span,
            }),
            ty,
            span,
        )
    }

    /// Give a `try?` with no successful path (`Maybe<never>`) the type its
    /// fallback decided: the expression and the `none` its handler makes.
    fn settle_try(value: &mut Expr, ty: &Ty) {
        value.ty = Some(ty.clone());
        if let ExprKind::Try(found) = &mut value.kind {
            for catch in &mut found.catches {
                for stmt in &mut catch.body.stmts {
                    if let StmtKind::Expr(none) = &mut stmt.kind
                        && matches!(none.kind, ExprKind::VariantNew { case: 1, .. })
                    {
                        none.ty = Some(ty.clone());
                    }
                }
            }
        }
    }

    /// The value a fallback gives (#1605): an expression, or the exit of a `let`, a block that diverges.
    pub(super) fn fallback_value(&mut self, fallback: Fallback<'_>, expected: Expected<'_>) -> Expr {
        match fallback {
            Fallback::Value(value) => self.value(value, expected),
            Fallback::Exit(exit) => {
                let (checked, _) = self.stmt(exit, false, Expected::Free);
                Expr {
                    kind: ExprKind::Block(Block { stmts: vec![checked], span: exit.span }),
                    ty: Some(Ty::Never),
                    diverges: true,
                    span: exit.span,
                }
            }
        }
    }

    pub(super) fn optional_fallback(
        &mut self,
        source: &ast::Expr,
        fallback: Fallback<'_>,
        expected: Expected<'_>,
        span: Span,
    ) -> Expr {
        let optional_expected = expected.ty().map(|t| Ty::Variant(EnumId(0), vec![t.clone()]));
        self.open_try = matches!(strip_grouping(source).kind, ast::ExprKind::TryMark { force: false, .. });
        let mut value = self.value(source, expected.with(optional_expected.as_ref()));
        self.open_try = false;
        let Ty::Variant(id, mut args) = Self::ty_of(&value) else {
            // A source that already failed has its error; the fallback adds none (#1439).
            if !Self::ty_of(&value).is_error() && !self.fallback_of_match(source) {
                if let Fallback::Exit(exit) = fallback {
                    let found = self.type_name(&Self::ty_of(&value));
                    let keyword = match exit.kind {
                        ast::StmtKind::Next { .. } => "next",
                        ast::StmtKind::Last { .. } => "last",
                        _ => "return",
                    };
                    self.error(
                        source.span,
                        format!("`let … else {keyword}` needs a Maybe or an index or key read as the whole value, and this is {found}"),
                    );
                } else {
                    self.error(span, "Optional fallback requires Maybe<T>");
                }
            }
            return Self::poisoned(span);
        };
        if id != EnumId(0) || args.len() != 1 {
            self.error(
                span,
                "Optional fallback requires Maybe<T>; fold Presence explicitly",
            );
            return Self::poisoned(span);
        }
        // `try?` with no successful path is always `none`: the fallback gives `T`.
        let settled = if args[0] == Ty::Never {
            let other = self.fallback_value(fallback, expected);
            let ty = Self::ty_of(&other);
            if ty.is_error() {
                return Self::poisoned(span);
            }
            Self::settle_try(&mut value, &Ty::Variant(EnumId(0), vec![ty.clone()]));
            args = vec![ty];
            Some(other)
        } else {
            None
        };
        self.push_scope();
        let (binding, local) = self.variant_temp(value);
        let payload = Self::typed(
            ExprKind::VariantGet {
                value: Box::new(local.clone()),
                field: 1,
            },
            args[0].clone(),
            span,
        );
        let other = match settled {
            Some(other) => other,
            None => {
                let other = self.fallback_value(fallback, Expected::Required(&args[0]));
                let at = other.span;
                self.coerce(other, &args[0], at, "Fallback")
            }
        };
        let result = Self::typed(
            ExprKind::Match(Box::new(Match {
                subject: Self::typed(ExprKind::VariantTag(Box::new(local)), Ty::Int, span),
                arms: vec![Self::tag_arm(0, self.block_of(payload), span)],
                else_block: Some(self.block_of(other)),
                exhaustive: false,
                tree: None,
            })),
            args[0].clone(),
            span,
        );
        self.pop_scope();
        Self::typed(
            ExprKind::Block(Block {
                stmts: vec![
                    binding,
                    Stmt {
                        kind: StmtKind::Expr(result),
                        span,
                    },
                ],
                span,
            }),
            args[0].clone(),
            span,
        )
    }
}

/// What follows the `else` of a fallback: a value, or the exit of a `let` (#1605).
#[derive(Clone, Copy)]
pub(super) enum Fallback<'a> {
    Value(&'a ast::Expr),
    Exit(&'a ast::Stmt),
}

/// A constant as a pattern prints it: `0`, `-1`, `"let"`, `'x'`.
fn constant_text(constant: &Constant) -> String {
    match constant {
        Constant::Int(text) => text.clone(),
        Constant::Float(bits) => f64::from_bits(*bits).to_string(),
        Constant::Str(text) => format!("{text:?}"),
        Constant::Char(ch) => format!("{ch:?}"),
        Constant::Bool(value) => value.to_string(),
        Constant::Byte(value) => format!("byte({value})"),
    }
}
