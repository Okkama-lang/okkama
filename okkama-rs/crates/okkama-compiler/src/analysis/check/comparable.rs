//! Compositional static equality and finite declaration summaries (#1349).
use std::collections::BTreeMap;

use super::Checker;
use crate::analysis::{registry::CompareUse, ty::{ParamId, Ty}};
use crate::source::Span;

#[derive(Clone, Debug)]
pub(super) struct Refusal {
    leaf: Ty,
    path: Vec<String>,
    reason: &'static str,
}

#[derive(Clone, Default, Debug)]
struct Summary {
    refusal: Option<Refusal>,
    required: BTreeMap<ParamId, Vec<String>>,
}

impl Summary {
    /// Each fact enters the finite lattice only once. Keep its first witness;
    /// replacing paths on subsequent rounds could grow a recursive witness forever.
    fn merge(&mut self, other: Self) -> bool {
        let mut changed = false;
        if self.refusal.is_none() && other.refusal.is_some() {
            self.refusal = other.refusal;
            changed = true;
        }
        for (param, path) in other.required {
            if let std::collections::btree_map::Entry::Vacant(entry) = self.required.entry(param) {
                entry.insert(path);
                changed = true;
            }
        }
        changed
    }

    fn prepend(mut self, path: &[String]) -> Self {
        if let Some(refusal) = &mut self.refusal {
            refusal.path.splice(0..0, path.iter().cloned());
        }
        for required in self.required.values_mut() {
            required.splice(0..0, path.iter().cloned());
        }
        self
    }
}

/// Equality summaries of every declaration (#1349), cached on the registry.
#[derive(Debug)]
pub struct Summaries {
    objects: Vec<Summary>,
    enums: Vec<Summary>,
}

impl Checker<'_, '_> {
    /// Never expands declaration instances: only their finite written arguments.
    fn equality_summary(&self, ty: &Ty, summaries: &Summaries) -> Summary {
        match ty {
            Ty::Array(element) | Ty::Map(_, element) => {
                self.equality_summary(element, summaries).prepend(&[self.type_name(ty)])
            }
            Ty::Object(id, args) => {
                self.instantiate_summary(&summaries.objects[id.0], &self.reg.objects[id.0].params, args, summaries)
            }
            Ty::Variant(id, args) => {
                self.instantiate_summary(&summaries.enums[id.0], &self.reg.enums[id.0].params, args, summaries)
            }
            Ty::Param(param) => Summary {
                required: BTreeMap::from([(*param, Vec::new())]),
                ..Summary::default()
            },
            Ty::Any => self.equality_leaf(ty, "opaque"),
            Ty::Cap(..) => self.equality_leaf(ty, "a view"),
            Ty::Handle(_) => self.equality_leaf(ty, "an opaque handle"),
            // A consumer never gets an implementation's structural equality by receiving a role (#1348, #1352).
            Ty::Role(..) => self.equality_leaf(ty, "a role"),
            Ty::Test | Ty::Varargs(_) | Ty::Successor(_) | Ty::Void => self.equality_leaf(ty, "not comparable"),
            // Actions and futures compare identity, never their arguments/results.
            Ty::Int | Ty::Byte | Ty::Float | Ty::Rat | Ty::Bool | Ty::Char | Ty::Str
            | Ty::Enum(_) | Ty::Range | Ty::Action(_) | Ty::Future(_)
            | Ty::Never | Ty::Error => Summary::default(),
        }
    }

    fn equality_leaf(&self, ty: &Ty, reason: &'static str) -> Summary {
        Summary {
            refusal: Some(Refusal { leaf: ty.clone(), path: Vec::new(), reason }),
            ..Summary::default()
        }
    }

    fn instantiate_summary(&self, summary: &Summary, params: &[ParamId], args: &[Ty], summaries: &Summaries) -> Summary {
        let env: Vec<_> = params.iter().copied().zip(args.iter().cloned()).collect();
        let refusal = summary.refusal.clone().map(|mut refusal| {
            refusal.leaf = refusal.leaf.subst(&env);
            refusal
        });
        let mut result = Summary { refusal, ..Summary::default() };
        for (param, path) in &summary.required {
            if let Some(arg) = params.iter().position(|p| p == param).and_then(|index| args.get(index)) {
                result.merge(self.equality_summary(arg, summaries).prepend(path));
            }
        }
        result
    }

    fn declaration_summaries(&self) -> Summaries {
        let mut summaries = Summaries {
            objects: vec![Summary::default(); self.reg.objects.len()],
            enums: vec![Summary::default(); self.reg.enums.len()],
        };
        loop {
            let mut changed = false;
            for (id, decl) in self.reg.objects.iter().enumerate() {
                let mut found = Summary::default();
                for field in &decl.fields {
                    found.merge(self.equality_summary(&field.ty, &summaries)
                        .prepend(&[format!("{}.{}", decl.name, field.name)]));
                }
                changed |= summaries.objects[id].merge(found);
            }
            for (id, decl) in self.reg.enums.iter().enumerate() {
                let mut found = Summary::default();
                for (case, fields) in decl.payloads.iter().enumerate() {
                    for (name, ty) in fields {
                        found.merge(self.equality_summary(ty, &summaries)
                            .prepend(&[format!("{}.{}({name})", decl.name, decl.cases[case])]));
                    }
                }
                changed |= summaries.enums[id].merge(found);
            }
            if !changed {
                return summaries;
            }
        }
    }

    fn comparison_summary(&mut self, ty: &Ty) -> Summary {
        // One fixpoint per program, not per checked body: rebuilt only when declarations were added since.
        let stale = self.reg.comparability.as_ref().is_none_or(|summaries| {
            summaries.objects.len() != self.reg.objects.len() || summaries.enums.len() != self.reg.enums.len()
        });
        if stale {
            self.reg.comparability = Some(self.declaration_summaries());
        }
        self.reg.comparability.as_ref().map(|summaries| self.equality_summary(ty, summaries)).unwrap_or_default()
    }

    pub(super) fn comparable(&mut self, ty: &Ty) -> Result<(), Refusal> {
        match self.comparison_summary(ty).refusal {
            Some(refusal) => Err(refusal),
            None => Ok(()),
        }
    }

    /// Symbolic bodies record evidence; the concrete answer belongs to their instantiations.
    pub(super) fn comparable_at(&mut self, ty: &Ty, span: Span) -> Result<(), Refusal> {
        let summary = self.comparison_summary(ty);
        self.note_comparison(ty, span, &summary.required);
        summary.refusal.map_or(Ok(()), Err)
    }

    fn note_comparison(&mut self, ty: &Ty, span: Span, required: &BTreeMap<ParamId, Vec<String>>) {
        if required.is_empty() { return; }
        let action = self.object.map(|object| {
            let info = &self.reg.objects[object.0];
            let method = info.methods.iter().find(|method| method.decl.is_some_and(|decl| {
                decl.span.start <= span.start && span.end <= decl.span.end
            }));
            let fallback = match self.kind {
                super::Kind::Ctor => info.name.as_str(),
                super::Kind::Destroy => "destroy",
                super::Kind::CapField => "view field",
                _ => "default",
            };
            format!("{}.{}", self.type_name(&Ty::Object(object, Vec::new())), method.map_or(fallback, |method| method.decl.map_or(method.name.as_str(), |decl| decl.name.text.as_str())))
        }).unwrap_or_else(|| "a body".into());
        let text = format!("comparison of {}", self.type_name(ty));
        for (param, path) in required {
            if self.generics.iter().any(|(_, own)| own == param)
                && let Some(info) = self.reg.params.get_mut(param.0)
                && info.compared.is_none()
            {
                info.compared = Some(CompareUse {
                    module: self.module, span, action: action.clone(),
                    text: text.clone(), path: path.clone(),
                });
            }
        }
    }

    /// Like key arguments (#242), but structural summaries follow nested arguments too.
    /// Each parameter acquires one immutable witness, so recursive uses cannot grow it forever.
    pub(super) fn check_equality_arguments(&mut self) {
        let uses = std::mem::take(&mut self.reg.equality_uses);
        loop {
            let mut changed = false;
            for (_, ty, _) in &uses {
                let Some((params, args, _, _)) = self.equality_instance(ty) else { continue; };
                for (param, arg) in params.iter().zip(args) {
                    let Some(using) = self.reg.params[param.0].compared.clone() else { continue; };
                    for (inner, path) in self.comparison_summary(arg).required {
                        if let Some(info) = self.reg.params.get_mut(inner.0)
                            && info.compared.is_none()
                        {
                            let mut witness = using.clone();
                            witness.path.extend(path);
                            info.compared = Some(witness);
                            changed = true;
                        }
                    }
                }
            }
            if !changed { break; }
        }
        // One message per instance and module, at its first use in the source (#1463): an annotation and the
        // constructor that takes its type from it are one instance, and one error.
        let mut uses = uses;
        uses.sort_by_key(|(module, _, span)| (*module, span.start, span.end));
        let mut reported = std::collections::HashSet::new();
        for (module, ty, span) in uses {
            if !reported.insert((module, ty.clone())) { continue; }
            let Some((params, args, kind, name)) = self.equality_instance(&ty) else { continue; };
            for (param, arg) in params.iter().zip(args) {
                let Some(using) = self.reg.params[param.0].compared.clone() else { continue; };
                if let Err(mut refusal) = self.comparable(arg) {
                    refusal.path.splice(0..0, using.path.iter().cloned());
                    self.module = module;
                    self.reg.set_module(module);
                    let origin = &self.reg.modules[using.module];
                    let location = origin.source.map_or_else(
                        || origin.path.clone(),
                        |source| format!("{}:{}", source.name(), source.location(using.span.start)),
                    );
                    let message = format!(
                        "Generic parameter \"{}\" for {kind} \"{name}\" is compared ({}: {} at {}): {}",
                        self.reg.params[param.0].name,
                        using.action, using.text, location,
                        self.comparison_error(arg, &refusal)
                    );
                    self.reg.error(span, message);
                }
            }
        }
    }

    fn equality_instance<'t>(&self, ty: &'t Ty) -> Option<(Vec<ParamId>, &'t [Ty], &'static str, String)> {
        match ty {
            Ty::Object(id, args) => {
                let info = &self.reg.objects[id.0];
                Some((info.params.clone(), args, "object", info.name.clone()))
            }
            Ty::Variant(id, args) => {
                let info = &self.reg.enums[id.0];
                Some((info.params.clone(), args, "enum", info.name.clone()))
            }
            Ty::Role(id, args) => {
                let info = &self.reg.roles[id.0];
                Some((info.params.clone(), args, "role", info.name.clone()))
            }
            _ => None,
        }
    }

    /// Calling or taking a bound CAS action requires comparable payloads; a bound action can erase the receiver.
    pub(super) fn check_atomic_comparison(&mut self, object: crate::analysis::ty::ObjectId, args: &[Ty], name: &str, span: Span) {
        let info = &self.reg.objects[object.0];
        if name == "compare_and_replace" && info.name == "Atomic"
            && self.reg.modules[info.module].is_std("async/atomic")
            && let Some(ty) = args.first()
            && let Err(refusal) = self.comparable_at(ty, span)
        {
            self.error(span, format!("Atomic.compare_and_replace compares parameter \"T\": {}", self.comparison_error(ty, &refusal)));
        }
    }

    pub(super) fn comparison_error(&self, ty: &Ty, refusal: &Refusal) -> String {
        let mut path = refusal.path.clone();
        path.push(self.type_name(&refusal.leaf));
        let name = self.type_name(ty);
        format!("Cannot compare {name} and {name}: {} is {}", path.join(" → "), refusal.reason)
    }

    pub(super) fn require_comparable(&mut self, ty: &Ty, span: crate::source::Span) -> bool {
        match self.comparable_at(ty, span) {
            Ok(()) => true,
            Err(refusal) => {
                self.error(span, self.comparison_error(ty, &refusal));
                false
            }
        }
    }

    pub(super) fn comparable_case(&mut self, ty: &Ty, case: usize, span: Span) -> Result<(), Refusal> {
        let Ty::Variant(id, _) = ty else { return self.comparable_at(ty, span); };
        for (name, field) in self.payload_types(ty, case) {
            let path = format!("{}.{}({name})", self.reg.enums[id.0].name, self.reg.enums[id.0].cases[case]);
            let summary = self.comparison_summary(&field).prepend(&[path]);
            self.note_comparison(&field, span, &summary.required);
            if let Some(refusal) = summary.refusal { return Err(refusal); }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SourceFile, analysis::{SourceModule, registry::Registry}, syntax::{self, ParseOptions}};

    #[test]
    fn growing_comparability_summary_is_finite_without_registry_guard() {
        let source = SourceFile::new("grow.ok", "module app v1.0.0; enum Grow<T> = (end, more(child is Grow<T>), value(item is T)); main() is int { 0; }").unwrap();
        let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
        let mut reg = Registry::build(vec![SourceModule { path: "app".into(), program: &program, imports: vec![], source: Some(&source), replaces_std: false }]);
        assert!(reg.errors.is_empty(), "{:?}", reg.errors);
        let id = reg.enums.iter().position(|decl| decl.name == "Grow").unwrap();
        let param = reg.enums[id].params[0];
        // A synthetic graph bypasses the declaration refusal deliberately. The
        // comparability algorithm must terminate on its own, even with Grow<@T>.
        reg.enums[id].payloads[1][0].1 = Ty::Variant(crate::analysis::ty::EnumId(id), vec![Ty::array(Ty::Param(param))]);
        let mut checker = Checker::new(&mut reg, super::super::Kind::Entry, None, None);
        let instance = |ty| Ty::Variant(crate::analysis::ty::EnumId(id), vec![ty]);
        assert!(checker.comparable(&instance(Ty::Int)).is_ok());
        let refusal = checker.comparable(&instance(Ty::Any)).expect_err("parameter is required");
        assert!(checker.comparison_error(&instance(Ty::Any), &refusal).contains("Grow.value(item) → any"));
        // The same cached summary serves another specialization.
        assert!(checker.comparable(&instance(Ty::Str)).is_ok());
    }
}
