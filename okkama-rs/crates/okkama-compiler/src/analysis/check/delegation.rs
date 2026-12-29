//! Explicit delegation signature checks and ordinary call expansion (#1586).

use super::Checker;
use crate::analysis::ty::Ty;
use crate::syntax::ast::{self, Expr, ExprKind};

struct Signature {
    params: Vec<(Option<String>, Ty)>,
    result: Option<Ty>,
    is_async: bool,
    variadic: bool,
}

impl Signature {
    // #1586: builtin actions have positional types but no parameter labels.
    fn matches(&self, expected: &Self) -> bool {
        self.result == expected.result
            && self.is_async == expected.is_async
            && self.variadic == expected.variadic
            && self.params.len() == expected.params.len()
            && self.params.iter().zip(&expected.params).all(|((name, ty), (expected_name, expected_ty))| {
                ty == expected_ty && name.as_ref().is_none_or(|name| Some(name) == expected_name.as_ref())
            })
    }
}

impl Checker<'_, '_> {
    fn delegation_signature(&self, name: &str, signature: &Signature) -> String {
        let params = signature.params.iter().enumerate().map(|(i, (name, ty))| {
            let tail = signature.variadic && i + 1 == signature.params.len();
            let spread = if tail { "..." } else { "" };
            let ty = match ty {
                Ty::Array(element) if tail => element.as_ref(),
                ty => ty,
            };
            let label = name.as_ref().map_or_else(String::new, |name| format!("{name} is "));
            format!("{label}{spread}{}", self.type_name(ty))
        }).collect::<Vec<_>>().join(", ");
        let result = signature.result.as_ref()
            .map_or_else(|| "void".to_string(), |ty| self.type_name(ty));
        let asynchronous = if signature.is_async { "async " } else { "" };
        format!("{asynchronous}{name}({params}) is {result}")
    }

    pub(super) fn delegation(
        &mut self,
        decl: &ast::ActionDecl,
        params: &[(String, Ty)],
        successor: bool,
    ) -> ast::Block {
        let field = decl.delegate.as_ref().expect("delegation");
        let empty = || ast::Block { stmts: Vec::new(), span: decl.body.span };
        if successor {
            self.error(decl.result.span(), "Successor actions cannot delegate. Write an explicit body.");
            return empty();
        }
        let object = self.object.expect("object action");
        let info = &self.reg.objects[object.0];
        let Some(receiver) = info.fields.iter().find(|f| f.name == field.text) else {
            self.error(field.span, format!(
                "Delegation requires a direct field of object \"{}\"; field \"{}\" was not found. Write an explicit body for another receiver.",
                info.name, field.text,
            ));
            return empty();
        };
        let ty = receiver.ty.clone();
        let resolved = if let Ty::Param(id) = &ty {
            self.reg.params[id.0].bound.clone().unwrap_or(ty.clone())
        } else {
            ty.clone()
        };
        // #1586: substitute the declared field type, never its runtime implementation.
        let candidates: Vec<(Signature, bool)> = match &resolved {
            Ty::Object(id, args) => {
                let info = &self.reg.objects[id.0];
                let env: Vec<_> = info.params.iter().copied().zip(args.iter().cloned()).collect();
                info.methods_named(&decl.name.text).iter().map(|index| &info.methods[*index])
                    .map(|m| (Signature {
                        params: m.params.iter().map(|(n, t)| (Some(n.clone()), t.subst(&env))).collect(),
                        result: Ty::subst_result(m.result.as_ref(), &env),
                        is_async: m.is_async,
                        variadic: m.variadic,
                    }, m.hidden)).collect()
            }
            Ty::Role(id, args) => {
                let info = &self.reg.roles[id.0];
                let env: Vec<_> = info.params.iter().copied().zip(args.iter().cloned()).collect();
                info.methods.iter().filter(|m| m.name == decl.name.text)
                    .map(|m| (Signature {
                        params: m.params.iter().map(|(n, t)| (Some(n.clone()), t.subst(&env))).collect(),
                        result: Ty::subst_result(m.result.as_ref(), &env),
                        is_async: m.is_async,
                        variadic: m.variadic,
                    }, false)).collect()
            }
            _ => self.builtin_delegation_signature(&resolved, &decl.name.text)
                .map(|(types, result)| vec![(Signature {
                    params: types.into_iter().map(|ty| (None, ty)).collect(),
                    result,
                    is_async: false,
                    variadic: false,
                }, false)])
                .unwrap_or_default(),
        };
        let expected = Signature {
            params: params.iter().map(|(name, ty)| (Some(name.clone()), ty.clone())).collect(),
            result: self.result.clone(),
            is_async: decl.is_async,
            variadic: decl.params.last().is_some_and(|p| p.variadic),
        };
        let exact: Vec<_> = candidates.iter().filter(|(signature, _)| signature.matches(&expected)).collect();
        if exact.len() != 1 || exact[0].1 {
            let message = if exact.len() > 1 {
                format!(
                    "Delegation of \"{}\" is ambiguous on {}. Write an explicit body.",
                    decl.name.text, self.type_name(&ty),
                )
            } else if exact.first().is_some_and(|m| m.1) {
                format!(
                    "Delegation target \"{}\" on {} is hidden; expected a public action. Write an explicit body.",
                    decl.name.text, self.type_name(&ty),
                )
            } else {
                let expected = self.delegation_signature(&decl.name.text, &expected);
                let actual = candidates.iter()
                    .map(|(signature, _)| self.delegation_signature(&decl.name.text, signature))
                    .collect::<Vec<_>>().join("; ");
                format!(
                    "Delegation signature mismatch on {}: expected {expected}; actual {}. Write an explicit body for adaptation.",
                    self.type_name(&ty), if actual.is_empty() { "no action with this name" } else { &actual },
                )
            };
            self.error(if decl.delegation_group.is_some() { decl.name.span } else { decl.body.span }, message);
            return empty();
        }
        // #1586: explicit self prevents a parameter from shadowing the field.
        let receiver = Expr {
            kind: ExprKind::Get {
                object: Box::new(Expr { kind: ExprKind::SelfValue, span: field.span }),
                name: field.clone(),
            },
            span: field.span,
        };
        let callee = Expr {
            kind: ExprKind::Get { object: Box::new(receiver), name: decl.name.clone() },
            span: decl.body.span,
        };
        let args = decl.params.iter().map(|param| {
            let mut value = Expr { kind: ExprKind::Name(param.name.clone()), span: param.name.span };
            if param.variadic {
                value = Expr {
                    kind: ExprKind::Unpack { operand: Box::new(value) },
                    span: param.name.span,
                };
            }
            ast::Argument { name: None, value, span: param.name.span, shorthand: false }
        }).collect();
        let mut value = Expr {
            kind: ExprKind::Call { key: None, callee: Box::new(callee), args },
            span: decl.body.span,
        };
        if decl.is_async {
            value = Expr {
                kind: ExprKind::Await { value: Box::new(value) },
                span: decl.body.span,
            };
        }
        ast::Block {
            stmts: vec![ast::Stmt {
                kind: ast::StmtKind::Expr { expr: value, condition: None },
                span: decl.body.span,
            }],
            span: decl.body.span,
        }
    }
}
