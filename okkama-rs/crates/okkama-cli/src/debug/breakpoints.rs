//! The breakpoints of a client (#1874) and the filters of errors: what each waits for, and what it does when the program comes to it.
//!
//! The thread of the program looks at them, so one that lets it go on costs no message. It takes what it needs out of the lock
//! first: while it writes a line to a client that reads slowly, the other thread may set new ones.

use super::terms::{Piece, pieces, term};
use okkama_compiler::commands::debugger::{At, Debugged};
use serde_json::Value;
use sparrow_core::debug::{Raised, Reason, Stopped, Term};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The longest text of an expression in a message.
const TEXT: usize = 1 << 10;

/// What a client has asked of a breakpoint besides its place.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Wants {
    condition: Option<String>,
    hits: Option<Hits>,
    message: Option<Vec<Piece<String>>>,
}

/// Which of the times that the program comes to it count: each is one of these to a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hits {
    Is(u64),
    Over(u64),
    Under(u64),
    Each(u64),
}

impl Hits {
    fn read(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let digits = text.trim_start_matches(['<', '>', '=', '%']);
        let sign = text[..text.len() - digits.len()].trim();
        let wrong = || format!("`{text}` is no hit count: write `5`, or `>= 5`, `> 5`, `<= 5`, `< 5`, or `% 5` for each fifth.");
        let count: u64 = digits.trim().parse().map_err(|_| wrong())?;
        Ok(match sign {
            "" | "=" | "==" => Self::Is(count),
            ">" => Self::Over(count),
            ">=" => Self::Over(count.saturating_sub(1)),
            "<" => Self::Under(count),
            "<=" => Self::Under(count.saturating_add(1)),
            "%" if count != 0 => Self::Each(count),
            _ => return Err(wrong()),
        })
    }

    fn has(self, count: u64) -> bool {
        match self {
            Self::Is(number) => count == number,
            Self::Over(number) => count > number,
            Self::Under(number) => count < number,
            Self::Each(number) => count.is_multiple_of(number),
        }
    }
}

impl Wants {
    /// Of a `SourceBreakpoint` or a `FunctionBreakpoint`. An empty text is as good as none.
    pub fn read(asked: &Value) -> Result<Self, String> {
        let text = |name: &str| asked[name].as_str().filter(|text| !text.trim().is_empty());
        Ok(Self {
            condition: text("condition").map(str::to_string),
            hits: text("hitCondition").map(Hits::read).transpose()?,
            message: text("logMessage").map(pieces).transpose()?,
        })
    }
}

/// A breakpoint the client has set.
#[derive(Debug)]
pub struct Breakpoint {
    pub id: u64,
    /// The line or the action the client has asked for.
    pub asked: Asked,
    wants: Wants,
    /// How often the program has come to it with its condition true.
    count: AtomicU64,
    places: HashMap<At, Here>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    Line(u32),
    Action(String),
}

/// What it does at one of its places.
#[derive(Debug)]
struct Here {
    /// For the client: a path and a line.
    source: Option<(String, u32)>,
    condition: Option<Term>,
    message: Option<Vec<Piece<Term>>>,
}

/// A line for the console of the client, and where it is from.
pub struct Said {
    pub text: String,
    pub source: Option<(String, u32)>,
}

impl Breakpoint {
    pub fn new(id: u64, asked: Asked, wants: Wants, places: &[At], debugged: &Debugged<'_>, path: impl Fn(&str) -> String) -> Result<Self, String> {
        let here = |&at: &At| {
            let read = |text: &String| term(debugged, at, text);
            let message = wants.message.as_ref().map(|pieces| pieces.iter().map(|piece| match piece {
                Piece::Text(text) => Ok(Piece::Text(text.clone())),
                Piece::Term(text) => read(text).map(Piece::Term),
            }).collect::<Result<_, String>>());
            let source = debugged.place(at.0, at.1, true).map(|(source, span)| (path(source.name()), source.location(span.start).line));
            Ok((at, Here { source, condition: wants.condition.as_ref().map(read).transpose()?, message: message.transpose()? }))
        };
        let places = places.iter().map(here).collect::<Result<_, String>>()?;
        Ok(Self { id, asked, wants, count: AtomicU64::new(0), places })
    }

    pub fn is(&self, asked: &Asked, wants: &Wants) -> bool {
        self.asked == *asked && self.wants == *wants
    }

    pub fn places(&self) -> impl Iterator<Item = At> {
        self.places.keys().copied()
    }

    /// The path and the line of its first place.
    pub fn source(&self) -> Option<&(String, u32)> {
        self.places.iter().min_by_key(|(at, _)| **at).and_then(|(_, here)| here.source.as_ref())
    }

    /// Whether the program stops here. One with a message never does, and one whose condition fails does, for somebody to see it.
    fn stops(&self, at: At, stopped: &Stopped<'_>, say: impl Fn(Said)) -> bool {
        let Some(here) = self.places.get(&at) else { return false };
        // What the run has passed it has counted and told: to look back is not to come there again.
        if stopped.is_past() {
            return here.message.is_none() && here.condition.as_ref().is_none_or(|condition| stopped.holds(condition) != Ok(false));
        }
        let said = |text: String| say(Said { text: format!("{text}\n"), source: here.source.clone() });
        match here.condition.as_ref().map(|condition| stopped.holds(condition)) {
            Some(Ok(false)) => return false,
            Some(Err(why)) => {
                said(format!("The condition `{}` has no answer: {why}", self.wants.condition.as_deref().unwrap_or_default()));
                return here.message.is_none();
            }
            _ => {}
        }
        let count = self.count.fetch_add(1, Ordering::Relaxed) + 1;
        if self.wants.hits.is_some_and(|hits| !hits.has(count)) {
            return false;
        }
        let Some(message) = &here.message else { return true };
        said(message.iter().map(|piece| match piece {
            Piece::Text(text) => text.clone(),
            Piece::Term(term) => stopped.says(term, TEXT).unwrap_or_else(|why| format!("<{why}>")),
        }).collect());
        false
    }
}

/// What the thread of the program looks at.
#[derive(Debug, Default)]
pub struct Watch {
    breakpoints: Mutex<HashMap<At, Vec<Arc<Breakpoint>>>>,
    /// Those the program has stopped at now.
    met: Mutex<Vec<Arc<Breakpoint>>>,
    filters: Mutex<Filters>,
}

fn open<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Watch {
    pub fn set<'b>(&self, all: impl Iterator<Item = &'b Arc<Breakpoint>>) {
        let mut next: HashMap<At, Vec<Arc<Breakpoint>>> = HashMap::new();
        for breakpoint in all {
            for at in breakpoint.places() {
                next.entry(at).or_default().push(breakpoint.clone());
            }
        }
        *open(&self.breakpoints) = next;
    }

    /// Whether the program stops at the breakpoints it has come to. Each of them counts, whatever the others say.
    pub fn stops(&self, stopped: &Stopped<'_>, say: impl Fn(Said)) -> bool {
        let Some(frame) = stopped.frames.first() else { return true };
        let at = (frame.function, frame.pc);
        let here = open(&self.breakpoints).get(&at).cloned().unwrap_or_default();
        let met: Vec<_> = here.into_iter().filter(|breakpoint| breakpoint.stops(at, stopped, &say)).collect();
        let stops = !met.is_empty();
        *open(&self.met) = met;
        stops
    }

    pub fn met(&self) -> Vec<Arc<Breakpoint>> {
        std::mem::take(&mut open(&self.met))
    }

    pub fn filter(&self, filters: Filters) {
        *open(&self.filters) = filters;
    }

    pub fn heeds(&self, error: &Raised, reason: Reason) -> bool {
        let filters = open(&self.filters);
        let only = if reason == Reason::Uncaught { &filters.uncaught } else { &filters.raised };
        only.as_ref().is_none_or(|only| only.has(&error.ty))
    }
}

/// The errors each filter is for; `None`: all.
#[derive(Debug, Default)]
pub struct Filters {
    pub raised: Option<Types>,
    pub uncaught: Option<Types>,
}

/// Types of errors, or all but these.
#[derive(Debug, PartialEq, Eq)]
pub struct Types {
    names: Vec<String>,
    but: bool,
}

impl Types {
    /// `Missing, NativeFailure`, or `!Missing, NativeFailure`; `None` of an empty text.
    pub fn read(text: &str, known: impl Fn(&str) -> bool) -> Result<Option<Self>, String> {
        let text = text.trim();
        let (but, names) = text.strip_prefix('!').map_or((false, text), |names| (true, names));
        if text.is_empty() {
            return Ok(None);
        }
        let names: Vec<String> = names.split(',').map(|name| name.trim().to_string()).collect();
        match names.iter().find(|name| !known(name)) {
            Some(unknown) => Err(format!("The program has no error type `{unknown}`.")),
            None => Ok(Some(Self { names, but })),
        }
    }

    fn has(&self, ty: &str) -> bool {
        self.names.iter().any(|name| name == ty) != self.but
    }
}

#[cfg(test)]
mod tests {
    use super::{Hits, Types};

    #[test]
    fn a_hit_count_is_read() {
        for (text, counted) in [
            ("3", &[3][..]), (" == 3", &[3]), ("= 3", &[3]), ("> 3", &[4, 5, 6]), (">=3", &[3, 4, 5, 6]), ("< 3", &[1, 2]), ("<= 3", &[1, 2, 3]), ("% 3", &[3, 6]), (">= 0", &[1, 2, 3, 4, 5, 6]),
        ] {
            let hits = Hits::read(text).unwrap();
            assert_eq!((1..=6).filter(|&count| hits.has(count)).collect::<Vec<_>>(), counted, "{text}");
        }
        for text in ["", "many", "% 0", "=> 3", "3 4", "-1", ">"] {
            assert!(Hits::read(text).is_err(), "{text}");
        }
    }

    #[test]
    fn types_are_read() {
        let read = |text: &str| Types::read(text, |name| ["Missing", "Panic"].contains(&name));
        assert_eq!(read("  "), Ok(None));
        let only = read("Missing").unwrap().unwrap();
        assert!(only.has("Missing") && !only.has("Panic"));
        let others = read("! Missing , Panic").unwrap().unwrap();
        assert!(!others.has("Missing") && !others.has("Panic") && others.has("Other"));
        assert_eq!(read("Missing, Mising"), Err("The program has no error type `Mising`.".to_string()));
        assert!(read("Missing,").is_err());
    }
}
