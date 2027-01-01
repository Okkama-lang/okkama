//! What a debugger shows at each place of a body (#1864): the names of the source that are in scope there and the values
//! they have. The lowering knows both while it makes the code; [`BodyLowerer::see`] writes them down after each change,
//! and the builder puts an [`InstKind::Scope`](crate::ir::InstKind::Scope) before the next instruction.
use super::{BodyLowerer, VarKind};
use crate::ir::{Binding, BindingRole, ValueId};

#[derive(Default)]
pub(super) struct Visible {
    pub(super) bindings: Vec<Binding>,
    /// The bindings of this place, the outermost first. A name that got another value is there twice, and the later one holds.
    open: Vec<u32>,
    /// By `name_id`: the last open binding of each name, filled anew by each change.
    last: Vec<Option<u32>>,
}

struct Seen {
    id: u32,
    role: BindingRole,
    value: ValueId,
}

/// A name the compiler made, such as `$match7`. The element of a short action, `$`, is the program's.
fn made(name: &str) -> bool {
    name.len() > 1 && name.starts_with('$')
}

impl BodyLowerer<'_, '_, '_> {
    /// The names this place sees, or their values, have changed.
    pub(super) fn see(&mut self) {
        if !self.ctx.points {
            return;
        }
        let seen = self.seen();
        let Visible { mut bindings, mut open, mut last } = std::mem::take(&mut self.visible);
        last.clear();
        last.resize(self.vars.len() + 1, None);
        // A name that is gone takes the bindings after it along; those still wanted are bound again below.
        const WANTED: Option<u32> = Some(u32::MAX);
        for name in &seen {
            last[name.id as usize] = WANTED;
        }
        if let Some(left) = open.iter().position(|at| last[bindings[*at as usize].name_id as usize].is_none()) {
            open.truncate(left);
        }
        for &at in &open {
            last[bindings[at as usize].name_id as usize] = Some(at);
        }
        for Seen { id, role, value } in seen {
            let known = last[id as usize].filter(|_| last[id as usize] != WANTED).map(|at| &bindings[at as usize]);
            if known.is_some_and(|known| known.value == value && known.role == role) {
                continue;
            }
            let at = bindings.len() as u32;
            bindings.push(Binding { name: self.name(id), role, value, name_id: id, outer: open.last().copied() });
            open.push(at);
        }
        self.b.scope = Some(open.last().copied());
        self.visible = Visible { bindings, open, last };
    }

    /// The name with this `name_id`: 0 is `self`, and the others are the variables from 1 on.
    fn name(&self, id: u32) -> String {
        let Some(var) = (id as usize).checked_sub(1) else { return "self".to_string() };
        match (self.vars[var].local, self.object) {
            (Some(local), _) => self.body.locals[local.0].name.clone(),
            (None, Some(object)) => {
                let field = self.field_vars.iter().position(|&field| field == var).expect("a variable without a declaration is a field");
                self.ctx.objects[object.0].fields[field].0.clone()
            }
            (None, None) => unreachable!("fields belong to an object"),
        }
    }

    fn seen(&self) -> Vec<Seen> {
        let mut seen = Vec::new();
        if let Some(value) = self.self_value {
            seen.push(Seen { id: 0, role: BindingRole::Receiver, value });
        }
        if let Some(object) = self.object {
            let declared = self.ctx.reg.objects[self.ctx.objects[object.0].decl.0].fields.len();
            for (field, &var) in self.field_vars.iter().enumerate().take(declared) {
                let Some(value) = &self.vars[var].value else { continue };
                let role = match (self.vars[var].kind, self.field_flags.get(field).map(|&flag| &self.vars[flag].value)) {
                    (VarKind::Staged(_), _) => BindingRole::Next,
                    (_, Some(Some(bound))) => BindingRole::Field { bound: bound.value },
                    _ => continue,
                };
                seen.push(Seen { id: var as u32 + 1, role, value: value.value });
            }
        }
        for &var in self.scopes.iter().flatten() {
            if let (Some(local), Some(value)) = (self.vars[var].local, &self.vars[var].value) {
                let local = &self.body.locals[local.0];
                // A default value of a parameter brings the names of another module with it (#1633).
                if !made(&local.name) && local.module == self.body.module {
                    seen.push(Seen { id: var as u32 + 1, role: BindingRole::Local, value: value.value });
                }
            }
        }
        seen
    }

    /// The bindings of the finished function, whose values have the numbers of `remap`.
    pub(super) fn keep_bindings(ctx: &mut super::Ctx<'_, '_>, mut bindings: Vec<Binding>, remap: &[ValueId]) {
        let Some(task) = ctx.current.filter(|_| ctx.points) else { return };
        for binding in &mut bindings {
            binding.value = remap[binding.value.0];
            if let BindingRole::Field { bound } = &mut binding.role {
                *bound = remap[bound.0];
            }
        }
        if ctx.bindings.len() <= task {
            ctx.bindings.resize_with(task + 1, Vec::new);
        }
        ctx.bindings[task] = bindings;
    }
}
