//! #1222: a literal of the loaded program is one heap value per runtime, named by the `(function, pc)` of the
//! instruction it comes from, and each text the engine itself writes (a failure path's message) one per content.
//! The JIT emits an instruction more than once (every inline site of its function, a closure entry, a re-emitted
//! background unit) and the interpreter plans it once; both take the word from here. A string or big integer is
//! immutable and one word already serves every run of a site, so sharing it changes nothing observable.
//!
//! Lifetime: the table belongs to its `Runtime` and dies with it; a session `extend` only appends functions, so a
//! key keeps naming the same instruction. Roots: every word here is also in the runtime's `constants`, pushed when it
//! is made, which keeps it alive as long as the code embedding it; the table itself is a lookup, never scanned.
use crate::heap::Heap;
use crate::word::{FastMap, Repr, Word};

#[derive(Debug, Default)]
pub(crate) struct Literals {
    /// Program literals by their instruction's (function, pc): engine-assigned integers, so the fast hasher.
    sites: FastMap<(usize, usize), Word>,
    /// The engine's own texts by content (#1103: content keys take the standard keyed hash). Only the JIT writes
    /// them ahead; the interpreter makes a failure's text when it fails.
    #[cfg_attr(not(feature = "jit"), allow(dead_code))]
    texts: std::collections::HashMap<Box<str>, Word>,
}

impl Literals {
    /// The string literal at `pc` of `function`.
    pub(crate) fn text(&mut self, heap: &mut Heap, constants: &mut Vec<(Word, Repr)>, function: usize, pc: usize, text: &str) -> Word {
        self.site(constants, (function, pc), Repr::Ref, || heap.allocate_text(text))
    }

    /// The integer literal `n` at `pc` of `function`: a small one is its tagged word, made nowhere.
    pub(crate) fn int(&mut self, heap: &mut Heap, constants: &mut Vec<(Word, Repr)>, function: usize, pc: usize, n: num_bigint::BigInt) -> Word {
        match num_traits::ToPrimitive::to_i64(&n).and_then(crate::word::small) {
            Some(word) => word,
            None => self.site(constants, (function, pc), Repr::Int, || heap.big(n)),
        }
    }

    /// A text the engine writes itself (`texts::INACTIVE_CASE`, a stub's field message, …), shared by content.
    #[cfg_attr(not(feature = "jit"), allow(dead_code))]
    pub(crate) fn engine_text(&mut self, heap: &mut Heap, constants: &mut Vec<(Word, Repr)>, text: &str) -> Word {
        if let Some(&word) = self.texts.get(text) {
            okkama_devtrace::count!("runtime", "engine texts shared");
            return word;
        }
        okkama_devtrace::count!("runtime", "engine texts made");
        let word = heap.allocate_text(text);
        constants.push((word, Repr::Ref));
        self.texts.insert(text.into(), word);
        word
    }

    fn site(&mut self, constants: &mut Vec<(Word, Repr)>, key: (usize, usize), repr: Repr, make: impl FnOnce() -> Word) -> Word {
        match self.sites.entry(key) {
            std::collections::hash_map::Entry::Occupied(entry) => {
                okkama_devtrace::count!("runtime", "literals shared");
                *entry.get()
            }
            std::collections::hash_map::Entry::Vacant(entry) => {
                okkama_devtrace::count!("runtime", "literals made");
                let word = make();
                constants.push((word, repr));
                *entry.insert(word)
            }
        }
    }
}
