//! Индекс корневого файла: обход THIR (локальные, поля, вызовы,
//! конструкторы, natives, варианты enum) и токенов (имена типов в
//! сигнатурах, аннотациях и импортах). Кроме символов индекс собирает
//! данные дополнения: члены каждого встреченного типа, области видимости
//! тел и имена области модуля.

use std::collections::{HashMap, HashSet};

use super::{
    Completion, CompletionKind, LineIndex, Location, Scope, Symbol, builtin_members,
    hover_text,
};
use crate::analysis::registry::{CtorShape, Registry, TypeRef};
use crate::analysis::thir::{self, Body, BodyOwner, Callee, ExprKind, StmtKind};
use crate::analysis::ty::{EnumId, ObjectId, RoleId, Ty};
use crate::lowering::NameKind;
use crate::source::{SourceFile, Span};
use crate::syntax::{ast, lexer, token::TokenKind};

/// Индекс корня: символы, члены типов, области видимости, имена модуля.
#[derive(Debug, Default)]
pub struct Index {
    pub selector_aliases: std::collections::HashMap<String, String>,
    pub key_actions: Vec<super::KeyAction>,
    pub diagnostics: Vec<super::Diagnostic>,
    pub symbols: Vec<Symbol>,
    pub members: HashMap<String, Vec<Completion>>,
    pub scopes: Vec<Scope>,
    pub globals: Vec<Completion>,
}

/// Индекс модуля `root` (индекс в `registry.modules` и `files`).
pub fn build(registry: &Registry<'_>, bodies: &[Body], files: &[SourceFile], root: usize, loader: &mut dyn crate::lowering::ModuleLoader) -> Index {
    // Constant folding and selector validation share the checker's Key representation.
    let module = &registry.modules[root];
    let mut paths: Vec<_> = module.scope.consts.iter().map(|(name, id)| (name.clone(), *id)).collect();
    for (alias, namespace) in &module.namespaces {
        for owner in &namespace.modules {
            paths.extend(registry.modules[*owner].own.consts.iter()
                .filter(|(name, _)| namespace.only.as_ref().is_none_or(|only| only.contains(*name))
                    && !registry.modules[*owner].hidden.contains(*name))
                .map(|(name, id)| (format!("{alias}.{name}"), *id)));
        }
    }
    let selector_aliases = paths.into_iter().filter_map(|(path, id)| {
        let crate::analysis::registry::ConstState::Done(Some(value)) = registry.const_state.get(id)? else { return None; };
        let key = crate::analysis::check::keyed::Key::from_value(&value.value, &value.ty, registry)?;
        Some((path, key.source_in(registry, root)))
    }).collect();
    let docs = crate::doc::Documentation::new(registry, files, loader);
    let mut diagnostics: Vec<_> = docs.modules[root].link_warnings.iter().map(|warning| super::Diagnostic {
        path: files[root].name().to_string(),
        range: LineIndex::new(files[root].text()).range(warning.span),
        severity: super::Severity::Warning,
        message: format!("unresolved documentation link [{}]", warning.name),
        code: Some("unresolved-doc-link".to_string()),
        unnecessary: false,
        fix: None,
    }).collect();
    diagnostics.extend(super::lint::missing_docs(&files[root], &docs.modules[root], loader));
    diagnostics.extend(super::lint::doc_notes(&files[root], &docs.modules[root]));
    let mut builder = Builder {
        registry,
        files,
        docs,
        root,
        lines: HashMap::new(),
        symbols: Vec::new(),
        members: HashMap::new(),
        scopes: Vec::new(),
        captures: Vec::new(),
    };
    for body in bodies.iter().filter(|body| body.module == root) {
        builder.body(body, owner_object(&body.owner));
    }
    let mut covered: HashSet<_> = builder.symbols.iter().map(|symbol| symbol.span).collect();
    for &(module, name, key, object, method) in &registry.selected_key_calls {
        if module == root {
            let (hover, definition) = builder.method_info(object, method);
            for at in [name, key] {
                if covered.insert(at) {
                    builder.push(at, hover.clone(), definition.clone());
                }
            }
        }
    }
    builder.const_uses();
    builder.declarations();
    builder.tokens();
    let globals = builder.globals();
    builder.folders(loader);
    Index {
        selector_aliases,
        key_actions: registry.key_actions.iter().filter(|(module, ..)| *module == root).map(|(_, span, target, insertion, text)| {
            super::KeyAction { range: super::LineIndex::new(files[root].text()).range(*span),
                target: Location { path: files[*target].name().into(), range: super::LineIndex::new(files[*target].text()).range(*insertion) }, text: text.clone() }
        }).collect(),
        diagnostics,
        symbols: builder.symbols,
        members: builder.members,
        scopes: builder.scopes,
        globals,
    }
}

fn owner_object(owner: &BodyOwner) -> Option<ObjectId> {
    match owner {
        BodyOwner::Method { object, .. }
        | BodyOwner::Ctor { object, .. }
        | BodyOwner::Default { object, .. }
        | BodyOwner::Destroy { object }
        | BodyOwner::CapField { object, .. } => Some(*object),
        BodyOwner::Entry | BodyOwner::Closure | BodyOwner::Test(_) => None,
    }
}

/// Вариант-вызов: snippet с параметрами.
fn completion_call(
    name: &str,
    kind: CompletionKind,
    params: &[String],
    detail: String,
    doc: String,
) -> Completion {
    let args: Vec<String> = params
        .iter()
        .enumerate()
        .map(|(index, param)| format!("${{{}:{param}}}", index + 1))
        .collect();
    Completion {
        label: name.to_string(),
        kind,
        detail,
        documentation: doc,
        insert: format!("{name}({})", args.join(", ")),
        snippet: true,
    }
}

struct Builder<'r, 'a> {
    registry: &'r Registry<'a>,
    files: &'r [SourceFile],
    docs: crate::doc::Documentation,
    root: usize,
    lines: HashMap<usize, LineIndex<'r>>,
    symbols: Vec<Symbol>,
    members: HashMap<String, Vec<Completion>>,
    scopes: Vec<Scope>,
    /// For each closure being walked: its capture locals and the declaration
    /// span of the outer local each one stands for (#1008).
    captures: Vec<HashMap<usize, Span>>,
}

impl<'r, 'a> Builder<'r, 'a> {
    fn text(&self) -> &'r str {
        self.files[self.root].text()
    }

    fn location(&mut self, module: usize, span: Span) -> Option<Location> {
        let file = self.files.get(module)?;
        let lines = self
            .lines
            .entry(module)
            .or_insert_with(|| LineIndex::new(file.text()));
        Some(Location {
            path: file.name().to_string(),
            range: lines.range(span),
        })
    }

    fn doc(&self, module: usize, span: Span) -> String {
        self.docs.hover(module, span).unwrap_or_default()
    }

    fn hover(&self, module: usize, span: Span, fallback: &str) -> String {
        self.docs.hover(module, span).unwrap_or_else(|| hover_text(fallback, ""))
    }

    fn push(&mut self, span: Span, hover: String, definition: Option<Location>) {
        self.push_typed(span, hover, definition, None);
    }

    /// Символ со значением типа `ty`: после `.` дополняются члены этого типа.
    fn push_typed(
        &mut self,
        span: Span,
        hover: String,
        definition: Option<Location>,
        ty: Option<&Ty>,
    ) {
        if span.is_empty() || span.end as usize > self.text().len() {
            return;
        }
        let ty = ty.and_then(|ty| self.members_of(ty));
        self.symbols.push(Symbol {
            span,
            hover,
            definition,
            ty,
            local: false,
        });
    }

    /// Символ локальной: переименование меняет все её вхождения в файле.
    fn push_local(&mut self, span: Span, hover: String, definition: Option<Location>, ty: &Ty) {
        self.push_typed(span, hover, definition, Some(ty));
        if let Some(symbol) = self.symbols.last_mut()
            && symbol.span == span {
                symbol.local = true;
            }
    }

    /// A type as the root module names it: short, and qualified only when
    /// another type of the program has the same name (#338). It is also the
    /// key of the type's members, so same-named types from different modules
    /// keep their own members (#1008).
    fn ty(&self, ty: &Ty) -> String {
        self.registry.type_name_in(self.root, ty)
    }

    /// Result types use the same module-qualified names as member-table keys.
    fn result_name(&self, result: &Option<Ty>) -> String {
        result.as_ref().map_or_else(|| "void".to_string(), |ty| self.ty(ty))
    }

    /// Параметры подписи `name is T`; variadic-хвост — как в исходнике, `...T`.
    fn params(&self, params: &[(String, Ty)], variadic: bool) -> Vec<String> {
        params
            .iter()
            .enumerate()
            .map(|(index, (name, ty))| match ty {
                Ty::Array(element) if variadic && index + 1 == params.len() => {
                    format!("{name} is ...{}", self.ty(element))
                }
                _ => format!("{name} is {}", self.ty(ty)),
            })
            .collect()
    }

    // ---- члены типов (дополнение) ----

    /// Ключ членов типа; члены вычисляются один раз.
    fn members_of(&mut self, ty: &Ty) -> Option<String> {
        let ty = match ty {
            Ty::Successor(inner) => inner,
            other => other,
        };
        if matches!(ty, Ty::Error | Ty::Never | Ty::Test) {
            return None;
        }
        let key = self.ty(ty);
        if !self.members.contains_key(&key) {
            self.members.insert(key.clone(), Vec::new());
            let found = self.compute_members(ty, &key);
            self.members.insert(key.clone(), found);
        }
        Some(key)
    }

    fn compute_members(&mut self, ty: &Ty, key: &str) -> Vec<Completion> {
        match ty {
            Ty::Object(id, _) => self.object_members(*id, false),
            Ty::Role(id, _) => self.role_members(*id),
            Ty::Cap(id, args, index) => {
                let info = &self.registry.objects[id.0];
                let cap = &info.caps[*index];
                let env: Vec<_> = info.params.iter().copied().zip(args.iter().cloned()).collect();
                cap.fields.iter().map(|(name, ty, _)| Completion {
                    label: name.clone(), kind: CompletionKind::Field,
                    detail: self.ty(&ty.subst(&env)),
                    documentation: format!("computed field of `{key}`"),
                    insert: name.clone(), snippet: false,
                }).collect()
            },
            Ty::Param(param) => match self.registry.params[param.0].bound.clone() {
                Some(bound) => self
                    .members_of(&bound)
                    .and_then(|bound| self.members.get(&bound).cloned())
                    .unwrap_or_default(),
                None => Vec::new(),
            },
            _ => builtin_members(key),
        }
    }

    fn method_completion(&self, object: ObjectId, method: usize) -> Completion {
        let info = &self.registry.objects[object.0];
        let found = &info.methods[method];
        let params = self.params(&found.params, found.variadic);
        // A successor's result is `Ty::Successor`, which prints its own `^` (#1117).
        let result = self.result_name(&found.result);
        let doc = found
            .decl
            .map(|decl| self.doc(info.module, decl.span))
            .unwrap_or_default();
        let names: Vec<String> = found.params.iter().map(|(name, _)| name.clone()).collect();
        let key = found.decl.and_then(|decl| decl.keyed.as_deref()).and_then(|(_, key)| self.registry.action_key_in(info.module, key, self.root));
        let public_name = found.decl.map_or(found.name.as_str(), |decl| decl.name.text.as_str());
        let mut completion = completion_call(
            public_name,
            CompletionKind::Method,
            &names,
            format!(
                "{}({}) is {result}",
                if found.is_async { "async " } else { "" },
                params.join(", ")
            ),
            doc,
        );
        if let Some(key) = key {
            let tail = params.join(", ");
            completion.detail = format!("{}(=> {key}{}{}) is {result}", if found.is_async { "async " } else { "" }, if tail.is_empty() { "" } else { ", " }, tail);
            completion.insert = format!("{public_name}(=> {key}{})", if names.is_empty() { String::new() } else { format!(", {}", names.iter().enumerate().map(|(i, name)| if found.variadic { format!("${{{}:{name}}}", i + 1) } else { format!("{name}: ${{{}:{name}}}", i + 1) }).collect::<Vec<_>>().join(", ")) });
        }
        completion
    }

    /// Действия объекта; `inside` — для `self`: с приватными действиями и полями.
    fn object_members(&self, object: ObjectId, inside: bool) -> Vec<Completion> {
        let info = &self.registry.objects[object.0];
        let mut out: Vec<Completion> = (0..info.methods.len())
            .filter(|index| {
                let method = &info.methods[*index];
                method.decl.is_some() && (inside || !method.hidden)
                    && method.decl.and_then(|decl| decl.keyed.as_deref()).is_none_or(|(_, key)| self.registry.action_key_in(info.module, key, self.root).is_some())
            })
            .map(|index| self.method_completion(object, index))
            .collect();
        if inside {
            for field in &info.fields {
                out.push(Completion {
                    label: field.name.clone(),
                    kind: CompletionKind::Field,
                    detail: self.ty(&field.ty),
                    documentation: format!("field of `{}`", self.ty(&Ty::Object(object, Vec::new()))),
                    insert: field.name.clone(),
                    snippet: false,
                });
            }
        }
        out
    }

    fn role_members(&self, role: RoleId) -> Vec<Completion> {
        let info = &self.registry.roles[role.0];
        info.methods
            .iter()
            .enumerate()
            .map(|(slot, method)| {
                let params = self.params(&method.params, method.variadic);
                let doc = info
                    .decl
                    .and_then(|decl| {
                        decl.members.iter().filter_map(|member| match member {
                            ast::RoleMember::Signature(signature) => Some(signature),
                            _ => None,
                        }).nth(slot).map(|signature| self.doc(info.module, signature.span))
                    })
                    .unwrap_or_default();
                let names: Vec<String> =
                    method.params.iter().map(|(name, _)| name.clone()).collect();
                completion_call(
                    &method.name,
                    CompletionKind::Method,
                    &names,
                    format!(
                        "{}({}) is {}",
                        if method.is_async { "async " } else { "" },
                        params.join(", "),
                        self.result_name(&method.result)
                    ),
                    doc,
                )
            })
            .collect()
    }

    /// Имя типа модуля как вариант дополнения.
    fn type_completion(&self, name: &str, found: TypeRef) -> Completion {
        let (kind, module, span, detail) = match found {
            TypeRef::Object(id) => {
                let info = &self.registry.objects[id.0];
                (
                    CompletionKind::Object,
                    info.module,
                    info.decl.map(|decl| decl.span),
                    "object",
                )
            }
            TypeRef::Role(id) => {
                let info = &self.registry.roles[id.0];
                (
                    CompletionKind::Role,
                    info.module,
                    info.decl.map(|decl| decl.span),
                    "role",
                )
            }
            TypeRef::Enum(id) => {
                let info = &self.registry.enums[id.0];
                (CompletionKind::Enum, info.module, Some(info.span), "enum")
            }
            TypeRef::Handle(id) => {
                let info = &self.registry.handles[id.0];
                (
                    CompletionKind::Object,
                    info.module,
                    Some(info.span),
                    "native object",
                )
            }
        };
        Completion {
            label: name.to_string(),
            kind,
            detail: detail.to_string(),
            documentation: span.map(|span| self.doc(module, span)).unwrap_or_default(),
            insert: name.to_string(),
            snippet: false,
        }
    }

    fn native_completion(&self, native: usize) -> Completion {
        let info = &self.registry.natives[native];
        let detail = super::outline::signature_text(&info.decl.params, &info.decl.result);
        let names: Vec<String> = info.params.iter().map(|(name, _)| name.clone()).collect();
        completion_call(
            &info.name,
            CompletionKind::Function,
            &names,
            detail,
            self.doc(info.module, info.decl.span),
        )
    }

    /// The uses of module constants in the root (#1006): hover with the
    /// constant's type and docs, and the way to its declaration.
    fn const_uses(&mut self) {
        let uses: Vec<(Span, usize)> =
            self.registry.const_uses.iter().filter(|(module, ..)| *module == self.root).map(|(_, span, id)| (*span, *id)).collect();
        for (span, id) in uses {
            let completion = self.const_completion(id);
            let info = &self.registry.consts[id];
            let definition = self.location(info.module, info.decl.name.span);
            // A qualified use ends at the constant's identifier, not its module alias.
            let name = Span::new(span.end - info.name.len() as u32, span.end);
            self.push(name, hover_text(&completion.detail, &completion.documentation), definition);
        }
    }

    /// A module constant (#153) as a completion: its name, type and docs (#1008).
    fn const_completion(&self, index: usize) -> Completion {
        let info = &self.registry.consts[index];
        let ty = match self.registry.const_state.get(index) {
            Some(crate::analysis::registry::ConstState::Done(Some(result))) => self.ty(&result.ty),
            _ => String::new(),
        };
        Completion {
            label: info.name.clone(),
            kind: CompletionKind::Variable,
            detail: if ty.is_empty() { format!("const {}", info.name) } else { format!("const {} is {ty}", info.name) },
            documentation: self.doc(info.module, info.decl.span),
            insert: info.name.clone(),
            snippet: false,
        }
    }

    /// The module's own names for `take` and `alias.`; `only` limits imported names.
    fn module_names(&self, module: usize, only: Option<&Vec<String>>) -> Vec<Completion> {
        let names = &self.registry.modules[module].own;
        let hidden = &self.registry.modules[module].hidden;
        let visible =
            |name: &String| only.is_none_or(|only| only.contains(name)) && !hidden.contains(name) && !crate::syntax::prune::is_fake_object_name(name);
        let mut out: Vec<Completion> = names
            .types
            .iter()
            .filter(|(name, _)| visible(name))
            .map(|(name, found)| self.type_completion(name, *found))
            .collect();
        out.extend(
            names
                .natives
                .iter()
                .filter(|(name, _)| visible(name))
                .map(|(_, native)| self.native_completion(*native)),
        );
        out.extend(names.consts.iter().filter(|(name, _)| visible(name)).map(|(_, index)| self.const_completion(*index)));
        out.sort_by(|a, b| a.label.cmp(&b.label));
        out
    }

    /// Имена области модуля; заодно `static:Enum`, `namespace:alias` и `module:path`.
    fn globals(&mut self) -> Vec<Completion> {
        let module = &self.registry.modules[self.root];
        let mut out: Vec<Completion> = module
            .scope
            .types
            .iter()
            .filter(|(name, _)| !module.hidden.contains(*name) && !crate::syntax::prune::is_fake_object_name(name))
            .map(|(name, found)| self.type_completion(name, *found))
            .collect();
        out.extend(
            module
                .scope
                .natives
                .values()
                .map(|native| self.native_completion(*native)),
        );
        out.extend(
            module
                .scope
                .consts
                .iter()
                .filter(|(name, _)| !module.hidden.contains(*name) && !crate::syntax::prune::is_fake_object_name(name))
                .map(|(_, index)| self.const_completion(*index)),
        );
        for (name, found) in &module.scope.types {
            if module.hidden.contains(name) || crate::syntax::prune::is_fake_object_name(name) { continue; }
            if let TypeRef::Object(id) = found {
                let info = &self.registry.objects[id.0];
                let ctors = (0..info.ctors.len())
                    .map(|ctor| {
                        let hover = self.ctor_hover(*id, ctor);
                        let signature = hover
                            .strip_prefix("```okkama\n")
                            .and_then(|rest| rest.lines().next())
                            .unwrap_or(name)
                            .to_string();
                        Completion {
                            label: name.clone(),
                            kind: CompletionKind::Object,
                            detail: signature,
                            documentation: hover,
                            insert: name.clone(),
                            snippet: false,
                        }
                    })
                    .collect();
                self.members.insert(format!("ctor:{name}"), ctors);
            }
            if let TypeRef::Enum(id) = found {
                let info = &self.registry.enums[id.0];
                let cases = info
                    .cases
                    .iter()
                    .map(|case| Completion {
                        label: case.clone(),
                        kind: CompletionKind::EnumMember,
                        detail: format!("{}.{case}", info.name),
                        documentation: String::new(),
                        insert: case.clone(),
                        snippet: false,
                    })
                    .collect();
                self.members.insert(format!("static:{name}"), cases);
                // #1611: the payload fields of each case, their types written with the enum's parameters, and those
                // parameters, so a nested `(.` completes the cases of the field's enum.
                let info = info.clone();
                let params = info
                    .params
                    .iter()
                    .map(|param| self.ty(&Ty::Param(*param)))
                    .map(|param| Completion {
                        label: param.clone(),
                        kind: CompletionKind::Enum,
                        detail: String::new(),
                        documentation: String::new(),
                        insert: param,
                        snippet: false,
                    })
                    .collect();
                self.members.insert(format!("params:{name}"), params);
                for (case, payload) in info.cases.iter().zip(&info.payloads) {
                    let fields = payload
                        .iter()
                        .map(|(field, ty)| Completion {
                            label: field.clone(),
                            kind: CompletionKind::Field,
                            detail: self.ty(ty),
                            documentation: String::new(),
                            insert: field.clone(),
                            snippet: false,
                        })
                        .collect();
                    self.members.insert(format!("payload:{name}.{case}"), fields);
                }
            }
        }
        for (alias, namespace) in &module.namespaces {
            // A folder's names are `folders`' (#1534): the modules here are only those the file uses.
            let names = namespace.modules.iter().flat_map(|file| self.module_names(*file, namespace.only.as_ref())).collect();
            self.members.insert(format!("namespace:{alias}"), names);
            out.push(Completion {
                label: alias.clone(),
                kind: CompletionKind::Module,
                detail: match &namespace.folder {
                    Some(folder) => format!("import \"{folder}\""),
                    None => format!("import \"{}\"", self.registry.modules[namespace.modules[0]].name),
                },
                documentation: match (&namespace.folder, &namespace.modules[..]) {
                    (None, [file]) => self.docs.modules[*file].overview.as_ref().map(|overview| overview.markdown()).unwrap_or_default(),
                    _ => String::new(),
                },
                insert: alias.clone(),
                snippet: false,
            });
        }
        for (dependency, import) in module.imports.iter().filter(|(_, import)| import.folder().is_none()) {
            let names = self.module_names(*dependency, None);
            self.members
                .insert(format!("module:{}", import.path.literal.value), names);
        }
        out.sort_by(|a, b| a.label.cmp(&b.label));
        out
    }

    /// The names of each imported folder (#1534): those the file uses as the analysis has them, the others from the
    /// tokens of their files, which nothing has parsed.
    fn folders(&mut self, loader: &mut dyn crate::lowering::ModuleLoader) {
        let module = &self.registry.modules[self.root];
        for import in &module.program.imports {
            let Some(folder) = import.folder() else { continue };
            let used = module.imports.iter().filter(|(_, from)| std::ptr::eq(*from, import));
            let mut names: Vec<Completion> = used.flat_map(|(file, _)| self.module_names(*file, None)).collect();
            for (name, kind, file) in crate::lowering::folder_names(folder, self.files[self.root].name(), loader) {
                if names.iter().any(|known| known.label == name) {
                    continue;
                }
                let (kind, what) = match kind {
                    NameKind::Object => (CompletionKind::Object, "object"),
                    NameKind::Role => (CompletionKind::Role, "role"),
                    NameKind::Enum => (CompletionKind::Enum, "enum"),
                    NameKind::Native => (CompletionKind::Function, "native action"),
                    NameKind::Const => (CompletionKind::Variable, "const"),
                };
                names.push(Completion {
                    label: name.clone(),
                    kind,
                    detail: format!("{what} of \"{file}\""),
                    documentation: String::new(),
                    insert: name,
                    snippet: false,
                });
            }
            names.sort_by(|a, b| a.label.cmp(&b.label));
            if import.take.is_empty() {
                self.members.insert(format!("namespace:{}", import.namespace()), names.clone());
            }
            self.members.insert(format!("module:{}", import.path.literal.value), names);
        }
    }

    // ---- тела ----

    fn body(&mut self, body: &Body, object: Option<ObjectId>) {
        let mut scope = Scope {
            span: body.span,
            locals: Vec::new(),
            selectors: HashMap::new(),
            object: None,
        };
        if let Some(object) = object {
            let key = format!("self:{}", self.registry.objects[object.0].name);
            if !self.members.contains_key(&key) {
                let found = self.object_members(object, true);
                self.members.insert(key.clone(), found);
            }
            scope.object = Some(key);
        }
        for (index, local) in body.locals.iter().enumerate() {
            // #1570: `$` has uses, but no source declaration or completion name.
            if local.name == "$" || local.span.is_empty() || !self.names_at(local.span, &local.name) {
                continue;
            }
            scope
                .locals
                .push((local.name.clone(), self.ty(&local.ty), local.span.start));
            let hover = self.local_hover(body, index);
            let definition = self.location(self.root, local.span);
            self.push_local(local.span, hover, definition, &local.ty);
        }
        if let BodyOwner::Method { object, method, .. } = body.owner {
            let info = &self.registry.objects[object.0];
            if let Some(decl) = info.methods[method].decl
                && let Some((Some(binding), key)) = decl.keyed.as_deref()
                && let Some((_, value)) = self.registry.key_values.get(&(info.module, key.span)) {
                scope.selectors.insert(binding.text.clone(), value.source_in(self.registry, self.root));
            }
        }
        self.scopes.push(scope);
        self.block(&body.block, body, object);
    }

    /// Текст корня в `span` — это имя `name`.
    fn names_at(&self, span: Span, name: &str) -> bool {
        self.text().get(span.range()) == Some(name)
    }

    fn local_hover(&self, body: &Body, index: usize) -> String {
        let local = &body.locals[index];
        let parameter = body.params.contains(&thir::LocalId(index));
        let signature = if local.name == "$" {
            // #1570: the element has a source span, but no variable declaration.
            format!("$ is {}", self.ty(&local.ty))
        } else if parameter {
            format!("{} is {}", local.name, self.ty(&local.ty))
        } else {
            format!("let {} is {}", local.name, self.ty(&local.ty))
        };
        hover_text(&signature, if parameter { "parameter" } else { "" })
    }

    fn block(&mut self, block: &thir::Block, body: &Body, object: Option<ObjectId>) {
        for stmt in &block.stmts {
            self.stmt(stmt, body, object);
        }
    }

    fn stmt(&mut self, stmt: &thir::Stmt, body: &Body, object: Option<ObjectId>) {
        match &stmt.kind {
            StmtKind::Let { value, .. } => self.expr(value, body, object),
            StmtKind::Expr(value) | StmtKind::Throw(value) | StmtKind::Defer(value) => {
                self.expr(value, body, object)
            }
            StmtKind::Guarded { condition, stmt } => {
                self.expr(condition, body, object);
                self.stmt(stmt, body, object);
            }
            StmtKind::Return(value) | StmtKind::Last(value) => {
                if let Some(value) = value {
                    self.expr(value, body, object);
                }
            }
            StmtKind::Confirm {
                condition,
                fallback,
            } => {
                self.expr(condition, body, object);
                match fallback {
                    Some(thir::Fallback::Throw(value)) | Some(thir::Fallback::Panic(value)) => {
                        self.expr(value, body, object)
                    }
                    None => {}
                }
            }
            StmtKind::BindField { field, value } | StmtKind::StageField { field, value } => {
                if let Some(object) = object {
                    let name = self.registry.objects[object.0].fields[*field].name.clone();
                    if let Some(span) = self.field_target(stmt.span, &name) {
                        self.field(span, object, *field);
                    }
                }
                self.expr(value, body, object);
            }
            StmtKind::Rebind { local, value } => {
                let name = &body.locals[local.0].name;
                let span = Span::new(stmt.span.start, stmt.span.start + name.len() as u32);
                if self.names_at(span, name) {
                    let hover = self.local_hover(body, local.0);
                    let definition = self.location(self.root, body.locals[local.0].span);
                    let ty = body.locals[local.0].ty.clone();
                    self.push_local(span, hover, definition, &ty);
                }
                self.expr(value, body, object);
            }
            StmtKind::Rethrow | StmtKind::Next => {}
        }
    }

    /// Имя поля в `field = v`, `self.field = v` или `^field = v`.
    fn field_target(&self, stmt: Span, name: &str) -> Option<Span> {
        let text = self.text().get(stmt.range())?;
        let skipped = if text.starts_with("self.") {
            5
        } else if text.starts_with('^') {
            1
        } else {
            0
        };
        text[skipped..].starts_with(name).then(|| {
            Span::new(
                stmt.start + skipped as u32,
                stmt.start + (skipped + name.len()) as u32,
            )
        })
    }

    fn exprs(&mut self, values: &[thir::Expr], body: &Body, object: Option<ObjectId>) {
        for value in values {
            self.expr(value, body, object);
        }
    }

    fn source(&mut self, source: &thir::Source, body: &Body, object: Option<ObjectId>) {
        match source {
            thir::Source::Range { start, end, .. } => {
                self.expr(start, body, object);
                self.expr(end, body, object);
            }
            thir::Source::Array(value)
            | thir::Source::Map(value)
            | thir::Source::Iterating(value)
            | thir::Source::Batching(value) => self.expr(value, body, object),
            thir::Source::Varargs(_) => {}
        }
    }

    fn expr(&mut self, expr: &thir::Expr, body: &Body, object: Option<ObjectId>) {
        match &expr.kind {
            ExprKind::VariantNew { values, .. } => {
                for value in values {
                    self.expr(value, body, object);
                }
            }
            ExprKind::VariantTag(value) | ExprKind::VariantGet { value, .. } => {
                self.expr(value, body, object)
            }
            ExprKind::Constant(_) | ExprKind::Global(_) | ExprKind::TestCapability | ExprKind::Unreachable => {}
            ExprKind::SelfValue => {
                if let Some(object) = object {
                    let name = self.registry.objects[object.0].name.clone();
                    self.push(expr.span, hover_text(&format!("self is {name}"), ""), None);
                }
            }
            ExprKind::Local(local) => {
                let decl = &body.locals[local.0];
                if self.names_at(expr.span, &decl.name) {
                    let hover = self.local_hover(body, local.0);
                    // A capture local has no span of its own: it is the outer
                    // local, so references and rename reach into the closure.
                    let declared = if decl.name == "$" {
                        None // #1570: never invent a declaration at a placeholder use.
                    } else if decl.span.is_empty() {
                        self.captures.last().and_then(|captured| captured.get(&local.0).copied())
                    } else {
                        Some(decl.span)
                    };
                    let definition = match declared {
                        Some(span) => self.location(self.root, span),
                        None => None,
                    };
                    let ty = decl.ty.clone();
                    self.push_local(expr.span, hover, definition, &ty);
                }
            }
            ExprKind::Field(field)
            | ExprKind::PendingField(field)
            | ExprKind::OwnerField(field) => {
                if let Some(object) = object {
                    self.field(expr.span, object, *field);
                }
            }
            ExprKind::EnumCase { ty, case } => self.enum_case(expr.span, ty.0, *case),
            ExprKind::Unary { operand, .. } => self.expr(operand, body, object),
            ExprKind::Binary { left, right, .. } | ExprKind::Logical { left, right, .. } => {
                self.expr(left, body, object);
                self.expr(right, body, object);
            }
            ExprKind::Coerce { value, .. }
            | ExprKind::Cast { value, .. }
            | ExprKind::Panic(value)
            | ExprKind::Unpack(value)
        | ExprKind::RangeBound { range: value, .. }
            | ExprKind::Await(value)
            | ExprKind::Spawn(value) => self.expr(value, body, object),
            ExprKind::RatNew {
                numerator,
                denominator,
            } => {
                self.expr(numerator, body, object);
                self.expr(denominator, body, object);
            }
            ExprKind::If {
                condition,
                then_block,
                else_block,
            } => {
                self.expr(condition, body, object);
                self.block(then_block, body, object);
                if let Some(block) = else_block {
                    self.block(block, body, object);
                }
            }
            ExprKind::Match(found) => {
                self.expr(&found.subject, body, object);
                for arm in &found.arms {
                    for pat in &arm.pats {
                        self.pattern(pat, body, object);
                    }
                    // The guard's binding `let`s repeat the body's: only its condition.
                    if let Some(condition) = arm.condition() {
                        self.expr(condition, body, object);
                    }
                    self.block(&arm.body, body, object);
                }
                if let Some(block) = &found.else_block {
                    self.block(block, body, object);
                }
            }
            ExprKind::Loop(block) | ExprKind::Block(block) => self.block(block, body, object),
            ExprKind::For {
                source,
                body: block,
                ..
            } => {
                self.source(source, body, object);
                self.block(block, body, object);
            }
            ExprKind::Try(found) => {
                self.block(&found.body, body, object);
                for catch in &found.catches {
                    self.block(&catch.body, body, object);
                }
            }
            ExprKind::Call { callee, args, .. } => {
                self.callee(callee, expr.span, body, object);
                self.exprs(args, body, object);
            }
            ExprKind::Array(parts) => {
                for part in parts.iter().flat_map(thir::ArrayPart::exprs) {
                    self.expr(part, body, object);
                }
            }
            ExprKind::Map(entries) => {
                for part in entries.iter().flat_map(thir::MapEntry::exprs) {
                    self.expr(part, body, object);
                }
            }
            ExprKind::Range { start, end, .. } => {
                self.expr(start, body, object);
                self.expr(end, body, object);
            }
            ExprKind::Index {
                object: indexed,
                index,
                fallback,
            } => {
                self.expr(indexed, body, object);
                self.expr(index, body, object);
                if let Some(fallback) = fallback {
                    self.expr(fallback, body, object);
                }
            }
            ExprKind::Functional(functional) => {
                self.source(&functional.source, body, object);
                if let Some(initial) = &functional.initial {
                    self.expr(initial, body, object);
                }
                if let Some(found) = &functional.found {
                    self.expr(found, body, object);
                }
                self.block(&functional.body, body, object);
            }
            ExprKind::ArrayCast { parts, .. } => {
                for part in parts {
                    match part {
                        thir::CastPart::One(value) | thir::CastPart::Spread(value) => {
                            self.expr(value, body, object)
                        }
                    }
                }
            }
            ExprKind::Pack { items, spread } => {
                self.exprs(items, body, object);
                if let Some(spread) = spread {
                    self.expr(spread, body, object);
                }
            }
            ExprKind::Closure { body: inner, captures } => {
                let outer = self.captures.last();
                let spans: HashMap<usize, Span> = captures
                    .iter()
                    .filter_map(|(outer_local, inner_local)| {
                        let declared = body.locals[outer_local.0].span;
                        let span = if declared.is_empty() { outer.and_then(|map| map.get(&outer_local.0).copied())? } else { declared };
                        Some((inner_local.0, span))
                    })
                    .collect();
                self.captures.push(spans);
                self.body(inner, object);
                self.captures.pop();
            }
            ExprKind::BoundRoleAction {
                receiver,
                role,
                slot,
            } => {
                self.expr(receiver, body, object);
                self.role_member(receiver.span.end, expr.span.end, *role, *slot);
            }
            ExprKind::BoundAction {
                receiver,
                object: target,
                method,
            } => {
                self.expr(receiver, body, object);
                self.method_member(receiver.span.end, expr.span.end, *target, *method);
            }
            ExprKind::CallValue { callee, args } => {
                self.expr(callee, body, object);
                self.exprs(args, body, object);
            }
            ExprKind::StreamWrite { sink, source, .. } => {
                self.expr(sink, body, object);
                self.expr(source, body, object);
            }
            ExprKind::CapSelect { owner, .. } => self.expr(owner, body, object),
            ExprKind::CapRead { cap, object: target, index, field } => {
                self.expr(cap, body, object);
                let info = &self.registry.objects[target.0];
                let capability = &info.caps[*index];
                let (name, _, _) = &capability.fields[*field];
                let declaration = &capability.decl.fields[*field];
                let module = info.module;
                let signature = format!("{}::{}::{} is {}", info.name, capability.name, name, self.result_name(&expr.ty));
                let hover = self.hover(module, declaration.span, &signature);
                let definition = self.location(module, declaration.name.span);
                if let Some(at) = self.member_after(cap.span.end, expr.span.end, name) {
                    self.push_typed(at, hover, definition, expr.ty.as_ref());
                }
            },
        }
    }

    fn callee(&mut self, callee: &Callee, span: Span, body: &Body, object: Option<ObjectId>) {
        // #1586: synthetic calls have no written member token; `uses` navigates to the selected action.
        if let thir::BodyOwner::Method { object: owner, method } = body.owner
            && let Some(decl) = self.registry.objects[owner.0].methods[method].decl
            && decl.delegate.is_some() && span == decl.body.span
        {
            let target = match callee {
                Callee::Method { object, method, .. } => Some(self.method_info(*object, *method)),
                Callee::Role { role, slot, .. } => Some(self.role_method_info(*role, *slot)),
                _ => None,
            };
            if let Some((hover, definition)) = target {
                self.push_typed(Span { start: span.start, end: span.start + 4 }, hover, definition, None);
            }
        }
        match callee {
            Callee::Method {
                receiver,
                object: target,
                method,
            } => {
                self.expr(receiver, body, object);
                self.method_member(receiver.span.end, span.end, *target, *method);
            }
            Callee::Role {
                receiver,
                role,
                slot,
            } => {
                self.expr(receiver, body, object);
                self.role_member(receiver.span.end, span.end, *role, *slot);
            }
            Callee::Builtin { receiver, .. } => self.expr(receiver, body, object),
            Callee::Ctor {
                object: target,
                ctor,
                type_args,
                ..
            } => {
                let name = self.registry.objects[target.0].name.clone();
                if let Some(at) = self.name_before_paren(span, &name) {
                    let hover = self.ctor_hover(*target, *ctor);
                    let info = &self.registry.objects[target.0];
                    let module = info.module;
                    let target_span = if info.ctors[*ctor].span.is_empty() {
                        info.decl.map(|decl| decl.name.span)
                    } else {
                        Some(info.ctors[*ctor].span)
                    };
                    let definition = target_span.and_then(|span| self.location(module, span));
                    let ty = Ty::Object(*target, type_args.clone());
                    self.push_typed(at, hover, definition, Some(&ty));
                }
            }
            Callee::Native(native) => {
                let info = &self.registry.natives[*native];
                let (name, module, decl, result) = (
                    info.name.clone(),
                    info.module,
                    info.decl,
                    info.result.clone(),
                );
                if let Some(at) = self.name_before_paren(span, &name) {
                    let signature = format!(
                        "native {}{}{}",
                        if decl.is_async { "async " } else { "" },
                        name,
                        super::outline::signature_text(&decl.params, &decl.result)
                    );
                    let hover = self.hover(module, decl.span, &signature);
                    let definition = self.location(module, decl.name.span);
                    self.push_typed(at, hover, definition, result.as_ref());
                }
            }
            Callee::Test(_) => {}
        }
    }

    /// Имя `name` в вызове до первой `(`: `Name(`, `ns.Name(`.
    fn name_before_paren(&self, call: Span, name: &str) -> Option<Span> {
        let text = self.text().get(call.range())?;
        let head = &text[..text.find('(').unwrap_or(text.len())];
        let at = head.rfind(name)?;
        let start = call.start + at as u32;
        Some(Span::new(start, start + name.len() as u32))
    }

    /// Имя действия после receiver: `receiver . name`.
    fn member_after(&self, from: u32, to: u32, name: &str) -> Option<Span> {
        let text = self.text().get(from as usize..to as usize)?;
        let trimmed = text.trim_start();
        let rest = trimmed.strip_prefix("::").or_else(|| trimmed.strip_prefix('.'))?;
        let gap = text.len() - rest.len();
        let rest_trimmed = rest.trim_start();
        let start = from as usize + gap + (rest.len() - rest_trimmed.len());
        rest_trimmed
            .starts_with(name)
            .then(|| Span::new(start as u32, (start + name.len()) as u32))
    }

    fn method_member(&mut self, from: u32, to: u32, object: ObjectId, method: usize) {
        let info = &self.registry.objects[object.0];
        let name = info.methods[method].decl.map_or_else(|| info.methods[method].name.clone(), |decl| decl.name.text.clone());
        let Some(at) = self.member_after(from, to, &name) else {
            return;
        };
        let (hover, definition) = self.method_info(object, method);
        let result = self.registry.objects[object.0].methods[method]
            .result
            .clone();
        if self.registry.objects[object.0].methods[method].decl.is_some_and(|decl| decl.keyed.is_some()) {
            let tokens = lexer::lex(&self.text()[from as usize..to as usize]).tokens;
            if let Some(arrow) = tokens.iter().position(|token| token.kind == TokenKind::KeyArrow) {
                let key_tokens: Vec<_> = tokens[arrow + 1..].iter().take_while(|token| !matches!(token.kind, TokenKind::Comma | TokenKind::RightParen | TokenKind::Eof)).collect();
                if let (Some(first), Some(last)) = (key_tokens.first(), key_tokens.last()) {
                    let key_span = Span::new(from + first.span.start, from + last.span.end);
                    self.push_typed(key_span, hover.clone(), definition.clone(), None);
                }
            }
        }
        self.push_typed(at, hover, definition, result.as_ref());
    }

    fn method_info(&mut self, object: ObjectId, method: usize) -> (String, Option<Location>) {
        let info = &self.registry.objects[object.0];
        let found = &info.methods[method];
        let mut params = self.params(&found.params, found.variadic);
        if let Some(key) = found.decl.and_then(|decl| decl.keyed.as_deref()).and_then(|(_, key)| self.registry.action_key_in(info.module, key, self.root)) {
            params.insert(0, format!("=> {key}"));
        }
        // A successor's result is `Ty::Successor`, which prints its own `^` (#1117).
        let result = self.result_name(&found.result);
        let signature = format!(
            "{}{}{}.{}({}) is {result}",
            if found.hidden { "hidden " } else { "" },
            if found.is_async { "async " } else { "" },
            self.ty(&Ty::Object(
                object,
                info.params.iter().map(|param| Ty::Param(*param)).collect()
            )),
            found.decl.map_or(found.name.as_str(), |decl| decl.name.text.as_str()),
            params.join(", ")
        );
        let module = info.module;
        let decl = found.decl;
        let hover = decl.map(|decl| self.hover(module, decl.span, &signature))
            .unwrap_or_else(|| hover_text(&signature, ""));
        let definition = decl.and_then(|decl| self.location(module, decl.keyed.as_deref().map_or(decl.name.span, |(_, key)| key.span)));
        (hover, definition)
    }

    fn role_member(&mut self, from: u32, to: u32, role: RoleId, slot: usize) {
        let info = &self.registry.roles[role.0];
        let name = info.methods[slot].name.clone();
        let Some(at) = self.member_after(from, to, &name) else {
            return;
        };
        let (hover, definition) = self.role_method_info(role, slot);
        let result = self.registry.roles[role.0].methods[slot].result.clone();
        self.push_typed(at, hover, definition, result.as_ref());
    }

    fn role_method_info(&mut self, role: RoleId, slot: usize) -> (String, Option<Location>) {
        let info = &self.registry.roles[role.0];
        let found = &info.methods[slot];
        let params = self.params(&found.params, found.variadic);
        let signature = format!(
            "{}{}.{}({}) is {}",
            if found.is_async { "async " } else { "" },
            self.ty(&Ty::Role(
                role,
                info.params.iter().map(|param| Ty::Param(*param)).collect()
            )),
            found.name,
            params.join(", "),
            self.result_name(&found.result)
        );
        let module = info.module;
        let decl = info.decl.and_then(|decl| {
            decl.members.iter().filter_map(|member| match member {
                ast::RoleMember::Signature(signature) => Some(signature),
                _ => None,
            }).nth(slot)
        });
        let hover = decl.map(|decl| self.hover(module, decl.span, &signature))
            .unwrap_or_else(|| hover_text(&signature, ""));
        let definition = decl.and_then(|decl| self.location(module, decl.name.span));
        (hover, definition)
    }

    fn ctor_hover(&self, object: ObjectId, ctor: usize) -> String {
        let info = &self.registry.objects[object.0];
        let params: Vec<String> = match &info.ctors[ctor].shape {
            CtorShape::Full {
                params, variadic, ..
            } => self.params(params, *variadic),
            CtorShape::Shorthand { fields, .. } => fields
                .iter()
                .map(|field| {
                    let field = &info.fields[*field];
                    format!(":{} is {}", field.name, self.ty(&field.ty))
                })
                .collect(),
        };
        self.hover(info.module, info.ctors[ctor].span, &format!("{}({})", self.ty(&Ty::Object(object, Vec::new())), params.join(", ")))
    }

    fn field(&mut self, span: Span, object: ObjectId, field: usize) {
        let info = &self.registry.objects[object.0];
        let Some(found) = info.fields.get(field) else {
            return;
        };
        let signature = format!("has {} is {}", found.name, self.ty(&found.ty));
        let hover = hover_text(&signature, &format!("field of `{}`", self.ty(&Ty::Object(object, Vec::new()))));
        let (module, decl, ty) = (info.module, found.span, found.ty.clone());
        let definition = if decl.is_empty() {
            None
        } else {
            self.location(module, decl)
        };
        self.push_typed(span, hover, definition, Some(&ty));
    }

    fn enum_decl(&self, id: usize) -> Option<&'a ast::EnumDecl> {
        let info = &self.registry.enums[id];
        let module = self.registry.modules.get(info.module)?;
        module.program.items.iter().find_map(|item| match item {
            ast::Item::Enum(decl) if decl.name.text == info.name => Some(decl),
            _ => None,
        })
    }

    /// A pattern's cases (#1607): `Enum.case(…)` and `.case(…)` lead to the case, at any depth; values are
    /// ordinary expressions.
    fn pattern(&mut self, pat: &thir::Pat, body: &Body, object: Option<ObjectId>) {
        match &pat.kind {
            thir::PatKind::Value(value) => self.expr(value, body, object),
            thir::PatKind::Interval { lo, hi, .. } => {
                for bound in [lo, hi].into_iter().flatten() {
                    self.expr(bound, body, object);
                }
            }
            thir::PatKind::Case { id, case, fields, .. } => {
                // The case name ends the pattern's head, before its payload patterns.
                let text = self.text().get(pat.span.range()).unwrap_or("");
                let head = text.find('(').map_or(text, |at| &text[..at]).trim_end();
                self.enum_case(Span::new(pat.span.start, pat.span.start + head.len() as u32), id.0, *case);
                for field in fields {
                    self.pattern(field, body, object);
                }
            }
            thir::PatKind::Array { fields, .. } => { for field in fields { self.pattern(field, body, object); } }
            thir::PatKind::Wild | thir::PatKind::Bind(_) | thir::PatKind::Error => {}
        }
    }

    fn enum_case(&mut self, span: Span, id: usize, case: usize) {
        let info = &self.registry.enums[id];
        let (name, module) = (info.name.clone(), info.module);
        let case_name = info.cases[case].clone();
        let decl = self.enum_decl(id);
        // The case's own documentation, not the whole enum's (#1008).
        let doc = decl
            .and_then(|decl| decl.cases.get(case))
            .map(|case| self.doc(module, case.span))
            .unwrap_or_default();
        let definition = decl
            .and_then(|decl| decl.cases.get(case))
            .and_then(|case| self.location(module, case.span));
        // `Enum.case`: символ — имя варианта в конце выражения.
        let text = self.text().get(span.range()).unwrap_or("");
        let at = if text.ends_with(&case_name) {
            Span::new(span.end - case_name.len() as u32, span.end)
        } else {
            span
        };
        self.push_typed(
            at,
            hover_text(&format!("{name}.{case_name}"), &doc),
            definition,
            Some(&Ty::Enum(EnumId(id))),
        );
    }

    // ---- объявления корня ----

    /// Имена действий, полей и сигнатур ролей корня: наведение показывает
    /// сигнатуру и документацию там, где они объявлены.
    fn declarations(&mut self) {
        let objects: Vec<usize> = (0..self.registry.objects.len())
            .filter(|id| self.registry.objects[*id].module == self.root)
            .collect();
        for id in objects {
            let object = ObjectId(id);
            let info = &self.registry.objects[id];
            let methods: Vec<(usize, Span)> = info
                .methods
                .iter()
                .enumerate()
                .filter_map(|(index, method)| method.decl.map(|decl| (index, decl.name.span)))
                .collect();
            let fields: Vec<(usize, Span)> = info
                .fields
                .iter()
                .enumerate()
                .map(|(index, field)| (index, field.span))
                .collect();
            for (method, span) in methods {
                let (hover, definition) = self.method_info(object, method);
                self.push(span, hover, definition);
            }
            for (field, span) in fields {
                self.field(span, object, field);
            }
        }
        let roles: Vec<usize> = (0..self.registry.roles.len())
            .filter(|id| self.registry.roles[*id].module == self.root)
            .collect();
        for id in roles {
            let info = &self.registry.roles[id];
            let Some(decl) = info.decl else {
                continue;
            };
            for slot in 0..info.methods.len() {
                let span = decl.members.iter().filter_map(|member| match member {
                    ast::RoleMember::Signature(signature) => Some(signature.name.span),
                    _ => None,
                }).nth(slot);
                if let Some(span) = span {
                    let (hover, definition) = self.role_method_info(RoleId(id), slot);
                    self.push(span, hover, definition);
                }
            }
        }
    }

    // ---- имена типов по токенам ----

    fn tokens(&mut self) {
        let covered: HashSet<(u32, u32)> = self
            .symbols
            .iter()
            .map(|symbol| (symbol.span.start, symbol.span.end))
            .collect();
        let text = self.text();
        let lexed = lexer::lex(text);
        let imports: Vec<Span> = self.registry.modules[self.root]
            .program
            .imports
            .iter()
            .map(|import| import.span)
            .collect();
        let tokens = &lexed.tokens;
        for (index, token) in tokens.iter().enumerate() {
            if token.kind != TokenKind::Identifier {
                continue;
            }
            let span = token.span;
            if covered.contains(&(span.start, span.end)) {
                continue;
            }
            let name = &text[span.range()];
            let qualifier = (index >= 2
                && tokens[index - 1].kind == TokenKind::Dot
                && tokens[index - 2].kind == TokenKind::Identifier)
                .then(|| &text[tokens[index - 2].span.range()]);
            if let Some(found) = self.resolve_type(name, qualifier) {
                if let Some((hover, definition)) = self.type_info(found) {
                    self.push(span, hover, definition);
                }
            } else if imports
                .iter()
                .any(|import| import.start <= span.start && span.end <= import.end)
            {
                let native = self.registry.modules[self.root]
                    .scope
                    .natives
                    .get(name)
                    .copied();
                if let Some(native) = native {
                    let info = &self.registry.natives[native];
                    let (module, decl) = (info.module, info.decl);
                    let signature = format!(
                        "native {}{}",
                        info.name,
                        super::outline::signature_text(&decl.params, &decl.result)
                    );
                    let hover = self.hover(module, decl.span, &signature);
                    let definition = self.location(module, decl.name.span);
                    self.push(span, hover, definition);
                }
            }
        }
    }

    fn resolve_type(&self, name: &str, qualifier: Option<&str>) -> Option<TypeRef> {
        let module = &self.registry.modules[self.root];
        if let Some(alias) = qualifier
            && module.namespaces.contains_key(alias) {
                return self.registry.find_qualified(self.root, alias, name);
            }
        if !name.starts_with(|ch: char| ch.is_ascii_uppercase()) {
            return None;
        }
        module.scope.types.get(name).copied()
    }

    fn type_info(&mut self, found: TypeRef) -> Option<(String, Option<Location>)> {
        let (module, span, name) = match found {
            TypeRef::Object(id) => {
                let info = &self.registry.objects[id.0];
                let decl = info.decl?;
                (info.module, decl.span, decl.name.span)
            }
            TypeRef::Role(id) => {
                let info = &self.registry.roles[id.0];
                let decl = info.decl?;
                (info.module, decl.span, decl.name.span)
            }
            TypeRef::Enum(id) => {
                let info = &self.registry.enums[id.0];
                let decl = self.enum_decl(id.0)?;
                (info.module, decl.span, decl.name.span)
            }
            TypeRef::Handle(id) => {
                let info = &self.registry.handles[id.0];
                (info.module, info.span, info.span)
            }
        };
        let hover = self.docs.hover(module, span)?;
        let definition = self.location(module, name);
        Some((hover, definition))
    }

}
