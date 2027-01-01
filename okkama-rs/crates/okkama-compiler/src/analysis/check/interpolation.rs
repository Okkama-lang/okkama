//! Resolve substitutions in the surrounding scope, using the same conversions as a
//! variadic string argument. The string operations below need no implicit imports.
use super::Checker;
use super::expected::Expected;
use crate::analysis::thir::{Builtin, Callee, Constant, Expr, ExprKind};
use crate::analysis::ty::Ty;
use crate::source::Span;
use crate::syntax::ast;
use okkama_runtime_core::interpolation::{Kind, parse};

impl Checker<'_, '_> {
    pub(super) fn interpolation(&mut self, args: &[ast::Argument], span: Span) -> Expr {
        // The parser always supplies an initial literal and then triples of
        // expression, specification and following literal (possibly empty).
        let Some((head, rest)) = args.split_first() else { return Self::poisoned(span) };
        let mut parts = vec![self.value(&head.value, Expected::Free)];
        for slot in rest.as_chunks::<3>().0 {
            let value = self.value(&slot[0].value, Expected::Free);
            let ast::ExprKind::Literal(ast::Literal::String(spec)) = &slot[1].value.kind else {
                return Self::poisoned(span);
            };
            parts.push(self.substitution(value, &spec.value, slot[1].span));
            parts.push(self.value(&slot[2].value, Expected::Free));
        }
        // Keep the expression tree shallow even for a generated report with
        // many fields. Each subtree is evaluated left to right, including calls
        // to user code and their failure edges.
        let len = parts.len();
        let mut result = self.join_text(&mut parts.into_iter(), len);
        result.span = span;
        result
    }

    fn join_text(&mut self, parts: &mut impl Iterator<Item = Expr>, len: usize) -> Expr {
        if len == 1 {
            return parts.next().expect("one interpolation part");
        }
        let left = self.join_text(parts, len / 2);
        let right = self.join_text(parts, len - len / 2);
        let span = left.span.to(right.span);
        self.binary_values(ast::BinaryOp::Add, left, right, span)
    }

    fn substitution(&mut self, value: Expr, spec: &str, site: Span) -> Expr {
        let span = value.span;
        let ty = Self::ty_of(&value).taken();
        if ty.is_error() || value.diverges {
            return value;
        }
        let text = if ty == Ty::Str {
            value
        } else if self.textual(&ty) {
            self.text_of(value, span)
        } else {
            self.error(span, format!("Cannot interpolate {}: expected a string or a value with string() is string", self.type_name(&ty)));
            return Self::poisoned(span);
        };
        if spec.is_empty() {
            return text;
        }
        let (kind, tag) = match &ty {
            Ty::Int => (Kind::Int, 'i'),
            Ty::Float => (Kind::Float, 'f'),
            Ty::Rat => (Kind::Rat, 'r'),
            Ty::Object(id, _) if self.reg.objects[id.0].name == "Decimal"
                && self.reg.modules[self.reg.objects[id.0].module].is_std("math/decimal") => (Kind::Decimal, 'd'),
            _ => (Kind::Text, 's'),
        };
        match parse(spec) {
            Err(reason) => self.error(site, format!("Invalid format specification {spec:?}: {reason}")),
            Ok(parsed) if !parsed.accepts(kind) => {
                self.error(site, format!("Format specification {spec:?} does not accept {}", self.type_name(&ty)));
            }
            Ok(_) => {
                let descriptor = ExprKind::Constant(Constant::Str(format!("{tag}{spec}")));
                return Self::typed(ExprKind::Call {
                    callee: Callee::Builtin { receiver: Box::new(text), op: Builtin::StrFormat },
                    args: vec![Self::typed(descriptor, Ty::Str, site)],
                    order: None, defaulted: Box::default(),
                }, Ty::Str, span.to(site));
            }
        }
        Self::poisoned(span)
    }
}
