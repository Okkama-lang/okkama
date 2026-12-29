//! `runtime/diff` (#1719): two texts and what changed between them as a leaf handle, immutable. The comparison and its
//! texts are `okkama_runtime_core::lines`, the same as of `okkama fmt --check`.
use crate::host::*;
use okkama_runtime_abi::Native;
use okkama_runtime_core::lines::{self, Change, Comparison, Edit};
use std::rc::Rc;

#[derive(Debug)]
pub(crate) struct DiffState {
    old: String,
    new: String,
    changes: Vec<Change>,
}

fn split(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

impl DiffState {
    fn new(old: String, new: String) -> Self {
        let changes = lines::changes(&split(&old), &split(&new));
        Self { old, new, changes }
    }

    fn kept(&self, old_lines: usize) -> usize {
        old_lines - self.changes.iter().map(|change| change.old.len()).sum::<usize>()
    }
}

pub(crate) fn handles(native: Native) -> bool {
    native.symbol().starts_with("runtime/diff@1::")
}

impl Heap {
    fn diff_state(&self, value: Slot) -> Result<Rc<DiffState>, Error> {
        if value.kind() == HANDLE
            && let Handle::Diff(state) = self.handles.get(value.bits)?
        {
            return Ok(state.clone());
        }
        Err(Error("expected native Diff handle".into()))
    }

    fn diff_text(&mut self, text: &str) -> Slot {
        Slot { bits: self.core_mut().allocate_text(text), tag: STR }
    }

    /// Lines as a text: each ends with a line feed.
    fn diff_joined(&self, value: Slot) -> Result<String, Error> {
        let mut out = String::new();
        for line in self.elements(value)? {
            out.push_str(self.text(line)?);
            out.push('\n');
        }
        Ok(out)
    }

    pub(crate) fn native_diff(&mut self, native: Native, args: &[Slot]) -> Result<Outcome, Error> {
        use Native::*;
        let value = match native {
            DiffDiffOfTexts | DiffDiffOfLines => {
                let (old, new) = if native == DiffDiffOfTexts {
                    (self.text(args[0])?.to_string(), self.text(args[1])?.to_string())
                } else {
                    (self.diff_joined(args[0])?, self.diff_joined(args[1])?)
                };
                let state = DiffState::new(old, new);
                let bytes = state.old.capacity() + state.new.capacity() + state.changes.capacity() * size_of::<Change>();
                self.core_mut().charge_external(bytes);
                Slot { tag: HANDLE, bits: self.handles.allocate(Handle::Diff(Rc::new(state)))? }
            }
            DiffDiffUnified | DiffDiffContextual => {
                let state = self.diff_state(args[0])?;
                // Below zero is none, past an int64 is all.
                let context = self.int64(args[3])?.map_or(usize::MAX, |n| usize::try_from(n).unwrap_or(0));
                let (old, new) = (split(&state.old), split(&state.new));
                let comparison = Comparison { old: &old, new: &new, changes: &state.changes };
                let (from, to) = (self.text(args[1])?, self.text(args[2])?);
                let text = if native == DiffDiffUnified {
                    comparison.unified(from, to, context)
                } else {
                    comparison.context(from, to, context)
                };
                self.diff_text(&text)
            }
            DiffDiffSizes => {
                let state = self.diff_state(args[0])?;
                let (old, new) = (state.old.split_inclusive('\n').count(), state.new.split_inclusive('\n').count());
                self.allocate_array([old, new, state.kept(old)].iter().map(|n| Slot::small(*n as i64)).collect())?
            }
            DiffDiffPlaces => {
                let state = self.diff_state(args[0])?;
                let (old, new) = (state.old.split_inclusive('\n').count(), state.new.split_inclusive('\n').count());
                let places = lines::edits(&state.changes, 0..old, 0..new).flat_map(|edit| match edit {
                    Edit::Kept(x, y) => [x + 1, y + 1],
                    Edit::Removed(x) => [x + 1, 0],
                    Edit::Added(y) => [0, y + 1],
                });
                self.allocate_array(places.map(|n| Slot::small(n as i64)).collect())?
            }
            DiffDiffTexts => {
                let state = self.diff_state(args[0])?;
                let (old, new) = (split(&state.old), split(&state.new));
                let texts = lines::edits(&state.changes, 0..old.len(), 0..new.len())
                    .map(|edit| {
                        let line = match edit {
                            Edit::Kept(x, _) | Edit::Removed(x) => old[x],
                            Edit::Added(y) => new[y],
                        };
                        self.diff_text(line.strip_suffix('\n').unwrap_or(line))
                    })
                    .collect();
                self.allocate_array(texts)?
            }
            _ => return Err(Error(format!("{} is not a native of runtime/diff", native.symbol()))),
        };
        Ok(Outcome::Value(value))
    }
}
