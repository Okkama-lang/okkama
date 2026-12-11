//! Compositional static equality and finite declaration summaries (#1349).
use std::collections::BTreeMap;

use super::Checker;
use crate::analysis::ty::{ParamId, Ty};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RolePolicy {
    Allowed,
    Refused,
}

// #1352 changes this one policy after the role migration.
const ROLE_POLICY: RolePolicy = RolePolicy::Allowed;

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
            Ty::Cap(..) => self.equality_leaf(ty, "a cap"),
            Ty::Handle(_) => self.equality_leaf(ty, "an opaque handle"),
            Ty::Role(..) if ROLE_POLICY == RolePolicy::Refused => self.equality_leaf(ty, "a role"),
            Ty::Test | Ty::Varargs(_) | Ty::Successor(_) | Ty::Void => self.equality_leaf(ty, "not comparable"),
            // Actions and futures compare identity, never their arguments/results.
            Ty::Int | Ty::Byte | Ty::Float | Ty::Rat | Ty::Bool | Ty::Char | Ty::Str
            | Ty::Enum(_) | Ty::Role(..) | Ty::Range | Ty::Action(_) | Ty::Future(_)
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

    pub(super) fn comparable(&mut self, ty: &Ty) -> Result<(), Refusal> {
        // One fixpoint per program, not per checked body: rebuilt only when declarations were added since.
        let stale = self.reg.comparability.as_ref().is_none_or(|summaries| {
            summaries.objects.len() != self.reg.objects.len() || summaries.enums.len() != self.reg.enums.len()
        });
        if stale {
            self.reg.comparability = Some(self.declaration_summaries());
        }
        match self.equality_summary(ty, self.reg.comparability.as_ref().expect("initialized summaries")).refusal {
            Some(refusal) => Err(refusal),
            None => Ok(()), // Param obligations belong to #1350.
        }
    }

    pub(super) fn comparison_error(&self, ty: &Ty, refusal: &Refusal) -> String {
        let mut path = refusal.path.clone();
        path.push(self.type_name(&refusal.leaf));
        let name = self.type_name(ty);
        format!("Cannot compare {name} and {name}: {} is {}", path.join(" → "), refusal.reason)
    }

    pub(super) fn require_comparable(&mut self, ty: &Ty, span: crate::source::Span) -> bool {
        match self.comparable(ty) {
            Ok(()) => true,
            Err(refusal) => {
                self.error(span, self.comparison_error(ty, &refusal));
                false
            }
        }
    }

    pub(super) fn comparable_case(&mut self, ty: &Ty, case: usize) -> Result<(), Refusal> {
        let Ty::Variant(id, _) = ty else { return self.comparable(ty); };
        for (name, field) in self.payload_types(ty, case) {
            self.comparable(&field).map_err(|mut refusal| {
                refusal.path.insert(0, format!("{}.{}({name})", self.reg.enums[id.0].name, self.reg.enums[id.0].cases[case]));
                refusal
            })?;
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
        let mut reg = Registry::build(vec![SourceModule { path: "app".into(), program: &program, imports: vec![] }]);
        assert!(reg.errors.is_empty(), "{:?}", reg.errors);
        let id = reg.enums.iter().position(|decl| decl.name == "Grow").unwrap();
        let param = reg.enums[id].params[0];
        // A synthetic graph bypasses the declaration refusal deliberately. The
        // comparability algorithm must terminate on its own, even with Grow<@T>.
        reg.enums[id].payloads[1][0].1 = Ty::Variant(crate::analysis::ty::EnumId(id), vec![Ty::array(Ty::Param(param))]);
        let mut checker = Checker::new(&mut reg, super::super::Kind::Entry, None, None);
        let instance = |ty| Ty::Variant(crate::analysis::ty::EnumId(id), vec![ty]);
        assert!(checker.comparable(&instance(Ty::Int)).is_ok());
        let refusal = checker.comparable(&instance(Ty::Any)).err().expect("parameter is required");
        assert!(checker.comparison_error(&instance(Ty::Any), &refusal).contains("Grow.value(item) → any"));
        // The same cached summary serves another specialization.
        assert!(checker.comparable(&instance(Ty::Str)).is_ok());
    }
}
