//! Static string keys select an ordinary object method before argument checking.
use super::{Checker, Expected, Kind, consts};
use crate::analysis::{registry::Registry, thir::{ConstValue, Constant, Expr}, ty::{ObjectId, Ty}};
use crate::{source::Span, syntax::ast};

pub(super) fn key_value(reg: &mut Registry<'_>, module: usize, key: &ast::Expr) -> Option<String> {
    if let ast::ExprKind::Literal(ast::Literal::String(value)) = &key.kind {
        return Some(value.value.clone());
    }
    if matches!(&key.kind, ast::ExprKind::Literal(_)) {
        reg.error(key.span, "A static action key must have type string");
        return None;
    }
    let id = match &key.kind {
        ast::ExprKind::Name(name) => reg.find_const(module, &name.text),
        ast::ExprKind::Get { object, name } => match &object.kind {
            ast::ExprKind::Name(space) => reg.find_qualified_const(module, &space.text, &name.text),
            _ => None,
        },
        _ => None,
    };
    if let Some(id) = id {
        if let Some(value) = consts::evaluate(reg, id) {
            if let ConstValue::Scalar(Constant::Str(value)) = value.value { return Some(value); }
            reg.error(key.span, "A static action key must have type string");
        }
    } else {
        reg.error(key.span, "A static action key requires a string literal or string const reference");
    }
    None
}

pub(super) fn check_keys(reg: &mut Registry<'_>, object: ObjectId) {
    let module = reg.objects[object.0].module;
    let declarations: Vec<_> = reg.objects[object.0].methods.iter().filter_map(|method| {
        let decl = method.decl?;
        let (_, key) = decl.keyed.as_deref()?;
        Some((decl.name.text.clone(), key))
    }).collect();
    let mut keys = std::collections::HashMap::new();
    for (name, key) in declarations {
        if let Some(value) = key_value(reg, module, key)
            && let Some(first) = keys.insert((name.clone(), value.clone()), key.span) {
                reg.error(key.span, format!("Family {name} declares duplicate key {value:?}"));
                reg.error(first, "The key is first declared here");
        }
    }
}

impl Checker<'_, '_> {
    pub(super) fn keyed_call(&mut self, callee: &ast::Expr, key: &ast::Expr, args: &[ast::Argument], span: Span) -> Expr {
        let ast::ExprKind::Get { object: receiver, name } = &callee.kind else {
            self.error(callee.span, "A keyed call requires an object receiver and action name");
            return Self::poisoned(span);
        };
        let on_self = matches!(receiver.kind, ast::ExprKind::SelfValue);
        if on_self && self.kind == Kind::Ctor {
            self.error(receiver.span, "Cannot call actions on self before construction completes");
            return Self::poisoned(span);
        }
        let target = self.value(receiver, Expected::Free);
        let Ty::Object(object, types) = Self::ty_of(&target).taken() else {
            self.error(receiver.span, "A keyed action requires a statically known object receiver");
            return Self::poisoned(span);
        };
        // A local or field cannot stand for a const, even when its value is known.
        let root = match &key.kind {
            ast::ExprKind::Name(name) => Some(name),
            ast::ExprKind::Get { object, .. } => match &object.kind { ast::ExprKind::Name(name) => Some(name), _ => None },
            _ => None,
        };
        if let Some(key_name) = root
            && (self.local(&key_name.text).is_some() || self.own_field(&key_name.text).is_some()) {
            self.error(key.span, "A static action key requires a string literal or string const reference");
            return Self::poisoned(span);
        }
        let Some(value) = key_value(self.reg, self.module, key) else { return Self::poisoned(span); };
        let info = &self.reg.objects[object.0];
        let module = info.module;
        let owner = info.name.clone();
        let methods: Vec<_> = info.methods.iter().filter_map(|method| {
            let decl = method.decl?;
            if decl.name.text != name.text { return None; }
            Some((method.name.clone(), &decl.keyed.as_deref()?.1))
        }).collect();
        let mut available = Vec::new();
        for (internal, declared) in methods {
            if let Some(candidate) = key_value(self.reg, module, declared) {
                if candidate == value {
                    let method = self.reg.objects[object.0].methods.iter().find(|method| method.name == internal).expect("registered variant");
                    let parameters = method.params.iter().map(|(name, ty)| format!("{name} is {}", self.type_name(ty))).collect::<Vec<_>>().join(", ");
                    let result = method.result.as_ref().map_or_else(|| "void".into(), |ty| self.type_name(ty));
                    let signature = format!("{owner}.{}(=> {value:?}{}{}) is {result}", name.text, if parameters.is_empty() { "" } else { ", " }, parameters);
                    let named = args.iter().filter(|arg| arg.name.is_some()).count();
                    if named != 0 && named != args.len() {
                        self.error(span, format!("A call cannot mix positional and named arguments; selected {signature}"));
                        return Self::poisoned(span);
                    }
                    let selected = ast::Name { text: internal, span: name.span };
                    let before = self.reg.errors.len();
                    let result = self.object_method(target, object, types, &selected, args, on_self, span);
                    for error in &mut self.reg.errors[before..] {
                        error.message.push_str(&format!("; selected {signature}"));
                    }
                    return result;
                }
                available.push(candidate);
            }
        }
        if let Some(family) = self.reg.objects[object.0].decl.and_then(|decl| decl.members.iter().find_map(|member| match member {
            ast::ObjectMember::Action(action) if action.name.text == name.text && action.family.is_some() => Some(action),
            _ => None,
        })) {
            let at = family.body.span.end.saturating_sub(1);
            let text = format!("\n        {value:?}() {{\n            // Add the variant parameters and implementation.\n            ...\n        }}\n    ");
            self.reg.key_actions.push((self.module, key.span, module, Span::new(at, at), text));
        }
        let hint = available.iter().min_by_key(|candidate| distance(candidate, &value))
            .filter(|candidate| distance(candidate, &value) <= 2)
            .map_or(String::new(), |candidate| format!(". Did you mean {candidate:?}?"));
        let message = format!("{owner}.{} has no key {value:?}{hint}", name.text);
        if let Some(candidate) = available.iter().min_by_key(|candidate| distance(candidate, &value)).filter(|candidate| distance(candidate, &value) <= 2) {
            self.reg.error_fixed(key.span, message, key.span, format!("{candidate:?}"));
        } else { self.error(key.span, message); }
        Self::poisoned(span)
    }
}

fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<_> = (0..=b.chars().count()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0]; row[0] = i + 1;
        for (j, y) in b.chars().enumerate() {
            let previous = row[j + 1];
            row[j + 1] = (diagonal + usize::from(x != y)).min(row[j] + 1).min(previous + 1);
            diagonal = previous;
        }
    }
    *row.last().unwrap()
}
