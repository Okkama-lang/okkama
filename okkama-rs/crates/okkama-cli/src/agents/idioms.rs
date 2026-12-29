//! `okkama agents idioms` (#1730): the accepted idioms, offline. Each record of `docs/agents/idioms/` holds the
//! guidance written for agents and, below a marker, the accepted text of the catalogue byte for byte; the list, the
//! checklist, the page of one idiom and the JSON are all read out of the records. `manifest.json` there has the
//! revision and the digests (docs/agents/idioms/README.md: how to refresh).

use super::{quote, quote_all};
use crate::Outcome;
use serde_json::Value;

macro_rules! records {
    ($($id:literal),*) => { [$(($id, include_str!(concat!("../../../../../docs/agents/idioms/", $id, ".md")))),*] };
}

const RECORDS: [(&str, &str); 18] = records!(
    "OI-001", "OI-002", "OI-003", "OI-004", "OI-007", "OI-009", "OI-013", "OI-014", "OI-028", "OI-029", "OI-033", "OI-036",
    "OI-038", "OI-055", "OI-060", "OI-061", "OI-064", "OI-065"
);

const MANIFEST: &str = include_str!("../../../../../docs/agents/idioms/manifest.json");

/// The line of a record that separates the guidance from the accepted text.
const MARKER: &str = "<!-- accepted text: snapshot.py replaces everything below this line -->\n";

struct Idiom {
    id: &'static str,
    title: &'static str,
    /// The four lines every view starts from: in short, when, ask, limit.
    short: &'static str,
    /// The rest of the guidance, from the worked example to the related reading.
    guidance: &'static str,
    accepted: &'static str,
}

impl Idiom {
    fn heading(&self) -> String {
        format!("{} · {}", self.id, self.title)
    }

    /// The question of the line `- **Ask:** …`.
    fn question(&self) -> &'static str {
        self.short.lines().find_map(|line| line.strip_prefix("- **Ask:** ")).expect("a question")
    }

    /// The line of `## Related` that starts with `- LABEL: `.
    fn related(&self, label: &str) -> &'static str {
        let start = format!("- {label}: ");
        self.guidance.lines().rev().find_map(|line| line.strip_prefix(start.as_str())).unwrap_or_default()
    }

    /// The IDs a line of `## Related` names (`OI-013`, `AD-02`).
    fn ids(&self, label: &str) -> String {
        quote_all(self.related(label).split(|c: char| !c.is_ascii_alphanumeric() && c != '-').filter(|word| is_id(word)))
    }

    /// The section numbers a line of `## Related` names (`3.13`).
    fn sections(&self, label: &str) -> String {
        let words = self.related(label).split([' ', ',']).map(|word| word.trim_end_matches('.'));
        quote_all(words.filter(|word| word.starts_with(|c: char| c.is_ascii_digit())))
    }
}

/// `OI-`, `AD-` or `PL-` and digits.
fn is_id(word: &str) -> bool {
    word.split_once('-').is_some_and(|(prefix, number)| {
        matches!(prefix, "OI" | "AD" | "PL") && !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn idioms() -> Vec<Idiom> {
    RECORDS
        .iter()
        .map(|(id, text)| {
            let (guidance, accepted) = text.split_once(MARKER).expect("an accepted text");
            let (heading, rest) = guidance.split_once("\n\n").expect("a heading");
            let (short, guidance) = rest.split_once("\n\n").expect("a short definition");
            let title = heading.strip_prefix("# ").and_then(|line| line.strip_prefix(id)).expect("the ID in the heading");
            Idiom { id, title: title.trim_start_matches(" · "), short, guidance: guidance.trim_end(), accepted }
        })
        .collect()
}

fn manifest() -> Value {
    serde_json::from_str(MANIFEST).expect("the idiom manifest")
}

/// A string of the manifest or of one of its rows.
fn field(value: &Value, name: &str) -> String {
    value[name].as_str().unwrap_or_default().to_string()
}

fn all_ids() -> String {
    quote_all(RECORDS.iter().map(|(id, _)| *id))
}

pub(super) fn has(id: &str) -> bool {
    RECORDS.iter().any(|(found, _)| *found == id)
}

/// The catalogue in the JSON of the entry page.
pub(super) fn discovery() -> String {
    format!("{{\"revision\":{},\"ids\":{}}}", quote(&field(&manifest(), "revision")), all_ids())
}

/// `18/18`: the idioms of this build out of those the manifest lists as accepted.
pub(super) fn count() -> String {
    format!("{}/{}", RECORDS.len(), manifest()["idioms"].as_array().map_or(0, Vec::len))
}

/// How many bytes `okkama agents idioms` prints.
pub(super) fn size() -> usize {
    summary(&idioms(), &manifest()).len()
}

/// What to say about a number the catalogue keeps reserved; nothing for any other text.
pub(super) fn reserved(id: &str) -> Option<String> {
    let reserved = manifest()["reserved"].as_array().is_some_and(|ids| ids.iter().any(|found| found == id));
    reserved.then(|| {
        format!("`{id}` is a reserved number of the catalogue, not an accepted idiom: run `okkama agents idioms` for the accepted ones")
    })
}

pub(super) fn view(id: Option<&str>, checklist: bool, accepted: bool, json: bool) -> Outcome {
    let manifest = manifest();
    let mut idioms = idioms();
    let (name, text) = match id {
        None if checklist => ("checklist", checklist_text(&idioms, &manifest)),
        None => ("summary", summary(&idioms, &manifest)),
        Some(id) if !has(id) => return Outcome::usage(&unknown(id)),
        Some(id) if checklist => {
            return Outcome::usage(&format!("`okkama agents idioms {id}` already holds its question; drop the ID or --checklist"));
        }
        Some(id) => {
            idioms.retain(|idiom| idiom.id == id);
            if accepted { ("accepted", accepted_text(&idioms[0], &manifest)) } else { ("idiom", page(&idioms[0], &manifest)) }
        }
    };
    if !json {
        return Outcome::success(text);
    }
    let id = id.map(|id| format!("\"id\":{},", quote(id))).unwrap_or_default();
    let rows: Vec<String> = idioms.iter().map(|idiom| row_json(idiom, &manifest)).collect();
    Outcome::success(format!(
        "{{\"section\":\"idioms\",\"view\":{},{id}\"revision\":{},\"ids\":{},\"idioms\":[{}],\"markdown\":{}}}\n",
        quote(name),
        quote(&field(&manifest, "revision")),
        all_ids(),
        rows.join(","),
        quote(&text)
    ))
}

fn unknown(id: &str) -> String {
    if let Some(message) = reserved(id) {
        return message;
    }
    if let Some(guide) = super::guide_of(id) {
        return format!("`{id}` belongs to the {guide} guide: run `okkama agents {guide} {id}`");
    }
    let upper = id.to_uppercase();
    if has(&upper) {
        return format!("unknown idiom `{id}`: run `okkama agents idioms {upper}`");
    }
    format!("unknown idiom `{id}`: `okkama agents idioms` has {}", RECORDS.map(|(id, _)| id).join(", "))
}

fn summary(idioms: &[Idiom], manifest: &Value) -> String {
    let count = count();
    let mut out = format!(
        "# The accepted Okkama idioms ({count})

Catalogue revision `{}`. Idioms are design judgement, not rules of the
compiler (those are in `okkama agents language`). These short definitions are derived from the accepted texts:
`okkama agents idioms ID` prints the text itself with an example, a counterexample and exceptions.

1. Read all {} before you propose a design or a verdict.
2. Open every idiom that applies, or might, to the decision at hand.
3. Before you deliver, go through `okkama agents idioms --checklist` against the actual result.

Do not add a role, a view, a fake, a cache or a file to please an idiom: leaving sound code alone is a good outcome.
",
        field(manifest, "revision"),
        idioms.len()
    );
    for idiom in idioms {
        out.push_str(&format!("\n## {}\n\n{}\n", idiom.heading(), idiom.short));
    }
    out.push_str(&format!("\nEnd of the list: {count}.\n"));
    out
}

fn checklist_text(idioms: &[Idiom], manifest: &Value) -> String {
    let count = count();
    let mut out = format!(
        "# The accepted Okkama idioms: checklist ({count})

Catalogue revision `{}`. One question per idiom, for the last pass over the actual
result. It does not replace reading `okkama agents idioms` first; reopen a disputed one with `okkama agents idioms ID`.

Answer with evidence (a path, an observed result), with the reason why the idiom does not apply, or with \"not checked\".
Report the decisions that matter; only a full audit accounts for every ID. The checklists of `okkama agents design` and
`okkama agents layout` come on top where they apply.

",
        field(manifest, "revision")
    );
    for idiom in idioms {
        out.push_str(&format!("- [ ] **{}:** {}\n", idiom.heading(), idiom.question()));
    }
    out.push_str(&format!("\nEnd of the list: {count}.\n"));
    out
}

/// The accepted text and where it comes from, under `heading`.
fn accepted_part(heading: &str, idiom: &Idiom, manifest: &Value) -> String {
    let row = row(idiom, manifest);
    format!(
        "{heading}

Verbatim: `{source}` of {catalogue} at revision
`{revision}`, accepted by `{decision}`. {copyright}, {licence} License.
Its links are relative to the catalogue; `okkama agents idioms OI-NNN` prints a linked idiom.
{terminology}

---

{accepted}{end}",
        source = field(&row, "source"),
        catalogue = field(manifest, "catalogue"),
        revision = field(manifest, "revision"),
        decision = field(&row, "decision"),
        copyright = field(manifest, "copyright"),
        licence = field(manifest, "licence"),
        terminology = if idiom.accepted.split(|c: char| !c.is_alphabetic()).any(|word| matches!(word, "cap" | "caps" | "Cap" | "Caps")) {
            "The original term `cap` below means a view. Declare a view with `shows`.\n"
        } else {
            ""
        },
        accepted = idiom.accepted,
        end = if idiom.accepted.ends_with('\n') { "" } else { "\n" }
    )
}

/// `okkama agents idioms ID --accepted`.
fn accepted_text(idiom: &Idiom, manifest: &Value) -> String {
    accepted_part(&format!("# {} · accepted text", idiom.heading()), idiom, manifest)
}

/// The page of one idiom: the short definition, the guidance, then the accepted text and where it comes from.
fn page(idiom: &Idiom, manifest: &Value) -> String {
    let accepted = accepted_part("## Accepted text", idiom, manifest);
    let page = |start: usize, total: usize| {
        format!(
            "# {heading}

{short}

The accepted text starts at line {start} of {total}; it wins over the guidance before it, which is derived from it.
If your tool clips this page, `okkama agents idioms {id} --accepted` prints that text alone.

{guidance}

{accepted}",
            heading = idiom.heading(),
            short = idiom.short,
            id = idiom.id,
            guidance = idiom.guidance,
        )
    };
    // The numbers never change how many lines the page has.
    let total = page(0, 0).lines().count();
    page(total - idiom.accepted.lines().count() + 1, total)
}

fn row(idiom: &Idiom, manifest: &Value) -> Value {
    let rows = manifest["idioms"].as_array();
    rows.and_then(|rows| rows.iter().find(|row| row["id"] == idiom.id)).cloned().unwrap_or_default()
}

fn row_json(idiom: &Idiom, manifest: &Value) -> String {
    let row = row(idiom, manifest);
    format!(
        "{{\"id\":{},\"title\":{},\"ask\":{},\"references\":{{\"idioms\":{},\"checklists\":{},\"language\":{},\"style\":{}}},\
         \"source\":{},\"decision\":{},\"sha256\":{}}}",
        quote(idiom.id),
        quote(idiom.title),
        quote(idiom.question()),
        idiom.ids("Idioms"),
        idiom.ids("Checklists"),
        idiom.sections("Language"),
        idiom.sections("Style"),
        quote(&field(&row, "source")),
        quote(&field(&row, "decision")),
        quote(&field(&row, "sha256"))
    )
}
