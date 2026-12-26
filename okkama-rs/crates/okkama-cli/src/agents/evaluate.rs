//! `okkama agents evaluate` (#1734): the design evaluation guide, offline. It prints the method and nothing else: it
//! reads no project, runs nothing and computes no score. Every view is cut out of `docs/agents/evaluate.md`: the whole
//! guide, one of its numbered sections, the checklist, or the card of one idiom (`OI-NNN`) or property (`D-NN`).

use super::{guide_of, idioms, parts, quote, quote_all, reading, sections, title};
use crate::Outcome;
use std::collections::BTreeSet;

pub(super) const EVALUATE: &str = include_str!("../../../../../docs/agents/evaluate.md");

/// The numbered sections of the guide, in order, by the names the command line takes. The last one is `--checklist`.
const PARTS: [&str; 8] = ["protocol", "evidence", "idioms", "design", "scoring", "calibration", "report", "checklist"];

/// The guide's version, from its title: `# Okkama design evaluation (v0.2)`.
fn version() -> &'static str {
    title(EVALUATE).rsplit_once("(v").map_or("", |(_, version)| version.trim_end_matches(')'))
}

/// The revision of the wording, from the table at the start: clarifications that leave the scales alone raise it.
fn revision() -> &'static str {
    let row = EVALUATE.lines().find_map(|line| line.strip_prefix("| Revision | "));
    row.and_then(|row| row.split([',', ' ']).next()).unwrap_or_default()
}

/// The name of a numbered section or the ID of a card: how the index names them.
pub(super) fn named(selector: &str, heading: &str) -> Option<String> {
    if let Ok(number @ 1..=8) = selector.parse::<usize>() {
        return Some(if PARTS[number - 1] == "checklist" { "--checklist".into() } else { PARTS[number - 1].into() });
    }
    let id = heading.split_whitespace().next()?;
    (id.starts_with("OI-") || id.starts_with("D-")).then(|| id.to_string())
}

/// How many bytes `okkama agents evaluate NAME` prints.
pub(super) fn size(name: &str) -> Option<usize> {
    text(name.trim_start_matches("--")).map(|(_, text)| text.len())
}

/// The view and the text of a part or a card.
fn text(name: &str) -> Option<(&str, String)> {
    if let Some(text) = part(name) {
        return Some((name, format!("{}\n\n{}\n", title(EVALUATE), text.trim_end())));
    }
    let (id, card) = cards().into_iter().find(|(id, _)| *id == name)?;
    let scale = if id.starts_with("D-") { "design" } else { "idioms" };
    let section = if id.starts_with("D-") { 4 } else { 3 };
    let text = format!(
        "{}\n\nHow to choose between the scores: `okkama agents evaluate {section}.1-{section}.2` (all of the section: \
         `okkama agents evaluate {scale}`).\n\n{}\n",
        title(EVALUATE),
        card.trim_end()
    );
    Some(("card", text))
}

fn part(name: &str) -> Option<&'static str> {
    let number = PARTS.iter().position(|part| *part == name)? + 1;
    sections(EVALUATE).into_iter().find(|part| part.starts_with(&format!("## {number}. ")))
}

/// The cards, `### ID · Title` up to the next heading: the 18 idioms, then the ten properties.
fn cards() -> Vec<(&'static str, &'static str)> {
    let card = |line: &str| line.starts_with("### OI-") || line.starts_with("### D-");
    parts(EVALUATE, card, |line| line.starts_with("## ") || line.starts_with("### "))
        .into_iter()
        .filter_map(|block| Some((block.strip_prefix("### ")?.split_whitespace().next()?, block)))
        .collect()
}

/// Whether `id` is a property of this guide. An `OI-NNN` belongs to the idioms first: that is where it is defined.
pub(super) fn has_property(id: &str) -> bool {
    id.starts_with("D-") && cards().iter().any(|(found, _)| *found == id)
}

/// The guide in the JSON of the entry page.
pub(super) fn discovery() -> String {
    format!("{{\"version\":{},\"revision\":{},\"parts\":{},\"ids\":{}}}", quote(version()), quote(revision()), quote_all(PARTS.into_iter()), ids())
}

fn ids() -> String {
    quote_all(cards().iter().map(|(id, _)| *id))
}

pub(super) fn view(what: Option<&str>, checklist: bool, json: bool) -> Outcome {
    let (view, text) = match what {
        Some(what) if checklist => {
            return Outcome::usage(&format!("--checklist covers the whole evaluation, not `{what}`; drop `{what}` or --checklist"));
        }
        None if !checklist => ("guide", EVALUATE.to_string()),
        Some("checklist") => return Outcome::usage("the checklist is an option: run `okkama agents evaluate --checklist`"),
        what => {
            let name = what.unwrap_or("checklist");
            match text(name) {
                Some(found) => found,
                None => return Outcome::usage(&unknown(name)),
            }
        }
    };
    if !json {
        return Outcome::success(text);
    }
    let id = if view == "card" { what } else { None };
    let id_field = id.map(|id| format!("\"id\":{},", quote(id))).unwrap_or_default();
    let refer = |prefixes: &[&str]| quote_all(references(&text, prefixes).into_iter().filter(|found| Some(*found) != id));
    Outcome::success(format!(
        "{{\"section\":\"evaluate\",\"view\":{},{id_field}\"version\":{},\"revision\":{},{}\"parts\":{},\"ids\":{},\
         \"references\":{{\"idioms\":{},\"properties\":{},\"checklists\":{}}},\"markdown\":{}}}\n",
        quote(view),
        quote(version()),
        quote(revision()),
        if view == "guide" { reading("evaluate", EVALUATE).fields() } else { String::new() },
        quote_all(PARTS.into_iter()),
        ids(),
        refer(&["OI"]),
        refer(&["D"]),
        refer(&["AD", "PL"]),
        quote(&text)
    ))
}

/// The IDs with one of `prefixes` that a text names, each once, sorted.
fn references<'a>(text: &'a str, prefixes: &[&str]) -> BTreeSet<&'a str> {
    let words = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '-');
    let is_id = |word: &&str| {
        word.split_once('-').is_some_and(|(prefix, number)| {
            prefixes.contains(&prefix) && !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
        })
    };
    words.filter(is_id).collect()
}

fn unknown(what: &str) -> String {
    if let Some(message) = idioms::reserved(what) {
        return message;
    }
    if let Some(guide) = guide_of(what) {
        return format!("`{what}` is a checklist of the {guide} guide, it has no scores: run `okkama agents {guide} {what}`");
    }
    let upper = what.to_uppercase();
    if cards().iter().any(|(id, _)| *id == upper) {
        return format!("unknown ID `{what}`: run `okkama agents evaluate {upper}`");
    }
    let known: Vec<&str> = cards().iter().map(|(id, _)| *id).collect();
    format!(
        "unknown ID or part `{what}`: `okkama agents evaluate` has the parts {}, --checklist and the IDs {}; `okkama agents evaluate --index` lists them",
        PARTS[..PARTS.len() - 1].join(", "),
        known.join(", ")
    )
}
