//! Reading a long guide in pieces (#1736). A tool that runs a command shows only so much of its output, so every long
//! guide of `okkama agents` has an index, a selector for each section (`3`, `3.5`), a range of them (`3-3.10`) and a
//! route: steps of at most [`LIMIT`] bytes that together are the whole guide, in order. All of it is derived from the
//! headings of the guide's own Markdown; nothing is cut inside a section, and what a command prints is never shortened.

use super::{fenced, quote, title};
use crate::Outcome;

/// The most a recommended step prints, its navigation included: well under the 30 000 bytes common tools show.
pub(super) const LIMIT: usize = 24 * 1024;

/// What the header and the footer of a step may add to its text.
const NAVIGATION: usize = 512;

/// A section of a guide, `N`, or a part of one, `N.M`.
struct Part {
    /// The number the heading has, or its place among the headings of its level when it has none.
    selector: String,
    heading: String,
    /// Where the part lies in the text; a section holds its parts.
    start: usize,
    end: usize,
    sub: bool,
}

pub(super) struct Guide<'a> {
    name: &'a str,
    text: &'a str,
    parts: Vec<Part>,
    /// The name or ID that prints a section already, when it has one (`evaluate design`).
    named: fn(&str, &str) -> Option<String>,
    /// How to use the guide, in one line of its index.
    advice: &'a str,
    /// Whether the guide is read through; the std map is searched instead.
    route: bool,
}

/// A stretch of a guide: from the start of one part to the end of another.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stretch {
    from: usize,
    to: usize,
}

impl<'a> Guide<'a> {
    /// A guide with numbered `## N. ` sections; section 0 is all the text before the first of them.
    pub(super) fn numbered(name: &'a str, text: &'a str, advice: &'a str, named: fn(&str, &str) -> Option<String>) -> Self {
        let mut parts = vec![Part { selector: "0".into(), heading: "Introduction".into(), start: 0, end: 0, sub: false }];
        let (mut section, mut subs) = (0, 0);
        for (start, line) in headings(text) {
            let (sub, heading) = match (line.strip_prefix("## "), line.strip_prefix("### ")) {
                (Some(heading), _) if section == 0 && !heading.starts_with("1. ") => (true, heading),
                (Some(heading), _) => (false, heading),
                (_, Some(heading)) if section > 0 => (true, heading),
                _ => continue,
            };
            if sub {
                subs += 1;
            } else {
                section += 1;
                subs = 0;
            }
            let selector = if sub { format!("{section}.{subs}") } else { section.to_string() };
            // A printed number (`3.5 `, `7.1. `, `4. `) is the selector, not part of the heading.
            let bare = heading.strip_prefix(selector.as_str()).filter(|rest| rest.starts_with([' ', '.']));
            let heading = bare.map_or(heading, |rest| rest.trim_start_matches('.').trim_start());
            parts.push(Part { selector, heading: heading.to_string(), start, end: 0, sub });
        }
        Guide { name, text, parts: closed(parts, text.len()), named, advice, route: true }
    }

    /// The std map: a section per group of modules, selected by the group's name.
    pub(super) fn grouped(name: &'a str, text: &'a str, advice: &'a str) -> Self {
        let mut parts = vec![Part { selector: "0".into(), heading: "Introduction".into(), start: 0, end: 0, sub: false }];
        for (start, line) in headings(text) {
            if let Some(heading) = line.strip_prefix("## ") {
                parts.push(Part { selector: heading.replace(' ', "-"), heading: heading.into(), start, end: 0, sub: false });
            }
        }
        Guide { name, text, parts: closed(parts, text.len()), named: |_, _| None, advice, route: false }
    }

    fn body(&self, stretch: Stretch) -> &'a str {
        &self.text[self.parts[stretch.from].start..self.parts[stretch.to].end]
    }

    fn fits(&self, stretch: Stretch) -> bool {
        self.body(stretch).len() + NAVIGATION <= LIMIT
    }

    fn selector(&self, stretch: Stretch) -> String {
        let (from, to) = (&self.parts[stretch.from].selector, &self.parts[stretch.to].selector);
        if from == to { from.clone() } else { format!("{from}-{to}") }
    }

    fn command(&self, stretch: Stretch) -> String {
        format!("okkama agents {} {}", self.name, self.selector(stretch))
    }

    /// The command of one part: by its name or ID where it has one.
    fn part_command(&self, at: usize) -> String {
        let part = &self.parts[at];
        match (self.named)(&part.selector, &part.heading) {
            Some(name) => format!("okkama agents {} {name}", self.name),
            None => self.command(Stretch { from: at, to: at }),
        }
    }

    fn index_command(&self) -> String {
        format!("okkama agents {} --index", self.name)
    }

    /// The route: as few steps as fit, in order, whole sections; a section too long for a step goes by its parts.
    fn steps(&self) -> Vec<Stretch> {
        let mut steps = Vec::new();
        if !self.route {
            return steps;
        }
        let whole = LIMIT - NAVIGATION;
        // The sections in a row that fit a step each.
        let mut row = Vec::new();
        for (at, part) in self.parts.iter().enumerate().filter(|(_, part)| !part.sub) {
            let section = Stretch { from: at, to: at };
            let subs = self.parts[at + 1..].iter().take_while(|next| next.sub).count();
            if self.fits(section) || subs == 0 {
                row.push(section);
                continue;
            }
            steps.extend(self.joined(&row, whole));
            row.clear();
            // The section's own heading and lead go with its first part.
            let pieces: Vec<Stretch> = (at + 1..=at + subs).map(|sub| Stretch { from: if sub == at + 1 { at } else { sub }, to: sub }).collect();
            // As few steps as fit, then as even as that number allows, so that no crumb is left for the last one.
            let count = self.joined(&pieces, whole).len();
            let (mut low, mut high) = (part.end.saturating_sub(part.start) / count, whole);
            while low < high {
                let middle = (low + high) / 2;
                if self.joined(&pieces, middle).len() <= count { high = middle } else { low = middle + 1 }
            }
            steps.extend(self.joined(&pieces, high));
        }
        steps.extend(self.joined(&row, whole));
        steps
    }

    /// Neighbouring pieces put together while they stay within `most` bytes.
    fn joined(&self, pieces: &[Stretch], most: usize) -> Vec<Stretch> {
        let mut out: Vec<Stretch> = Vec::new();
        for piece in pieces {
            match out.last_mut() {
                Some(last) if self.body(Stretch { from: last.from, to: piece.to }).len() <= most => last.to = piece.to,
                _ => out.push(*piece),
            }
        }
        out
    }

    /// The steps that together print an oversized part.
    fn steps_of(&self, stretch: Stretch) -> Vec<String> {
        let (start, end) = (self.parts[stretch.from].start, self.parts[stretch.to].end);
        let inside = self.steps().into_iter().filter(|step| self.parts[step.from].start >= start && self.parts[step.to].end <= end);
        inside.map(|step| format!("`{}`", self.command(step))).collect()
    }

    /// The command that goes on after `stretch`, and which step it is when `stretch` is one.
    fn next(&self, stretch: Stretch) -> (Option<String>, Option<(usize, usize)>) {
        let steps = self.steps();
        if steps.len() > 1
            && let Some(at) = steps.iter().position(|step| *step == stretch)
        {
            return (steps.get(at + 1).map(|step| self.command(*step)), Some((at + 1, steps.len())));
        }
        let end = self.parts[stretch.to].end;
        let next = self.parts.iter().position(|part| part.start >= end && self.route);
        (next.map(|at| self.part_command(at)), None)
    }

    /// What `okkama agents NAME SELECTOR` prints: where the text belongs, the text, where to go on.
    fn page(&self, stretch: Stretch) -> String {
        let mut out = String::new();
        let from = &self.parts[stretch.from];
        if from.start > 0 {
            out.push_str(&format!("{}\n\n", title(self.text)));
        }
        if from.sub
            && let Some(section) = self.parts[..stretch.from].iter().rfind(|part| !part.sub)
        {
            out.push_str(&format!("Part of section {}, {}.\n\n", section.selector, section.heading));
        }
        if !self.fits(stretch) && self.route {
            let steps = self.steps_of(stretch);
            if steps.len() > 1 {
                out.push_str(&format!("This is {} bytes at once; in steps: {}.\n\n", self.body(stretch).len(), steps.join(", then ")));
            }
        }
        out.push_str(self.body(stretch).trim_end());
        out.push_str("\n\n---\n\n");
        let index = self.index_command();
        out.push_str(&match self.next(stretch) {
            (Some(next), Some((step, all))) => format!("Step {step} of {all}. Next: `{next}`. All sections: `{index}`.\n"),
            (None, Some((step, all))) => format!("Step {step} of {all}, the end of the guide. All sections: `{index}`.\n"),
            (Some(next), None) => format!("Next: `{next}`. All sections: `{index}`.\n"),
            (None, None) => format!("All sections: `{index}`.\n"),
        });
        out
    }

    /// The part a selector names: the same number for a section and for its parts.
    fn find(&self, selector: &str) -> Option<usize> {
        self.parts.iter().position(|part| part.selector == selector)
    }

    fn stretch(&self, selector: &str) -> Option<Stretch> {
        if let Some(at) = self.find(selector) {
            return Some(Stretch { from: at, to: at });
        }
        let (from, to) = selector.split_once('-')?;
        let (from, to) = (self.find(from)?, self.find(to)?);
        // `3-3.10` starts with the section's own heading; `3.10-3` or `5-2` is no stretch.
        (self.route && from < to).then_some(Stretch { from, to })
    }

    /// `okkama agents NAME SELECTOR`.
    pub(super) fn view(&self, selector: &str, json: bool) -> Outcome {
        let Some(stretch) = self.stretch(selector) else {
            return Outcome::usage(&self.unknown(selector));
        };
        let text = self.page(stretch);
        if !json {
            return Outcome::success(text);
        }
        let next = self.next(stretch).0.map_or("null".to_string(), |next| quote(&next));
        let headings = self.parts[stretch.from..=stretch.to].iter().map(|part| quote(&part.heading)).collect::<Vec<_>>().join(",");
        Outcome::success(format!(
            "{{\"section\":{},\"view\":\"section\",\"selector\":{},\"headings\":[{headings}],\"bytes\":{},\"next\":{next},\"index\":{},\"markdown\":{}}}\n",
            quote(self.name),
            quote(&self.selector(stretch)),
            text.len(),
            quote(&self.index_command()),
            quote(&text)
        ))
    }

    fn unknown(&self, selector: &str) -> String {
        let section = selector.split(['.', '-']).next().and_then(|number| self.find(number));
        let hint = match section {
            Some(at) if selector.contains('.') && !selector.contains('-') => {
                let last = self.parts[at + 1..].iter().take_while(|part| part.sub).last();
                last.map_or(format!("section {} has no parts; ", self.parts[at].selector), |last| {
                    format!("section {} has parts up to {}; ", self.parts[at].selector, last.selector)
                })
            }
            _ => String::new(),
        };
        let man = if self.route { String::new() } else { format!(", and `okkama man {selector}` prints a module's page") };
        format!("no section `{selector}` in `okkama agents {}`: {hint}`{}` lists them{man}", self.name, self.index_command())
    }

    /// `okkama agents NAME --index`.
    pub(super) fn index(&self, json: bool) -> Outcome {
        Outcome::success(if json { self.index_json() } else { self.index_text() })
    }

    fn index_text(&self) -> String {
        let mut out = format!(
            "{} — index\n\nThe whole guide, `okkama agents {}`, is {} bytes. {}\n",
            title(self.text),
            self.name,
            self.text.len(),
            self.advice
        );
        let steps = self.steps();
        if steps.len() > 1 {
            out.push_str(&format!(
                "\n## Read in this order\n\nEach step prints at most {LIMIT} bytes and ends with the command of the next one. Run one command per tool\ncall; no filter is needed. Together the steps are the whole guide.\n\n| Step | Command | Bytes |\n|---:|---|---:|\n"
            ));
            for (at, step) in steps.iter().enumerate() {
                out.push_str(&format!("| {} | `{}` | {} |\n", at + 1, self.command(*step), self.page(*step).len()));
            }
        }
        out.push_str("\n## Sections\n\n| Section | Heading | Bytes | Command |\n|---|---|---:|---|\n");
        for (at, part) in self.parts.iter().enumerate() {
            let own = Stretch { from: at, to: at };
            let long = if self.fits(own) || self.steps_of(own).len() < 2 { "" } else { " (read it by the steps above)" };
            out.push_str(&format!("| {} | {} | {} | `{}`{long} |\n", part.selector, part.heading, self.size(at), self.part_command(at)));
        }
        if self.route {
            let last = &self.parts[self.parts.len() - 1].selector;
            out.push_str(&format!("\nA range works too: `okkama agents {} 1-{last}`.\n", self.name));
        }
        out
    }

    /// How many bytes the command of a part prints.
    fn size(&self, at: usize) -> usize {
        let part = &self.parts[at];
        match (self.named)(&part.selector, &part.heading).and_then(|name| super::evaluate::size(&name)) {
            Some(size) => size,
            None => self.page(Stretch { from: at, to: at }).len(),
        }
    }

    fn steps_json(&self) -> String {
        let steps = self.steps().into_iter().map(|step| {
            format!("{{\"selector\":{},\"bytes\":{},\"command\":{}}}", quote(&self.selector(step)), self.page(step).len(), quote(&self.command(step)))
        });
        steps.collect::<Vec<_>>().join(",")
    }

    fn index_json(&self) -> String {
        let parts = self.parts.iter().enumerate().map(|(at, part)| {
            format!(
                "{{\"selector\":{},\"heading\":{},\"bytes\":{},\"command\":{}}}",
                quote(&part.selector),
                quote(&part.heading),
                self.size(at),
                quote(&self.part_command(at))
            )
        });
        format!(
            "{{\"section\":{},\"view\":\"index\",\"bytes\":{},\"limit\":{LIMIT},\"steps\":[{}],\"parts\":[{}],\"markdown\":{}}}\n",
            quote(self.name),
            self.text.len(),
            self.steps_json(),
            parts.collect::<Vec<_>>().join(","),
            quote(&self.index_text())
        )
    }

    /// The guide in the JSON of the entry page.
    pub(super) fn discovery(&self) -> String {
        format!(
            "{}:{{\"bytes\":{},\"index\":{},\"steps\":[{}]}}",
            quote(self.name),
            self.text.len(),
            quote(&self.index_command()),
            self.steps_json()
        )
    }

    /// The first command and the size, for the entry page; a guide that fits one step is one command.
    pub(super) fn start(&self) -> (String, String) {
        let size = kilobytes(self.text.len());
        match self.steps().as_slice() {
            steps @ [first, _, ..] => (self.command(*first), format!("step 1 of {}, {size}", steps.len())),
            _ => (format!("okkama agents {}", self.name), size),
        }
    }

    /// The fields of a whole guide's JSON that say how to read it in pieces.
    pub(super) fn fields(&self) -> String {
        format!("\"bytes\":{},\"index\":{},", self.text.len(), quote(&self.index_command()))
    }
}

pub(super) fn kilobytes(bytes: usize) -> String {
    format!("{} KB", (bytes + 500) / 1000)
}

/// The ATX headings of a Markdown text outside its code fences, with where they start.
fn headings(text: &str) -> Vec<(usize, &str)> {
    fenced(text).filter(|(_, line, code)| !code && line.starts_with('#')).map(|(start, line, _)| (start, line)).collect()
}

/// The parts with their ends: a section ends at the next section, a part of it at the next heading of either.
fn closed(mut parts: Vec<Part>, end: usize) -> Vec<Part> {
    for at in 0..parts.len() {
        let next = parts[at + 1..].iter().find(|next| parts[at].sub || !next.sub);
        parts[at].end = next.map_or(end, |next| next.start);
    }
    parts
}
