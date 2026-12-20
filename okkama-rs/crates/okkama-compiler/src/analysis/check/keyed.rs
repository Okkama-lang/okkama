//! Typed static selectors choose a direct object method before argument checking.
use std::collections::HashMap;
use super::{Checker, Expected, Kind, consts};
use crate::analysis::{registry::{Registry, TypeRef, ConstState, ConstResult}, thir::{ConstValue, Constant, Expr, ExprKind}, ty::{EnumId, ObjectId, Ty}};
use crate::{source::Span, syntax::ast};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Key { Scalar(Constant), Enum(EnumId, usize) }
impl Key {
    pub(crate) fn from_value(value: &ConstValue, ty: &Ty, reg: &Registry<'_>) -> Option<Self> {
        match (value, ty) {
            (ConstValue::Scalar(value), ty) if matches!((value, ty),
                (Constant::Str(_), Ty::Str) | (Constant::Int(_), Ty::Int) |
                (Constant::Char(_), Ty::Char) | (Constant::Bool(_), Ty::Bool)) => Some(Self::Scalar(value.clone())),
            (ConstValue::Enum(id, case), Ty::Enum(_)) if !reg.enums[id.0].variant => Some(Self::Enum(*id, *case)),
            _ => None,
        }
    }
    pub(super) fn expression(&self) -> ExprKind {
        match self { Self::Scalar(value) => ExprKind::Constant(value.clone()), Self::Enum(ty, case) => ExprKind::EnumCase { ty: *ty, case: *case } }
    }
    fn source(&self, reg: &Registry<'_>) -> String {
        self.source_in(reg, reg.current_module())
    }
    pub(crate) fn source_in(&self, reg: &Registry<'_>, module: usize) -> String {
        self.accessible_source_in(reg, module).unwrap_or_else(|| match self {
            Self::Enum(id, case) => format!("{}.{}", reg.enums[id.0].name, reg.enums[id.0].cases[*case]),
            _ => unreachable!("scalar keys always have source"),
        })
    }
    pub(crate) fn accessible_source_in(&self, reg: &Registry<'_>, module: usize) -> Option<String> {
        self.accessible_source_where(reg, module, &|_| true)
    }
    pub(crate) fn accessible_source_where(&self, reg: &Registry<'_>, module: usize, visible: &impl Fn(&str) -> bool) -> Option<String> {
        Some(match self {
            Self::Scalar(Constant::Str(v)) => quoted(v, '"'),
            Self::Scalar(Constant::Char(v)) => quoted(&v.to_string(), '\''),
            Self::Scalar(Constant::Int(v)) => v.clone(),
            Self::Scalar(Constant::Bool(v)) => v.to_string(),
            Self::Enum(id, case) => {
                let info = &reg.enums[id.0];
                let scope = &reg.modules[module];
                if let Some(name) = scope.scope.types.iter().filter(|(name, ty)| visible(name) && **ty == TypeRef::Enum(*id)).map(|(name, _)| name).min() {
                    return Some(format!("{name}.{}", info.cases[*case]));
                }
                if let Some(alias) = scope.namespaces.iter().filter(|(alias, namespace)| visible(alias) && namespace.modules.contains(&info.module)
                    && namespace.only.as_ref().is_none_or(|only| only.contains(&info.name))
                    && !reg.modules[info.module].hidden.contains(&info.name)).map(|(alias, _)| alias).min() {
                    return Some(format!("{alias}.{}.{}", info.name, info.cases[*case]));
                }
                if let Some(name) = scope.scope.consts.iter().filter(|(name, index)| visible(name) && matches!(reg.const_state.get(**index), Some(ConstState::Done(Some(ConstResult { value: ConstValue::Enum(found, variant), .. }))) if found == id && variant == case)).map(|(name, _)| name).min() {
                    return Some(name.clone());
                }
                let mut const_names = Vec::new();
                for (alias, namespace) in &scope.namespaces {
                    if !visible(alias) { continue; }
                    for owner in &namespace.modules {
                        for (name, index) in &reg.modules[*owner].own.consts {
                            if namespace.only.as_ref().is_none_or(|only| only.contains(name))
                                && !reg.modules[*owner].hidden.contains(name)
                                && matches!(reg.const_state.get(*index), Some(ConstState::Done(Some(ConstResult { value: ConstValue::Enum(found, variant), .. }))) if found == id && variant == case) {
                                const_names.push(format!("{alias}.{name}"));
                            }
                        }
                    }
                }
                return const_names.into_iter().min();
            },
            _ => unreachable!("validated key"),
        })
    }
}
/// Source edits must use Okkama escapes, including NUL (Rust's `\0` is not one).
fn quoted(value: &str, quote: char) -> String {
    let mut out = String::from(quote);
    for ch in value.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\\' => out.push_str("\\\\"),
            ch if ch == quote => { out.push('\\'); out.push(ch); }
            ch if ch.is_control() => out.push_str(&format!("\\u{{{:x}}}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push(quote);
    out
}
#[derive(Clone, Debug)]
pub(crate) struct Family {
    ty: Ty,
    result: Option<Ty>,
    variants: HashMap<Key, (usize, Span)>,
}
pub(super) fn key_value(reg: &mut Registry<'_>, module: usize, key: &ast::Expr) -> Option<(Ty, Key)> {
    fn path(expr: &ast::Expr) -> bool {
        match &expr.kind {
            ast::ExprKind::Name(_) => true,
            ast::ExprKind::Get { object, .. } => path(object),
            _ => false,
        }
    }
    let allowed = match &key.kind {
        ast::ExprKind::Literal(_) => true,
        ast::ExprKind::Name(_) | ast::ExprKind::Get { .. } => path(key),
        ast::ExprKind::Unary { op: ast::UnaryOp::Negate, operand, .. } => matches!(operand.kind, ast::ExprKind::Literal(ast::Literal::Int(_))),
        _ => false,
    };
    // A dotted selector is resolved by the ordinary checker, but may only
    // yield an enum case or an imported constant, never a computed field.
    if !allowed {
        reg.error(key.span, "A static action key requires a literal, qualified enum variant or const reference");
        return None;
    }
    let previous = reg.current_module();
    reg.set_module(module);
    let mut checker = Checker::new(reg, Kind::Const, None, None);
    checker.module = module;
    let expr = checker.value(key, Expected::Free);
    let ty = Checker::ty_of(&expr).taken();
    let value = consts::action_selector(checker.reg, &expr);
    checker.reg.set_module(previous);
    if ty.is_error() { return None; }
    let result = value.as_ref().and_then(|value| Key::from_value(value, &ty, checker.reg));
    if let Some(value) = result {
        checker.reg.key_values.insert((module, key.span), (ty.clone(), value.clone()));
        Some((ty, value))
    } else {
        checker.reg.error(key.span, "A static action key requires string, int, char, bool or a payload-free enum literal or const reference");
        None
    }
}

pub(super) fn check_keys(reg: &mut Registry<'_>, object: ObjectId) {
    if !reg.keyed_objects.insert(object) { return; }
    let module = reg.objects[object.0].module;
    let declarations: Vec<_> = reg.objects[object.0].methods.iter().enumerate().filter_map(|(index, method)| {
        let decl = method.decl?;
        Some((index, decl.name.text.clone(), &decl.keyed.as_deref()?.1, method.result.clone(), decl.result.span()))
    }).collect();
    let previous = reg.current_module(); reg.set_module(module);
    for (index, name, key, result, result_span) in declarations {
        let Some((ty, value)) = key_value(reg, module, key) else { continue; };
        let method = &reg.objects[object.0].methods[index];
        if !method.hidden && !reg.modules[module].hidden.contains(&reg.objects[object.0].name)
            && let Some(hidden) = reg.hidden_in(&ty) {
            reg.error(key.span, format!("Public action {name} exposes hidden type \"{hidden}\""));
        }
        let family = reg.keyed_families.entry((object, name.clone())).or_insert_with(|| Family { ty: ty.clone(), result: result.clone(), variants: HashMap::new() });
        let wrong_type = family.ty != ty;
        let wrong_result = family.result != result;
        let duplicate = family.variants.insert(value.clone(), (index, key.span));
        if wrong_type { reg.error(key.span, format!("Family {name} has inconsistent key type: expected {}, got {}", reg.type_name(&reg.keyed_families[&(object, name.clone())].ty), reg.type_name(&ty))); }
        if wrong_result { reg.error(result_span, format!("Family {name} has inconsistent result type")); }
        if let Some((_, first)) = duplicate {
            let source = value.source(reg);
            reg.error(key.span, format!("Family {name} declares duplicate key {source}"));
            reg.error(first, "The key is first declared here");
        }
    }
    reg.set_module(previous);
}

impl Checker<'_, '_> {
    pub(super) fn keyed_call(&mut self, callee: &ast::Expr, key: &ast::Expr, args: &[ast::Argument], span: Span) -> Expr {
        let ast::ExprKind::Get { object: receiver, name } = &callee.kind else {
            self.error(callee.span, "A keyed call requires an object receiver and action name");
            return Self::poisoned(span);
        };
        let on_self = matches!(super::stmt::strip_grouping(receiver).kind, ast::ExprKind::SelfValue);
        if on_self && self.kind == Kind::Ctor {
            self.error(receiver.span, "Cannot call actions on self before construction completes");
            return Self::poisoned(span);
        }
        let target = self.value(receiver, Expected::Free);
        let Ty::Object(object, types) = Self::ty_of(&target).taken() else {
            self.error(receiver.span, "A keyed action requires a statically known object receiver");
            return Self::poisoned(span);
        };
        if let ast::ExprKind::Name(name) = &key.kind
            && let Some((ty, value)) = self.constant_binding(&name.text) {
            self.reg.key_values.insert((self.module, key.span), (ty, value));
        }
        fn root_name(expr: &ast::Expr) -> Option<&ast::Name> {
            match &expr.kind {
                ast::ExprKind::Name(name) => Some(name),
                ast::ExprKind::Get { object, .. } => root_name(object),
                _ => None,
            }
        }
        let root = root_name(key);
        if let Some(key_name) = root
            && !(matches!(key.kind, ast::ExprKind::Name(_)) && self.constant_binding(&key_name.text).is_some())
            && (self.has_local(&key_name.text) || ((matches!(self.kind, Kind::Method | Kind::Successor | Kind::Destroy | Kind::CapField) || (self.kind == Kind::Closure && self.self_ty.is_some())) && self.own_field(&key_name.text).is_some())) {
            self.error(key.span, "A static action key requires a literal, qualified enum variant or const reference");
            return Self::poisoned(span);
        }
        let Some((ty, value)) = self.reg.key_values.get(&(self.module, key.span)).cloned().or_else(|| key_value(self.reg, self.module, key)) else { return Self::poisoned(span); };
        let owner = self.reg.objects[object.0].name.clone();
        let module = self.reg.objects[object.0].module;
        let Some(family) = self.reg.keyed_families.get(&(object, name.text.clone())) else {
            self.error(name.span, format!("{owner}.{} has no keyed action family", name.text));
            return Self::poisoned(span);
        };
        if family.ty != ty {
            self.error(key.span, format!("Family {owner}.{} has incompatible key type: expected {}, got {}", name.text, self.type_name(&family.ty), self.type_name(&ty)));
            return Self::poisoned(span);
        }
        if let Some((index, _)) = family.variants.get(&value) {
            self.reg.selected_key_calls.push((self.module, name.span, key.span, object, *index));
            let method = &self.reg.objects[object.0].methods[*index];
            let parameters = method.params.iter().enumerate().map(|(i, (name, ty))| {
                let ty = if method.variadic && i + 1 == method.params.len() { match ty { Ty::Array(inner) => format!("...{}", self.type_name(inner)), _ => self.type_name(ty) } } else { self.type_name(ty) };
                format!("{name} is {ty}")
            }).collect::<Vec<_>>().join(", ");
            let result = method.result.as_ref().map_or_else(|| "void".into(), |ty| self.type_name(ty));
            let signature = format!("{owner}.{}(=> {}{}{}) is {result}", name.text, value.source(self.reg), if parameters.is_empty() { "" } else { ", " }, parameters);
            let named = args.iter().filter(|arg| arg.name.is_some()).count();
            if named != 0 && named != args.len() {
                let arg = args.iter().find(|arg| arg.name.is_some() != args[0].name.is_some()).unwrap();
                let at = arg.name.as_ref().map_or(arg.value.span, |name| name.span);
                self.error(at, format!("A call cannot mix positional and named arguments; selected {signature}"));
                return Self::poisoned(span);
            }
            let selected = ast::Name { text: method.name.clone(), span: name.span };
            let before = self.reg.errors.len();
            let result = self.object_method(target, object, types, &selected, args, on_self, span);
            for error in &mut self.reg.errors[before..] { if !error.message.contains("; selected ") { error.message.push_str(&format!("; selected {signature}")); } }
            return result;
        }
        let mut available: Vec<_> = family.variants.iter().filter(|(_, (index, _))| !self.reg.objects[object.0].methods[*index].hidden || (on_self && self.object == Some(object))).filter_map(|(key, _)| key.accessible_source_where(self.reg, self.module, &|name| !self.has_local(name) && !((matches!(self.kind, Kind::Method | Kind::Successor | Kind::Destroy | Kind::CapField) || (self.kind == Kind::Closure && self.self_ty.is_some())) && self.own_field(name).is_some()))).collect(); available.sort();
        let source = value.source(self.reg);
        if let Some(decl) = self.reg.objects[object.0].decl {
            let at = decl.span.end.saturating_sub(1);
            let result = family.variants.values().next().and_then(|(index, _)| {
                let action = self.reg.objects[object.0].methods[*index].decl?;
                Some(self.reg.modules[module].source?.slice(action.result.span()).to_string())
            }).unwrap_or_else(|| family.result.as_ref().map_or_else(|| "void".into(), |ty| self.reg.type_name_in(module, ty)));
            let source = value.source_in(self.reg, module);
            let text = format!("\n    {}(=> {source}) is {result} {{\n        // Add parameters and implementation.\n        ...\n    }}\n", name.text);
            self.reg.key_actions.push((self.module, key.span, module, Span::new(at, at), text));
        }
        let candidate = available.iter().min_by_key(|candidate| distance(candidate, &source)).filter(|candidate| distance(candidate, &source) <= 2);
        let hint = candidate.map_or(String::new(), |candidate| format!(". Did you mean {candidate}?"));
        let message = format!("{owner}.{} has no key {source}{hint}", name.text);
        if let Some(candidate) = candidate { self.reg.error_fixed(key.span, message, key.span, candidate.clone()); }
        else { self.error(key.span, message); }
        Self::poisoned(span)
    }
}
fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<_> = (0..=b.chars().count()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0]; row[0] = i + 1;
        for (j, y) in b.chars().enumerate() {
            let previous = row[j + 1]; row[j + 1] = (diagonal + usize::from(x != y)).min(row[j] + 1).min(previous + 1); diagonal = previous;
        }
    }
    *row.last().unwrap()
}

#[cfg(test)]
mod tests {
    use super::quoted;
    use crate::syntax::{lexer, token::TokenValue};

    #[test]
    fn key_source_edits_round_trip_controls_quotes_and_unicode() {
        for ch in ['\0', '\u{8}', '\n', '\r', '\t', '\\', '\'', '"', 'Ж'] {
            let source = quoted(&ch.to_string(), '\'');
            let lexed = lexer::lex(&source);
            assert!(lexed.diagnostics.is_empty(), "{source}: {:?}", lexed.diagnostics);
            assert_eq!(lexed.tokens[0].value, Some(TokenValue::Char(ch)));
            let source = quoted(&ch.to_string(), '"');
            let lexed = lexer::lex(&source);
            assert!(lexed.diagnostics.is_empty(), "{source}: {:?}", lexed.diagnostics);
            assert!(matches!(&lexed.tokens[0].value, Some(TokenValue::Str(value)) if value.value == ch.to_string()));
        }
    }
}
