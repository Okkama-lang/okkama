//! Линтер (`okkama lint`, предупреждения в редакторе): корректный код, который,
//! вероятно, написан не так, как задумано.
//!
//! | код | правило |
//! | --- | --- |
//! | `unused-import` | имя из `take` (или псевдоним `as`) не встречается в файле, и ни одна встроенная форма файла на него не опирается (`ordering` на `Comparing`, #1336) |
//! | `unused-let` | значение `let` не читается (кроме имён с `_` в начале, групп регекса и объектов с `destroy`: их держат ради области жизни) |
//! | `unused-hidden` | `hidden`-действие объекта нигде не вызывается |
//! | `unreachable` | оператор после `return`, `throw`, `next`, `last` или другого ухода управления |
//! | `snake-case` | локальная, параметр, поле или действие не в `snake_case` |
//! | `hidden-error` | публичное действие бросает `hidden` error enum: снаружи его не поймать по типу |
//! | `non-exhaustive-match` | `match` по enum без payload без `else` пропускает варианты (для payload-enum это ошибка анализа) |
//! | `doc-note` | комментарий, который не документирует ни одно объявление, или обзор модуля по обе стороны импортов |
//! | `missing-docs` | отсутствует документация публичного объявления; ошибка только в завершённых волнах std |
//! | `word-list-comma` | слова `qw/…/` (#1566) выглядят как перечисление через запятую: каждое, кроме последнего, кончается `,`, а запятая войдёт в строку |
//! | `word-list-quotes` | каждое слово `qw/…/` в кавычках, а кавычки войдут в строку |
//! | `accessor` | публичное действие публичного объекта без параметров, чьё тело — только его поле (style guide 1.2, #1195); note: код выхода не меняет |
//!
//! Правила намеренно консервативны: ложное предупреждение хуже пропущенного.

use std::collections::HashSet;

use super::{Diagnostic, LineIndex, Severity};
use crate::analysis::registry::{MethodInfo, Registry};
use crate::analysis::thir::{self, Body, Callee, ExprKind, LocalId, StmtKind};
use crate::analysis::ty::{ObjectId, Ty};
use crate::source::{SourceFile, Span};
use crate::syntax::{ast, lexer, token::TokenKind};

pub fn lint(
    registry: &Registry<'_>,
    bodies: &[Body],
    source: &SourceFile,
    root: usize,
) -> Vec<Diagnostic> {
    let mut linter = Linter {
        registry,
        source,
        lines: LineIndex::new(source.text()),
        out: Vec::new(),
        called: HashSet::new(),
    };
    for body in bodies {
        linter.calls_in_block(&body.block);
    }
    for body in bodies.iter().filter(|body| body.module == root) {
        linter.body(body);
        linter.local_names(body);
        linter.accessor(body);
    }
    linter.imports(root);
    linter.word_lists();
    linter.hidden_actions(root);
    linter.declarations(registry.modules[root].program);
    linter
        .out
        .sort_by_key(|found| (found.range.start, found.message.clone()));
    linter
        .out
        .dedup_by(|a, b| a.range == b.range && a.message == b.message);
    linter.out
}

struct Linter<'r, 'a> {
    registry: &'r Registry<'a>,
    source: &'r SourceFile,
    lines: LineIndex<'r>,
    out: Vec<Diagnostic>,
    /// Вызванные действия: (объект, номер действия).
    called: HashSet<(usize, usize)>,
}

impl Linter<'_, '_> {
    /// The action as its declaration spells it (#1634): `get(=> "email")` for a keyed action, whose registry name
    /// is the internal `get$key$0`, with the key as written (`get(=> PHONE)`); the plain name otherwise. Only
    /// actions of the linted module are named, so the key's text is in this source.
    fn action_label(&self, method: &MethodInfo<'_>) -> String {
        let Some(decl) = method.decl else {
            return method.name.clone();
        };
        match decl.keyed.as_deref() {
            Some((_, key)) => format!("{}(=> {})", decl.name.text, self.source.slice(key.span)),
            None => decl.name.text.clone(),
        }
    }

    fn warn(&mut self, span: Span, code: &str, message: String, unnecessary: bool) {
        self.push(Severity::Warning, span, code, message, unnecessary);
    }

    /// A review aid (`Severity::Note`): shown, never a failure.
    fn note(&mut self, span: Span, code: &str, message: String) {
        self.push(Severity::Note, span, code, message, false);
    }

    fn push(
        &mut self,
        severity: Severity,
        span: Span,
        code: &str,
        message: String,
        unnecessary: bool,
    ) {
        self.out.push(Diagnostic {
            path: self.source.name().to_string(),
            range: self.lines.range(span),
            severity,
            message,
            code: Some(code.to_string()),
            unnecessary,
            fix: None,
        });
    }

    // ---- вызовы (для unused-hidden) ----

    fn calls_in_block(&mut self, block: &thir::Block) {
        let mut found = Vec::new();
        walk_block(block, &mut |expr| match &expr.kind {
            ExprKind::Call {
                callee: Callee::Method { object, method, .. },
                ..
            }
            | ExprKind::BoundAction { object, method, .. } => found.push((object.0, *method)),
            _ => {}
        });
        self.called.extend(found);
        for inner in closures(block) {
            self.calls_in_block(&inner.block);
        }
    }

    fn hidden_actions(&mut self, root: usize) {
        for (id, object) in self.registry.objects.iter().enumerate() {
            if object.module != root {
                continue;
            }
            for (index, method) in object.methods.iter().enumerate() {
                let Some(decl) = method.decl else {
                    continue;
                };
                if method.hidden && !self.called.contains(&(id, index)) {
                    self.warn(
                        decl.name.span,
                        "unused-hidden",
                        format!(
                            "hidden action `{}` of `{}` is never called",
                            self.action_label(method),
                            object.name
                        ),
                        true,
                    );
                }
            }
        }
    }

    // ---- тела ----

    fn body(&mut self, body: &Body) {
        let mut reads = HashSet::new();
        collect_reads(&body.block, &mut reads);
        let mut lets = Vec::new();
        collect_lets(&body.block, &mut lets);
        for local in lets {
            let decl = &body.locals[local.0];
            if reads.contains(&local) || decl.name.starts_with('_') || decl.span.is_empty() {
                continue;
            }
            if self.scoped(&decl.ty) {
                continue;
            }
            // The name of a regex group also says what the group is (#1546).
            if self.source.text()[..decl.span.start as usize].ends_with("(?<") {
                continue;
            }
            self.warn(
                decl.span,
                "unused-let",
                format!(
                    "`{}` is never read (name it `_{}` if that is intended)",
                    decl.name, decl.name
                ),
                true,
            );
        }
        self.unreachable(&body.block);
        self.enum_matches(&body.block);
        self.hidden_throws(body);
        for inner in closures(&body.block) {
            self.body(inner);
        }
    }

    /// Значение держат ради `destroy` в конце области.
    fn scoped(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Object(ObjectId(id), _) => self.registry.objects[*id].destroy.is_some(),
            Ty::Successor(inner) => self.scoped(inner),
            _ => false,
        }
    }

    fn unreachable(&mut self, block: &thir::Block) {
        for (index, stmt) in block.stmts.iter().enumerate() {
            let leaves = match &stmt.kind {
                StmtKind::Return(_)
                | StmtKind::Throw(_)
                | StmtKind::Rethrow
                | StmtKind::Next
                | StmtKind::Last(_) => true,
                StmtKind::Expr(expr) => expr.diverges,
                _ => false,
            };
            if leaves {
                if let Some(next) = block.stmts.get(index + 1) {
                    self.warn(
                        next.span,
                        "unreachable",
                        "unreachable code".to_string(),
                        true,
                    );
                }
                break;
            }
        }
        for stmt in &block.stmts {
            for_nested_blocks(stmt, &mut |inner| self.unreachable(inner));
        }
    }

    /// Публичное действие публичного объекта бросает `hidden` error enum.
    fn hidden_throws(&mut self, body: &Body) {
        let thir::BodyOwner::Method { object, method } = body.owner else {
            return;
        };
        let registry = self.registry;
        let info = &registry.objects[object.0];
        if info.methods[method].hidden || registry.modules[info.module].hidden.contains(&info.name)
        {
            return;
        }
        let mut thrown = Vec::new();
        collect_thrown(&body.block, &mut thrown);
        for (span, id) in thrown {
            let error = &registry.enums[id.0];
            if error.error && registry.modules[error.module].hidden.contains(&error.name) {
                self.warn(
                    span,
                    "hidden-error",
                    format!(
                        "public action `{}` throws hidden error `{}`; callers cannot catch it by type",
                        self.action_label(&info.methods[method]),
                        error.name
                    ),
                    false,
                );
            }
        }
    }

    /// `accessor` (style guide 1.2, #1195): a public action of a public object whose body is only its field,
    /// returned as it is. Read from THIR, where `cents` and `self.cents` are both `Field` and a parameter or
    /// local of the same name is not. Not an accessor: a hidden action or one of a hidden object (not the
    /// object's surface), an action with parameters, an async or successor action, a role's fake (test code),
    /// constructors, `destroy`, defaults, caps (a grant, 1.5), `main` and tests (not actions of an object), and an
    /// action that answers a role the object does: the role asks the question (a composite's leaf, a decorator
    /// chain's base, a fixed clock), so whether it should be asked is the role's review, not this object's. Nor is
    /// `string() is string`, the conversion the language itself calls for a `...string` parameter
    /// (`check::call::textual`): an object whose text is a field it keeps answers in the form callers use (1.3).
    fn accessor(&mut self, body: &Body) {
        let thir::BodyOwner::Method { object, method } = body.owner else {
            return;
        };
        let registry = self.registry;
        let info = &registry.objects[object.0];
        let action = &info.methods[method];
        let Some(decl) = action.decl else {
            return;
        };
        if action.hidden
            || action.is_async
            || !action.params.is_empty()
            // False for a successor, a constructor and a `void` action.
            || !body.returns_value
            || crate::syntax::prune::is_fake_object_name(&info.name)
            || registry.modules[info.module].hidden.contains(&info.name)
            || action.converts_to_text()
            || info.does.iter().any(|(role, _)| {
                registry.roles[role.0].methods.iter().any(|asked| asked.name == action.name && asked.params.is_empty())
            })
        {
            return;
        }
        let [stmt] = body.block.stmts.as_slice() else {
            return;
        };
        let mut value = match &stmt.kind {
            StmtKind::Expr(value) | StmtKind::Return(Some(value)) => value,
            _ => return,
        };
        // A coercion changes the static type only (a role, `any`): the caller still gets the field.
        while let ExprKind::Coerce { value: inner, .. } = &value.kind {
            value = inner;
        }
        let ExprKind::Field(field) = &value.kind else {
            return;
        };
        let Some(field) = info.fields.get(*field) else {
            return;
        };
        self.note(
            decl.name.span,
            "accessor",
            format!(
                "action `{}` of `{}` only returns its field `{}`; give `{}` the action its callers need \
                 instead (tell, don't ask: style guide 1.2)",
                self.action_label(action),
                info.name,
                field.name,
                info.name
            ),
        );
    }

    /// `match` по enum без payload: полнота не проверяется анализом (старое
    /// правило), поэтому пропущенные варианты — предупреждение. Только когда
    /// все образцы — варианты самого enum: иначе покрытие неизвестно.
    fn enum_matches(&mut self, block: &thir::Block) {
        let mut found = Vec::new();
        walk_block(block, &mut |expr| {
            let ExprKind::Match(matched) = &expr.kind else {
                return;
            };
            let Some(Ty::Enum(id)) = &matched.subject.ty else {
                return;
            };
            if matched.exhaustive || matched.else_block.is_some() {
                return;
            }
            let cases = &self.registry.enums[id.0].cases;
            let mut seen = vec![false; cases.len()];
            for arm in &matched.arms {
                for pattern in arm.values() {
                    match &pattern.kind {
                        // A guarded case covers nothing (#1242).
                        ExprKind::EnumCase { ty, case } if ty == id => seen[*case] |= arm.guard.is_none(),
                        _ => return,
                    }
                }
            }
            let missing: Vec<&str> = cases
                .iter()
                .zip(&seen)
                .filter(|(_, seen)| !**seen)
                .map(|(name, _)| name.as_str())
                .collect();
            if !missing.is_empty() {
                found.push((
                    expr.span,
                    format!(
                        "match over enum `{}` does not handle {}; add the cases or an `else` branch",
                        self.registry.enums[id.0].name,
                        missing.join(", ")
                    ),
                ));
            }
        });
        for (span, message) in found {
            self.warn(span, "non-exhaustive-match", message, false);
        }
    }

    // ---- исходник ----

    /// #1566: punctuation is word content in `qw/…/`, so commas or quotes carried over from an array literal end
    /// up in the strings. Only a list that looks wholly like that is flagged.
    fn word_lists(&mut self) {
        let lexed = lexer::lex(self.source.text());
        for token in &lexed.tokens {
            let Some(crate::syntax::token::TokenValue::Words(words)) = &token.value else { continue };
            let Some((_, init)) = words.split_last() else { continue };
            if !init.is_empty() && init.iter().all(|word| word.ends_with(',')) {
                self.warn(
                    token.span,
                    "word-list-comma",
                    "Possible unintended commas in a word list. Words are separated by whitespace. Commas become part of the resulting strings.".to_string(),
                    false,
                );
            }
            let quoted = |word: &String| {
                let word = word.trim_end_matches(',');
                word.len() >= 2 && (word.starts_with('"') && word.ends_with('"') || word.starts_with('\'') && word.ends_with('\''))
            };
            if words.iter().all(quoted) {
                self.warn(
                    token.span,
                    "word-list-quotes",
                    "Possible unintended quotes in a word list. Words need no quotes. Quotes become part of the resulting strings.".to_string(),
                    false,
                );
            }
        }
    }

    fn imports(&mut self, root: usize) {
        let program = self.registry.modules[root].program;
        let text = self.source.text();
        let lexed = lexer::lex(text);
        let inside_imports = |span: Span| {
            program
                .imports
                .iter()
                .any(|import| import.span.start <= span.start && span.end <= import.span.end)
        };
        let used: HashSet<&str> = lexed
            .tokens
            .iter()
            .filter(|token| token.kind == TokenKind::Identifier && !inside_imports(token.span))
            .map(|token| &text[token.span.range()])
            .collect();
        for import in &program.imports {
            // Скрытый импорт пути `std.…` пользователь не писал: путь и есть использование.
            if import
                .path
                .literal
                .value
                .starts_with(crate::lowering::std_paths::STD_IMPORT)
            {
                continue;
            }
            if let Some(alias) = &import.alias
                && import.take.is_empty() && !used.contains(alias.text.as_str()) {
                    self.warn(
                        alias.span,
                        "unused-import",
                        format!("import alias `{}` is never used", alias.text),
                        true,
                    );
                }
            // #1336: a standard declaration a builtin form of this file rested on (`ordering` on `Comparing`)
            // is used without being named, when this import is what loads its module: no name of the import
            // is used otherwise, and no other import of the file reaches the module.
            // A folder (#1534) may bring several modules.
            let mut imported: Vec<usize> = self.registry.modules[root]
                .imports
                .iter()
                .filter(|(_, decl)| std::ptr::eq(*decl, import))
                .map(|(module, _)| *module)
                .collect();
            if import.take.iter().any(|name| used.contains(name.text.as_str())) {
                imported.clear();
            } else if !imported.is_empty() {
                let others = self.loaded_without(root, import);
                imported.retain(|module| !others.contains(module));
            }
            let relied = |name: &str| {
                imported
                    .iter()
                    .filter_map(|module| self.registry.modules[*module].own.types.get(name))
                    .any(|decl| self.registry.relied.contains(&(root, *decl)))
            };
            for name in &import.take {
                if !used.contains(name.text.as_str()) && !relied(&name.text) {
                    self.warn(
                        name.span,
                        "unused-import",
                        format!("`{}` is imported but never used", name.text),
                        true,
                    );
                }
            }
        }
    }

    /// The modules the file loads through its imports other than `skip`, transitively (#1336).
    fn loaded_without(&self, root: usize, skip: &ast::ImportDecl) -> HashSet<usize> {
        let mut loaded = HashSet::new();
        let mut pending: Vec<usize> = self.registry.modules[root]
            .imports
            .iter()
            .filter(|(_, decl)| !std::ptr::eq(*decl, skip))
            .map(|(module, _)| *module)
            .collect();
        while let Some(module) = pending.pop() {
            if loaded.insert(module) {
                pending.extend(self.registry.modules[module].imports.iter().map(|(next, _)| *next));
            }
        }
        loaded
    }

    fn declarations(&mut self, program: &ast::Program) {
        for item in &program.items {
            match item {
                ast::Item::Object(decl) => self.members(&decl.members),
                ast::Item::Role(decl) => {
                    for member in &decl.members {
                        match member {
                            ast::RoleMember::Signature(signature) => {
                                self.name(&signature.name, "action");
                                self.params(&signature.params);
                            }
                            ast::RoleMember::Fake(fake) => self.members(&fake.members),
                            ast::RoleMember::Test(_) => {}
                        }
                    }
                }
                ast::Item::Action(decl) => self.params(&decl.params),
                ast::Item::NativeAction(decl) => self.params(&decl.params),
                _ => {}
            }
        }
    }

    /// `snake-case` for every local of the root module's bodies: `let`s, `for`
    /// and functional-block bindings and anonymous-action parameters, at any
    /// depth — inside a statement-level `loop`, an `if` or `match` expression,
    /// a closure (#1008). Declared action parameters are checked with their
    /// signatures.
    fn local_names(&mut self, body: &Body) {
        fn collect(body: &Body, declared: bool, out: &mut Vec<ast::Name>) {
            for (index, local) in body.locals.iter().enumerate() {
                let parameter = declared && body.params.iter().any(|param| param.0 == index);
                if !local.span.is_empty() && !parameter {
                    out.push(ast::Name { text: local.name.clone(), span: local.span });
                }
            }
            walk_block(&body.block, &mut |expr| {
                if let ExprKind::Closure { body, .. } = &expr.kind {
                    collect(body, false, out);
                }
            });
        }
        let mut names = Vec::new();
        collect(body, true, &mut names);
        for name in &names {
            self.name(name, "local");
        }
    }

    fn members(&mut self, members: &[ast::ObjectMember]) {
        for member in members {
            match member {
                ast::ObjectMember::Has(has) => {
                    for name in &has.names {
                        self.name(name, "field");
                    }
                }
                ast::ObjectMember::Action(action) => {
                    self.name(&action.name, "action");
                    self.params(&action.params);
                    if let Some((Some(binding), _)) = action.keyed.as_deref() { self.name(binding, "key"); }
                }
                ast::ObjectMember::Constructor(ctor) => {
                    if let ast::ConstructorForm::Full { params, .. } = &ctor.form {
                        self.params(params);
                    }
                }
                _ => {}
            }
        }
    }

    fn params(&mut self, params: &[ast::Param]) {
        for param in params {
            self.name(&param.name, "parameter");
        }
    }

    fn name(&mut self, name: &ast::Name, what: &str) {
        let text = &name.text;
        if text.chars().any(|ch| ch.is_ascii_uppercase())
            && text.starts_with(|ch: char| ch.is_ascii_lowercase() || ch == '_')
        {
            self.warn(
                name.span,
                "snake-case",
                format!("{what} `{text}` should be snake_case: `{}`", snake(text)),
                false,
            );
        }
    }
}

fn snake(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_uppercase() {
            if !out.is_empty() && !out.ends_with('_') {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

// ---- обход THIR ----

/// Каждое выражение блока (включая вложенные блоки, но не тела closures).
pub(crate) fn walk_block(block: &thir::Block, visit: &mut dyn FnMut(&thir::Expr)) {
    for stmt in &block.stmts {
        walk_stmt(stmt, visit);
    }
}

fn walk_stmt(stmt: &thir::Stmt, visit: &mut dyn FnMut(&thir::Expr)) {
    match &stmt.kind {
        StmtKind::Let { value, .. }
        | StmtKind::Expr(value)
        | StmtKind::Throw(value)
        | StmtKind::Defer(value)
        | StmtKind::BindField { value, .. }
        | StmtKind::StageField { value, .. }
        | StmtKind::Rebind { value, .. } => walk_expr(value, visit),
        StmtKind::Guarded { condition, stmt } => {
            walk_expr(condition, visit);
            walk_stmt(stmt, visit);
        }
        StmtKind::Return(value) | StmtKind::Last(value) => {
            if let Some(value) = value {
                walk_expr(value, visit);
            }
        }
        StmtKind::Confirm {
            condition,
            fallback,
        } => {
            walk_expr(condition, visit);
            if let Some(thir::Fallback::Throw(value) | thir::Fallback::Panic(value)) = fallback {
                walk_expr(value, visit);
            }
        }
        StmtKind::Rethrow | StmtKind::Next => {}
    }
}

fn walk_source(source: &thir::Source, visit: &mut dyn FnMut(&thir::Expr)) {
    match source {
        thir::Source::Range { start, end, .. } => {
            walk_expr(start, visit);
            walk_expr(end, visit);
        }
        thir::Source::Array(value)
        | thir::Source::Map(value)
        | thir::Source::Iterating(value)
        | thir::Source::Batching(value) => {
            walk_expr(value, visit)
        }
        thir::Source::Varargs(_) => {}
    }
}

pub(crate) fn walk_expr(expr: &thir::Expr, visit: &mut dyn FnMut(&thir::Expr)) {
    visit(expr);
    match &expr.kind {
        ExprKind::VariantNew { values, .. } => {
            for value in values {
                walk_expr(value, visit);
            }
        }
        ExprKind::Constant(_) | ExprKind::Global(_)
        | ExprKind::Local(_)
        | ExprKind::SelfValue
        | ExprKind::Field(_)
        | ExprKind::PendingField(_)
        | ExprKind::OwnerField(_)
        | ExprKind::EnumCase { .. }
        | ExprKind::TestCapability
        | ExprKind::Unreachable
        | ExprKind::Closure { .. } => {}
        ExprKind::VariantTag(value)
        | ExprKind::VariantGet { value, .. }
        | ExprKind::Unary { operand: value, .. }
        | ExprKind::Coerce { value, .. }
        | ExprKind::Cast { value, .. }
        | ExprKind::Panic(value)
        | ExprKind::Unpack(value)
        | ExprKind::RangeBound { range: value, .. }
        | ExprKind::Await(value)
        | ExprKind::Spawn(value)
        | ExprKind::CapSelect { owner: value, .. }
        | ExprKind::CapRead { cap: value, .. }
        | ExprKind::BoundRoleAction {
            receiver: value, ..
        }
        | ExprKind::BoundAction {
            receiver: value, ..
        } => walk_expr(value, visit),
        ExprKind::Binary { left, right, .. }
        | ExprKind::Logical { left, right, .. }
        | ExprKind::RatNew {
            numerator: left,
            denominator: right,
        }
        | ExprKind::Range {
            start: left,
            end: right,
            ..
        }
        | ExprKind::StreamWrite {
            sink: left,
            source: right,
            ..
        } => {
            walk_expr(left, visit);
            walk_expr(right, visit);
        }
        ExprKind::If {
            condition,
            then_block,
            else_block,
        } => {
            walk_expr(condition, visit);
            walk_block(then_block, visit);
            if let Some(block) = else_block {
                walk_block(block, visit);
            }
        }
        ExprKind::Match(found) => {
            walk_expr(&found.subject, visit);
            for arm in &found.arms {
                for pattern in arm.values() {
                    walk_expr(pattern, visit);
                }
                // The guard's binding `let`s repeat the body's: only its condition.
                if let Some(condition) = arm.condition() {
                    walk_expr(condition, visit);
                }
                walk_block(&arm.body, visit);
            }
            if let Some(block) = &found.else_block {
                walk_block(block, visit);
            }
        }
        ExprKind::Loop(block) | ExprKind::Block(block) => walk_block(block, visit),
        ExprKind::For { source, body, .. } => {
            walk_source(source, visit);
            walk_block(body, visit);
        }
        ExprKind::Try(found) => {
            walk_block(&found.body, visit);
            for catch in &found.catches {
                walk_block(&catch.body, visit);
            }
        }
        ExprKind::Call { callee, args, .. } => {
            match callee {
                Callee::Method { receiver, .. }
                | Callee::Role { receiver, .. }
                | Callee::Builtin { receiver, .. } => walk_expr(receiver, visit),
                Callee::Ctor { .. }
                | Callee::Native(_)
                | Callee::Test(_) => {}
            }
            for arg in args {
                walk_expr(arg, visit);
            }
        }
        ExprKind::Array(parts) => {
            for part in parts.iter().flat_map(thir::ArrayPart::exprs) {
                walk_expr(part, visit);
            }
        }
        ExprKind::Map(entries) => {
            for part in entries.iter().flat_map(thir::MapEntry::exprs) {
                walk_expr(part, visit);
            }
        }
        ExprKind::Index {
            object,
            index,
            fallback,
        } => {
            walk_expr(object, visit);
            walk_expr(index, visit);
            if let Some(fallback) = fallback {
                walk_expr(fallback, visit);
            }
        }
        ExprKind::Functional(functional) => {
            walk_source(&functional.source, visit);
            if let Some(initial) = &functional.initial {
                walk_expr(initial, visit);
            }
            if let Some(found) = &functional.found {
                walk_expr(found, visit);
            }
            walk_block(&functional.body, visit);
        }
        ExprKind::ArrayCast { parts, .. } => {
            for part in parts {
                match part {
                    thir::CastPart::One(value) | thir::CastPart::Spread(value) => {
                        walk_expr(value, visit)
                    }
                }
            }
        }
        ExprKind::Pack { items, spread } => {
            for item in items {
                walk_expr(item, visit);
            }
            if let Some(spread) = spread {
                walk_expr(spread, visit);
            }
        }
        ExprKind::CallValue { callee, args } => {
            walk_expr(callee, visit);
            for arg in args {
                walk_expr(arg, visit);
            }
        }
    }
}

/// Тела closures блока (без вложенных в них: их обходит `Linter::body`).
fn closures(block: &thir::Block) -> Vec<&Body> {
    let mut out = Vec::new();
    closures_in_block(block, &mut out);
    out
}

fn closures_in_block<'b>(block: &'b thir::Block, out: &mut Vec<&'b Body>) {
    for stmt in &block.stmts {
        let mut exprs = Vec::new();
        stmt_exprs(stmt, &mut exprs);
        for expr in exprs {
            closures_in_expr(expr, out);
        }
    }
}

fn closures_in_expr<'b>(expr: &'b thir::Expr, out: &mut Vec<&'b Body>) {
    if let ExprKind::Closure { body, .. } = &expr.kind {
        out.push(body);
        return;
    }
    let mut children = Vec::new();
    let mut blocks = Vec::new();
    children_of(expr, &mut children, &mut blocks);
    for child in children {
        closures_in_expr(child, out);
    }
    for block in blocks {
        closures_in_block(block, out);
    }
}

/// Выражения оператора верхнего уровня.
fn stmt_exprs<'b>(stmt: &'b thir::Stmt, out: &mut Vec<&'b thir::Expr>) {
    match &stmt.kind {
        StmtKind::Let { value, .. }
        | StmtKind::Expr(value)
        | StmtKind::Throw(value)
        | StmtKind::Defer(value)
        | StmtKind::BindField { value, .. }
        | StmtKind::StageField { value, .. }
        | StmtKind::Rebind { value, .. } => out.push(value),
        StmtKind::Guarded { condition, stmt } => {
            out.push(condition);
            stmt_exprs(stmt, out);
        }
        StmtKind::Return(Some(value)) | StmtKind::Last(Some(value)) => out.push(value),
        StmtKind::Confirm {
            condition,
            fallback,
        } => {
            out.push(condition);
            if let Some(thir::Fallback::Throw(value) | thir::Fallback::Panic(value)) = fallback {
                out.push(value);
            }
        }
        _ => {}
    }
}

/// Непосредственные подвыражения и блоки выражения.
fn children_of<'b>(
    expr: &'b thir::Expr,
    out: &mut Vec<&'b thir::Expr>,
    blocks: &mut Vec<&'b thir::Block>,
) {
    match &expr.kind {
        ExprKind::VariantNew { values, .. } => out.extend(values),
        ExprKind::VariantTag(value)
        | ExprKind::VariantGet { value, .. }
        | ExprKind::Unary { operand: value, .. }
        | ExprKind::Coerce { value, .. }
        | ExprKind::Cast { value, .. }
        | ExprKind::Panic(value)
        | ExprKind::Unpack(value)
        | ExprKind::RangeBound { range: value, .. }
        | ExprKind::Await(value)
        | ExprKind::Spawn(value)
        | ExprKind::CapSelect { owner: value, .. }
        | ExprKind::CapRead { cap: value, .. }
        | ExprKind::BoundRoleAction {
            receiver: value, ..
        }
        | ExprKind::BoundAction {
            receiver: value, ..
        } => out.push(value),
        ExprKind::Binary { left, right, .. }
        | ExprKind::Logical { left, right, .. }
        | ExprKind::RatNew {
            numerator: left,
            denominator: right,
        }
        | ExprKind::Range {
            start: left,
            end: right,
            ..
        }
        | ExprKind::StreamWrite {
            sink: left,
            source: right,
            ..
        } => {
            out.push(left);
            out.push(right);
        }
        ExprKind::If {
            condition,
            then_block,
            else_block,
        } => {
            out.push(condition);
            blocks.push(then_block);
            if let Some(block) = else_block {
                blocks.push(block);
            }
        }
        ExprKind::Match(found) => {
            out.push(&found.subject);
            for arm in &found.arms {
                out.extend(arm.values());
                out.extend(arm.condition());
                blocks.push(&arm.body);
            }
            if let Some(block) = &found.else_block {
                blocks.push(block);
            }
        }
        ExprKind::Loop(block) | ExprKind::Block(block) => blocks.push(block),
        ExprKind::For { source, body, .. } => {
            source_exprs(source, out);
            blocks.push(body);
        }
        ExprKind::Try(found) => {
            blocks.push(&found.body);
            for catch in &found.catches {
                blocks.push(&catch.body);
            }
        }
        ExprKind::Call { callee, args, .. } => {
            if let Callee::Method { receiver, .. }
            | Callee::Role { receiver, .. }
            | Callee::Builtin { receiver, .. } = callee
            {
                out.push(receiver);
            }
            out.extend(args.iter());
        }
        ExprKind::Array(parts) => out.extend(parts.iter().flat_map(thir::ArrayPart::exprs)),
        ExprKind::Map(entries) => out.extend(entries.iter().flat_map(thir::MapEntry::exprs)),
        ExprKind::Index {
            object,
            index,
            fallback,
        } => {
            out.push(object);
            out.push(index);
            if let Some(fallback) = fallback {
                out.push(fallback);
            }
        }
        ExprKind::Functional(functional) => {
            source_exprs(&functional.source, out);
            if let Some(initial) = &functional.initial {
                out.push(initial);
            }
            if let Some(found) = &functional.found {
                out.push(found);
            }
            blocks.push(&functional.body);
        }
        ExprKind::ArrayCast { parts, .. } => {
            for part in parts {
                match part {
                    thir::CastPart::One(value) | thir::CastPart::Spread(value) => out.push(value),
                }
            }
        }
        ExprKind::Pack { items, spread } => {
            out.extend(items.iter());
            if let Some(spread) = spread {
                out.push(spread);
            }
        }
        ExprKind::CallValue { callee, args } => {
            out.push(callee);
            out.extend(args.iter());
        }
        // Leaves have no children; a kind added later is walked through the
        // shared child visitor instead of being silently skipped (#1008).
        _ => crate::analysis::thir::each_child(expr, &mut |child| out.push(child)),
    }
}

fn source_exprs<'b>(source: &'b thir::Source, out: &mut Vec<&'b thir::Expr>) {
    match source {
        thir::Source::Range { start, end, .. } => {
            out.push(start);
            out.push(end);
        }
        thir::Source::Array(value)
        | thir::Source::Map(value)
        | thir::Source::Iterating(value)
        | thir::Source::Batching(value) => {
            out.push(value)
        }
        thir::Source::Varargs(_) => {}
    }
}

/// Читаемые локальные тела (closures читают свои захваты).
fn collect_reads(block: &thir::Block, reads: &mut HashSet<LocalId>) {
    walk_block(block, &mut |expr| match &expr.kind {
        ExprKind::Local(local) => {
            reads.insert(*local);
        }
        ExprKind::Closure { captures, .. } => {
            for (outer, _) in captures {
                reads.insert(*outer);
            }
        }
        ExprKind::For {
            source: thir::Source::Varargs(local),
            ..
        } => {
            reads.insert(*local);
        }
        ExprKind::Functional(functional) => {
            if let thir::Source::Varargs(local) = &functional.source {
                reads.insert(*local);
            }
        }
        _ => {}
    });
}

/// Локальные, объявленные `let` в этом теле (не в closures).
fn collect_lets(block: &thir::Block, out: &mut Vec<LocalId>) {
    for stmt in &block.stmts {
        if let StmtKind::Let { local, .. } = &stmt.kind {
            out.push(*local);
        }
        for_nested_blocks(stmt, &mut |inner| collect_lets(inner, out));
    }
}

/// Значения `throw` и `confirm ... else throw` типа варианта (вне замыканий).
fn collect_thrown(block: &thir::Block, out: &mut Vec<(Span, crate::analysis::ty::EnumId)>) {
    for stmt in &block.stmts {
        let value = match &stmt.kind {
            StmtKind::Throw(value) => Some(value),
            StmtKind::Confirm {
                fallback: Some(thir::Fallback::Throw(value)),
                ..
            } => Some(value),
            _ => None,
        };
        if let Some(Ty::Variant(id, _)) = value.and_then(|value| value.ty.as_ref()) {
            out.push((value.map_or(stmt.span, |value| value.span), *id));
        }
        for_nested_blocks(stmt, &mut |inner| collect_thrown(inner, out));
    }
}

/// Блоки внутри оператора (`if`, `match`, `for`, `try`, `loop`, вложенные
/// блоки) без тел closures.
fn for_nested_blocks(stmt: &thir::Stmt, visit: &mut dyn FnMut(&thir::Block)) {
    let mut exprs = Vec::new();
    stmt_exprs(stmt, &mut exprs);
    for expr in exprs {
        nested_in_expr(expr, visit);
    }
}

fn nested_in_expr(expr: &thir::Expr, visit: &mut dyn FnMut(&thir::Block)) {
    if matches!(expr.kind, ExprKind::Closure { .. }) {
        return;
    }
    let mut children = Vec::new();
    let mut blocks = Vec::new();
    children_of(expr, &mut children, &mut blocks);
    for block in blocks {
        visit(block);
    }
    for child in children {
        nested_in_expr(child, visit);
    }
}


/// The documentation model's notes (#1008): a comment block no declaration
/// owns, an overview on both sides of the imports. They were shown only by
/// the JSON export; here they are `doc-note` warnings.
pub fn doc_notes(source: &SourceFile, doc: &crate::doc::ModuleDoc) -> Vec<Diagnostic> {
    let lines = LineIndex::new(source.text());
    doc.notes.iter().map(|note| Diagnostic {
        path: source.name().to_string(), range: lines.range(note.span), severity: Severity::Warning,
        message: note.message.clone(), code: Some("doc-note".into()), unnecessary: false, fix: None,
    }).collect()
}

/// Documentation coverage uses the canonical public model, not token or
/// comment counts. Only completed std waves escalate warnings to errors.
pub fn missing_docs(source: &SourceFile, doc: &crate::doc::ModuleDoc, loader: &mut dyn crate::lowering::ModuleLoader) -> Vec<Diagnostic> {
    let severity = if crate::doc::coverage::enforced(doc, loader) { Severity::Error } else { Severity::Warning };
    let lines = LineIndex::new(source.text());
    doc.coverage().missing.into_iter().map(|missing| Diagnostic {
        path: source.name().to_string(), range: lines.range(missing.span), severity,
        message: format!("public declaration `{}` has no documentation", missing.name),
        code: Some("missing-docs".into()), unnecessary: false, fix: None,
    }).collect()
}
