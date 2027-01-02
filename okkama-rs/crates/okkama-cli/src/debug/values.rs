//! The stack of a stopped program and its values, as a client shows them.

use super::terms::term;
use super::{Answer, Running, file_name};
use okkama_compiler::commands::debugger::{Field, Held, Seen};
use serde_json::{Value, json};
use sparrow_core::debug::{Path, Reason, Shown};

pub const RUNS: &str = "The program is not stopped.";

/// The stack of a program whose tasks all wait, and of one that ended outside every action.
const WAITS: &str = "waits for a timer, a socket or an answer";
pub const NOBODY: &str = "No action is in progress here, so nothing has a value.";
const ENDED: &str = "has ended";

/// The longest text of one value: a client shows it on a line, and its parts below it.
const TEXT: usize = 1 << 10;
/// A value with more parts is shown in pages of this many.
const PAGE: usize = 100;

/// What a client can ask the variables of. It names each by a number, which no later stop gives to anything else.
#[derive(Debug, Default)]
pub struct Values {
    given: Vec<Holder>,
    /// How many numbers earlier stops have used.
    before: usize,
}

#[derive(Debug, Clone)]
enum Holder {
    /// No action, or one that is over.
    Nothing,
    /// An action in progress, 0 the innermost: what it sees.
    Action(usize),
    /// The object that the constructor of an action makes.
    Making { frame: usize, fields: Vec<Field> },
    /// A value, and the expression that gives it again when there is one.
    Value(Path, Option<Given>),
}

/// An expression of the language for a value, `order.lines[0]`, and whether the value is a map: its parts go by their keys.
#[derive(Debug, Clone)]
struct Given {
    text: String,
    map: bool,
}

impl Given {
    /// The expression for the part called `name`. A view has none, and so has a key too long to be shown.
    fn part(&self, name: &str) -> Option<String> {
        match name {
            _ if name.starts_with("::") || name.ends_with("...") => None,
            _ if self.map => Some(format!("{}[{name}]", self.text)),
            _ if name.starts_with('[') => Some(format!("{}{name}", self.text)),
            _ => Some(format!("{}.{name}", self.text)),
        }
    }
}

impl Values {
    fn give(&mut self, holder: Holder) -> usize {
        self.given.push(holder);
        self.before + self.given.len()
    }

    fn get(&self, number: &Value) -> Result<&Holder, String> {
        let index = number.as_u64().and_then(|number| usize::try_from(number).ok()?.checked_sub(self.before + 1));
        index.and_then(|index| self.given.get(index)).ok_or_else(|| RUNS.to_string())
    }

    /// The program goes on.
    pub fn forget(&mut self) {
        self.before += self.given.len();
        self.given.clear();
    }
}

fn count(value: &Value) -> Option<usize> {
    value.as_u64().and_then(|count| usize::try_from(count).ok())
}

impl Running<'_> {
    pub fn stack(&mut self, arguments: &Value) -> Answer {
        let stop = self.stop.as_ref().ok_or(RUNS)?;
        let from = count(&arguments["startFrame"]).unwrap_or(0);
        let levels = count(&arguments["levels"]).filter(|&levels| levels != 0).unwrap_or(usize::MAX);
        let mut frames = Vec::new();
        if stop.frames.is_empty() {
            if from == 0 {
                frames.push(json!({
                    "id": self.values.give(Holder::Nothing), "name": if stop.reason == Reason::Uncaught { ENDED } else { WAITS }, "line": 0, "column": 0, "presentationHint": "label",
                }));
            }
            return Ok(json!({ "stackFrames": frames, "totalFrames": 1 }));
        }
        for (index, frame) in stop.frames.iter().enumerate().skip(from).take(levels) {
            let holder = if stop.reason == Reason::Uncaught { Holder::Nothing } else { Holder::Action(index) };
            let mut shown = json!({
                "id": self.values.give(holder), "name": self.debugged.name(frame.function), "line": 0, "column": 0,
            });
            if let Some((source, span)) = self.debugged.place(frame.function, frame.pc, index == 0 && !stop.reason.is_error()) {
                let path = self.files.path(source.name());
                let line = source.location(span.start).line;
                let before = &source.text()[source.line_start(line) as usize..span.start as usize];
                shown["line"] = line.into();
                shown["column"] = (before.encode_utf16().count() + 1).into();
                shown["source"] = json!({ "name": file_name(&path), "path": path });
                if !self.files.shown.contains(source.name()) {
                    shown["presentationHint"] = "subtle".into();
                    shown["source"]["presentationHint"] = "deemphasize".into();
                }
            }
            frames.push(shown);
        }
        Ok(json!({ "stackFrames": frames, "totalFrames": stop.frames.len() }))
    }

    /// What a client watches, points at or types in its console (#1873).
    pub fn evaluate(&mut self, arguments: &Value) -> Answer {
        let text = arguments["expression"].as_str().ok_or("evaluate needs an expression.")?;
        let stop = self.stop.as_ref().ok_or(RUNS)?;
        let frame = match arguments["frameId"].is_null() {
            // A console without a chosen frame means the innermost.
            true if !stop.frames.is_empty() && stop.reason != Reason::Uncaught => 0,
            true => return Err(NOBODY.to_string()),
            false => match self.values.get(&arguments["frameId"])? {
                Holder::Action(frame) => *frame,
                _ => return Err(NOBODY.to_string()),
            },
        };
        let at = stop.frames[frame];
        // All of an object in the making, which is no value yet.
        if text.trim() == "self" && let Some(seen) = self.debugged.variables(at.function, at.pc).into_iter().find(|seen| seen.name == "self") {
            let shown = self.seen(frame, seen)?.ok_or("It has no value here.")?;
            return Ok(result(shown));
        }
        let term = term(&self.debugged, (at.function, at.pc), text)?;
        let (shown, path) = self.ask(move |stopped| stopped.work_out(frame, &term, TEXT))??;
        Ok(result(match path {
            Some(path) => {
                // An operator before a field would take it: `a + b` has `(a + b).x`.
                let plain = text.trim().chars().all(|c| c.is_alphanumeric() || "_.[]\"".contains(c));
                self.variable("", shown, path, Some(if plain { text.trim().to_string() } else { format!("({})", text.trim()) }))
            }
            None => json!({ "value": shown.text, "type": shown.ty, "variablesReference": 0 }),
        }))
    }

    pub fn scopes(&self, arguments: &Value) -> Answer {
        let number = &arguments["frameId"];
        match self.values.get(number)? {
            Holder::Action(_) => Ok(json!({ "scopes": [{
                "name": "Variables", "presentationHint": "locals", "variablesReference": number, "expensive": false,
            }] })),
            Holder::Nothing => Ok(json!({ "scopes": [] })),
            _ => Err(RUNS.to_string()),
        }
    }

    pub fn variables(&mut self, arguments: &Value) -> Answer {
        // A client that pages asks for the named parts too: here each value has parts of one kind.
        if arguments["filter"] == "named" {
            return Ok(json!({ "variables": [] }));
        }
        let mut shown = Vec::new();
        match self.values.get(&arguments["variablesReference"])?.clone() {
            Holder::Action(frame) => {
                let at = self.stop.as_ref().ok_or(RUNS)?.frames[frame];
                for seen in self.debugged.variables(at.function, at.pc) {
                    shown.extend(self.seen(frame, seen)?);
                }
            }
            Holder::Nothing => {}
            Holder::Making { frame, fields } => shown = self.fields(frame, &fields)?,
            Holder::Value(path, given) => {
                let from = count(&arguments["start"]).unwrap_or(0);
                let most = count(&arguments["count"]).filter(|&count| count != 0);
                let asked = path.clone();
                let parts = self.ask(move |stopped| {
                    let all = stopped.value(&asked, 0).map_or(0, |value| value.parts);
                    (stopped.parts(&asked, from, most.unwrap_or(PAGE).min(all.saturating_sub(from)), TEXT), all)
                })?;
                let (parts, all) = parts;
                let next = from + parts.len();
                for (index, (name, part)) in parts.into_iter().enumerate() {
                    let mut inner = path.clone();
                    inner.parts.push(from + index);
                    let text = given.as_ref().and_then(|given| given.part(&name));
                    shown.push(self.variable(&name, part, inner, text));
                }
                // One that does not page is told what it does not see.
                if most.is_none() && next < all {
                    shown.push(json!({ "name": "…", "value": format!("{} more", all - next), "variablesReference": 0 }));
                }
            }
        }
        Ok(json!({ "variables": shown }))
    }

    /// What a name of an action stands for; `None` when it has no value.
    fn seen(&mut self, frame: usize, seen: Seen) -> Result<Option<Value>, String> {
        let (object, fields) = match seen.held {
            Held::Register(register) => return self.register(&seen.name, frame, register),
            Held::Making { object, fields } => (object, fields),
        };
        let parts = self.fields(frame, &fields)?;
        let texts: Vec<String> = parts.iter().map(|part| {
            format!("{}: {}", part["name"].as_str().unwrap_or_default(), part["value"].as_str().unwrap_or_default())
        }).collect();
        let value = if texts.is_empty() { object.clone() } else { format!("{object} {{ {} }}", texts.join(", ")) };
        let number = if fields.is_empty() { 0 } else { self.values.give(Holder::Making { frame, fields }) };
        Ok(Some(json!({ "name": seen.name, "value": value, "type": object, "variablesReference": number })))
    }

    /// The fields of an object in the making: what the constructor has bound so far.
    fn fields(&mut self, frame: usize, fields: &[Field]) -> Result<Vec<Value>, String> {
        let mut shown = Vec::new();
        for field in fields {
            let bound = match field.at {
                Some((value, bound)) => self.ask(move |stopped| stopped.is_true(frame, bound))?.then_some(value),
                None => None,
            };
            let value = match bound {
                Some(value) => self.register(&field.name, frame, value)?,
                None => None,
            };
            // `name` alone is another variable or nothing.
            let value = value.map(|mut value| {
                value["evaluateName"] = format!("self.{}", field.name).into();
                value
            });
            shown.push(value.unwrap_or_else(|| json!({ "name": field.name, "value": "<not bound>", "variablesReference": 0 })));
        }
        Ok(shown)
    }

    /// The variable in a register; `None` when it has no value.
    fn register(&mut self, name: &str, frame: usize, register: u32) -> Result<Option<Value>, String> {
        let path = Path { frame, register, parts: Vec::new() };
        let asked = path.clone();
        let value = self.ask(move |stopped| stopped.value(&asked, TEXT))?;
        // `^total`, what a successor gives a field, is no expression.
        let given = (!name.starts_with('^')).then(|| name.to_string());
        Ok(value.map(|value| self.variable(name, value, path, given)))
    }

    fn variable(&mut self, name: &str, value: Shown, path: Path, given: Option<String>) -> Value {
        let holder = Holder::Value(path, given.clone().map(|text| Given { text, map: value.ty.starts_with('%') }));
        let number = if value.parts == 0 { 0 } else { self.values.give(holder) };
        let text = if value.destroyed { format!("<destroyed> {}", value.text) } else { value.text };
        let mut shown = json!({ "name": name, "value": text, "type": value.ty, "variablesReference": number });
        if let Some(given) = given {
            shown["evaluateName"] = given.into();
        }
        if value.parts > PAGE {
            shown["indexedVariables"] = value.parts.into();
        }
        shown
    }

    fn ask<T: Send + 'static>(&self, question: impl FnOnce(&sparrow_core::debug::Stopped<'_>) -> T + Send + 'static) -> Result<T, String> {
        let (Some(session), Some(stop)) = (&self.session, &self.stop) else { return Err(RUNS.to_string()) };
        session.ask(stop.number, question).map_err(|_| RUNS.to_string())
    }
}

/// The answer to `evaluate` from a variable.
fn result(mut variable: Value) -> Value {
    let mut answer = json!({});
    for (name, from) in [("result", "value"), ("type", "type"), ("variablesReference", "variablesReference"), ("indexedVariables", "indexedVariables")] {
        if let Some(value) = variable.get_mut(from) {
            answer[name] = value.take();
        }
    }
    answer
}
