//! `okkama agents` (#1190): the entry point for AI agents. Nobody but its authors knows Okkama, so the toolchain
//! itself teaches an agent the language: an entry page, the language reference (#1188), the style guide (#1189), the
//! workflow and the std map, the application design and project layout guides with their checklists (#1680), the
//! accepted idioms (#1730, `agents/idioms.rs`), the design evaluation guide (#1734, `agents/evaluate.rs`), the index
//! and the sections of every long guide (#1736, `agents/reading.rs`), plus `okkama agents init`, which writes a
//! project's AGENTS.md. The texts live in `docs/agents/` and are built into the binary, so they always describe this
//! very toolchain. Checklists are read out of the guides' Markdown.

mod evaluate;
mod idioms;
mod reading;

use crate::Outcome;
use reading::{Guide, kilobytes};
use std::path::{Path, PathBuf};

const LANGUAGE: &str = include_str!("../../../../docs/agents/language.md");
const STYLE: &str = include_str!("../../../../docs/agents/style.md");
const WORKFLOW: &str = include_str!("../../../../docs/agents/workflow.md");

const STD_LOOKUP: &str = "Check builtins and std before writing a custom helper. Before proposing an extension to Okkama or its standard library, show the simplest existing solution and explain precisely where it falls short. Apply the same check when reviewing an extension. See `okkama agents workflow 8`.";

const DESIGN: &str = include_str!("../../../../docs/agents/design.md");
const LAYOUT: &str = include_str!("../../../../docs/agents/layout.md");

/// The guides that have checklists: the section name, its text and the prefix of its checklist IDs.
const GUIDES: [(&str, &str, &str); 2] = [("design", DESIGN, "AD-"), ("layout", LAYOUT, "PL-")];

/// The guides that have an index and numbered sections (std: named groups).
const GUIDE_NAMES: [&str; 7] = ["language", "style", "workflow", "std", "design", "layout", "evaluate"];

const SECTIONS: &str = "language, style, workflow, std, design, layout, idioms, evaluate or init";

/// The line `okkama agents init` stamps into what it writes; `--check` reads the version back.
const STAMP: &str = "<!-- written by `okkama agents init`, okkama ";

pub(crate) const HELP: &str = "okkama agents — the entry point for AI agents

USAGE:
    okkama agents [SECTION] [--format markdown|json]
    okkama agents SECTION --index [--format markdown|json]
    okkama agents SECTION N | N.M | A-B [--format markdown|json]
    okkama agents idioms|design|layout [ID | --checklist] [--format markdown|json]
    okkama agents idioms ID --accepted [--format markdown|json]
    okkama agents evaluate [PART | ID | --checklist] [--format markdown|json]
    okkama agents init [DIR] [--claude] [--force]
    okkama agents init [DIR] --check [--claude]

SECTIONS:
    (none)      The entry page: what Okkama is, what to read for which task,
                the workflow, where std lives, how to look things up
    language    The language: syntax, semantics, types, errors, resources,
                with an example per rule
    style       How Okkama constructs are written: what is allowed, what is
                not, and why
    workflow    The commands an agent uses, how to read their output, Blade
                projects and how to run every test
    std         Every public std module with its one-line summary
    design      Application design: client promises, ownership, contracts,
                effects, failures, fakes, evidence (checklists AD-01..AD-09)
    layout      Project layout: files, directories and modules, dependencies,
                tests and delivery (checklists PL-01..PL-08)
    idioms      The accepted idioms (OI-NNN), all of them in one pass: a short
                definition, when it applies, the question to ask, its limit
    evaluate    How to evaluate or compare designs, only on an explicit request:
                protocol, scores for the idioms and ten properties, report

READING A LONG GUIDE:
    language, style, evaluate, design, layout and std print 30 to 90 KB, more
    than many tools show of one command. --index prints a guide's sections
    with their sizes and the steps to read it in: each prints at most 24 KiB
    and ends with the command of the next one. Run one command per tool call.
        okkama agents language --index
        okkama agents language 0-2      sections 0 (the introduction) to 2
        okkama agents style 1.2         one part of a section
        okkama agents std http          one group of std's modules
    A module of std is found faster: `okkama man -k QUERY`, `okkama man MODULE`.
    workflow is short, idioms prints all 18 in one step: read it in full.

Before you propose a design or a verdict (design, coding, refactoring, tests,
module boundaries, review), read `okkama agents idioms` in full, then open the
ones that apply with their ID. A trivial edit needs only the workflow if it adds no custom helper and proposes no extension.
A request for a review alone changes nothing and runs nothing of the project:
`okkama agents workflow 0` says which commands it may use.

design and layout also take an ID, which prints the section that holds that
checklist, or --checklist, which prints the checklists alone. idioms takes an
ID, which prints the accepted text with an example and exceptions
(--accepted: that text alone), or --checklist, one question per idiom for the
last pass before delivery.

evaluate prints the review method and nothing else: you read the code and give
the scores. It takes a PART (protocol, evidence, idioms, design, scoring,
calibration, report), an ID (D-04, OI-013: how to score it), or --checklist.
Ordinary coding and refactoring need no numerical report.

init writes AGENTS.md into DIR (default: the current directory): what to read
and run, stamped with this okkama's version. --claude also writes CLAUDE.md
pointing to it. An existing file is kept unless --force; --check reports a
missing file, one written by another version and one whose text differs from
what this okkama writes (exit 1), of CLAUDE.md too when it was written by init
or --claude is given. Lines of your own after the written text are fine, but
--force replaces the whole file: save them first.
";

pub(crate) fn command(args: &[String], stdlib: &Path) -> Outcome {
    let mut json = false;
    let mut positional = Vec::new();
    let (mut force, mut claude, mut check, mut checklist, mut index, mut accepted) = (false, false, false, false, false, false);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "-h" | "--help" => return Outcome::success(HELP.to_string()),
            "--force" => force = true,
            "--claude" => claude = true,
            "--check" => check = true,
            "--checklist" => checklist = true,
            "--index" => index = true,
            "--accepted" => accepted = true,
            "--format" => match rest.next().map(String::as_str) {
                Some("markdown" | "md" | "text") => json = false,
                Some("json") => json = true,
                _ => return Outcome::usage("--format needs markdown or json"),
            },
            other if other.starts_with('-') => return Outcome::usage(&format!("unknown option `{other}` for `okkama agents`")),
            other => positional.push(other.to_string()),
        }
    }
    let section = positional.first().map(String::as_str);
    let rest = &positional[1.min(positional.len())..];
    if section != Some("init") && (force || claude || check) {
        return Outcome::usage("--force, --claude and --check go with `okkama agents init`");
    }
    if checklist && !matches!(section, Some("idioms" | "evaluate")) && !GUIDES.iter().any(|(name, ..)| section == Some(*name)) {
        return Outcome::usage("--checklist goes with `okkama agents idioms`, `design`, `layout` or `evaluate`");
    }
    if accepted && (section != Some("idioms") || rest.len() != 1 || checklist || index) {
        return Outcome::usage("--accepted goes with one idiom: `okkama agents idioms OI-013 --accepted`");
    }
    if index {
        return match (section, rest) {
            (Some("idioms"), _) => Outcome::usage("the idioms need no index: run `okkama agents idioms`, all of them in one step"),
            (Some(name), []) if !checklist => match long_guide(name, stdlib) {
                Some(found) => found.map_or_else(|failure| failure, |text| reading(name, &text).index(json)),
                None => Outcome::usage("--index goes with one of the guides: language, style, workflow, std, design, layout or evaluate"),
            },
            (Some(name), _) if long_guide(name, stdlib).is_some() => {
                Outcome::usage(&format!("--index covers the whole guide: run `okkama agents {name} --index`"))
            }
            _ => Outcome::usage("--index goes with one of the guides: language, style, workflow, std, design, layout or evaluate"),
        };
    }
    match (section, rest) {
        (None, []) if json => Outcome::success(entry_json(stdlib)),
        (None, []) => Outcome::success(entry(stdlib)),
        // `3`, `3.5`, `3-3.10`: a section by its number, in every guide the same way.
        (Some(name), [selector]) if name != "init" && !checklist && is_number(selector) && name != "idioms" => {
            match long_guide(name, stdlib) {
                Some(found) => found.map_or_else(|failure| failure, |text| reading(name, &text).view(selector, json)),
                None => Outcome::usage(&wrong_section(name, rest)),
            }
        }
        (Some(name @ ("language" | "style" | "workflow" | "std")), []) => match long_guide(name, stdlib).expect("a guide") {
            Ok(text) if json => Outcome::success(section_json(name, &reading(name, &text).fields(), "", &text)),
            Ok(text) => Outcome::success(text),
            Err(failure) => failure,
        },
        (Some(name @ ("language" | "style" | "workflow" | "std")), [selector])
            if guide_of(selector).is_none() && idioms::reserved(selector).is_none() =>
        {
            match long_guide(name, stdlib).expect("a guide") {
                Ok(text) => reading(name, &text).view(selector, json),
                Err(failure) => failure,
            }
        }
        (Some(name @ ("design" | "layout")), rest) if rest.len() <= 1 => {
            guide(name, rest.first().map(String::as_str), checklist, json)
        }
        (Some("idioms"), rest) if rest.len() <= 1 => idioms::view(rest.first().map(String::as_str), checklist, accepted, json),
        (Some("evaluate"), rest) if rest.len() <= 1 => evaluate::view(rest.first().map(String::as_str), checklist, json),
        (Some("init"), dirs) if dirs.len() <= 1 => {
            if json {
                return Outcome::usage("init writes files; --format does not apply");
            }
            if check && force {
                return Outcome::usage("--check changes nothing; --force does not apply to it");
            }
            let dir = dirs.first().map_or_else(|| PathBuf::from("."), PathBuf::from);
            if check { init_check(&dir, claude) } else { init(&dir, force, claude) }
        }
        (Some(other), rest) => Outcome::usage(&wrong_section(other, rest)),
        _ => Outcome::usage("okkama agents takes one section (init takes one directory)"),
    }
}

/// The text of a guide `--index` and the section numbers work with; std's map is made from its index. None: no such guide.
fn long_guide(name: &str, stdlib: &Path) -> Option<Result<String, Outcome>> {
    Some(Ok(match name {
        "language" => LANGUAGE.to_string(),
        "style" => STYLE.to_string(),
        "workflow" => WORKFLOW.to_string(),
        "design" => DESIGN.to_string(),
        "layout" => LAYOUT.to_string(),
        "evaluate" => evaluate::EVALUATE.to_string(),
        "std" => match crate::man::std_public_index() {
            Ok(index) => std_map(&index, stdlib),
            Err(message) => return Some(Err(Outcome::failure(format!("okkama agents: {message}\n"), crate::EXIT_DIAGNOSTICS))),
        },
        _ => return None,
    }))
}

/// How to read the guide `name` in pieces.
fn reading<'a>(name: &'a str, text: &'a str) -> Guide<'a> {
    let advice = match name {
        "language" => "Sections 1 to 8 are what to read before writing code; section 9 is a grammar to look things up in.",
        "style" => "Section 13 is the whole guide as a checklist; sections 1 to 11 have the reasons and the examples.",
        "workflow" => "Section 0 says how a change differs from a review.",
        "design" | "layout" => "An ID prints the section that holds that checklist, `--checklist` all the checklists.",
        "evaluate" => "It is for an explicit request to evaluate or compare designs.",
        _ => {
            "It is not for reading through: `okkama man -k QUERY` searches std, `okkama man MODULE` prints a module's page, \
             and a group below lists the modules of one area."
        }
    };
    if name == "std" {
        return Guide::grouped(name, text, advice);
    }
    let named = if name == "evaluate" { evaluate::named } else { |_: &str, _: &str| None };
    Guide::numbered(name, text, advice, named)
}

/// Whether an argument asks for a section by its number.
fn is_number(what: &str) -> bool {
    what.starts_with(|c: char| c.is_ascii_digit())
}

/// Why a command line that names no view is refused, with the command that was probably meant.
fn wrong_section(section: &str, rest: &[String]) -> String {
    if let Some(guide) = guide_of(section) {
        let kind = match guide {
            "idioms" => "an idiom",
            "evaluate" => "a design property",
            _ => "a checklist",
        };
        return format!("`{section}` is {kind}, not a section: run `okkama agents {guide} {section}`");
    }
    if let Some(message) = idioms::reserved(section) {
        return message;
    }
    if !matches!(section, "language" | "style" | "workflow" | "std" | "design" | "layout" | "idioms" | "evaluate" | "init") {
        return format!("unknown section `{section}`: {SECTIONS}");
    }
    if let Some((id, guide)) = rest.iter().find_map(|id| Some((id, guide_of(id)?)))
        && !matches!(section, "design" | "layout" | "idioms" | "evaluate" | "init")
    {
        return format!("`okkama agents {section}` takes no ID: run `okkama agents {guide} {id}`");
    }
    "okkama agents takes one section, then at most one number, name or ID (init one directory)".to_string()
}

/// The section that has the checklist, the idiom or the design property `id`.
fn guide_of(id: &str) -> Option<&'static str> {
    let guide = GUIDES.iter().find(|(_, text, _)| checklists(text).iter().any(|(found, _)| *found == id)).map(|(name, ..)| *name);
    guide.or_else(|| idioms::has(id).then_some("idioms")).or_else(|| evaluate::has_property(id).then_some("evaluate"))
}

/// `before` stands where a clipped output still shows it, `fields` after the text.
fn section_json(name: &str, before: &str, fields: &str, text: &str) -> String {
    format!("{{\"section\":{},{before}\"markdown\":{}{fields}}}\n", quote(name), quote(text))
}

fn section_outcome(json: bool, name: &str, fields: &str, text: &str) -> Outcome {
    if json {
        Outcome::success(section_json(name, "", fields, text))
    } else {
        Outcome::success(text.to_string())
    }
}

/// A view of design or layout: the whole guide, its checklists, or the section of one checklist.
fn guide(name: &str, id: Option<&str>, only_checklists: bool, json: bool) -> Outcome {
    let (_, text, prefix) = GUIDES.iter().find(|(guide, ..)| *guide == name).expect("a guide");
    let lists = checklists(text);
    let ids = format!(",\"checklists\":{}", quote_all(lists.iter().map(|(id, _)| *id)));
    let Some(id) = id else {
        if only_checklists {
            let mut out = format!("{} — checklists\n\n", title(text));
            out.push_str(&format!("`okkama agents {name} {prefix}NN` prints the section behind a checklist.\n\n"));
            for part in sections(text) {
                if part.starts_with("## How to apply the checklists") {
                    out.push_str(part);
                }
            }
            for (_, block) in &lists {
                out.push_str(block);
            }
            return section_outcome(json, name, &format!(",\"view\":\"checklist\"{ids}"), &out);
        }
        if json {
            return Outcome::success(section_json(name, &reading(name, text).fields(), &ids, text));
        }
        return Outcome::success(text.to_string());
    };
    if only_checklists {
        return Outcome::usage(&format!("`okkama agents {name} {id}` already holds its checklist; drop the ID or --checklist"));
    }
    let Some(section) = sections(text).into_iter().find(|part| checklists(part).iter().any(|(found, _)| *found == id)) else {
        return Outcome::usage(&match guide_of(id) {
            Some("idioms") => format!("`{id}` is an idiom: run `okkama agents idioms {id}`"),
            Some(other) => format!("`{id}` belongs to the {other} guide: run `okkama agents {other} {id}`"),
            None => idioms::reserved(id).unwrap_or_else(|| format!(
                "unknown checklist `{id}`: `okkama agents {name}` has {}; `okkama agents {name} --index` lists the sections",
                lists.iter().map(|(id, _)| *id).collect::<Vec<_>>().join(", ")
            )),
        });
    };
    let out = format!("{}\n\n{section}", title(text));
    section_outcome(json, name, &format!(",\"id\":{}", quote(id)), &out)
}

/// The guide's first line, its `# ` heading.
fn title(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

/// The `## ` sections of a guide, each with its heading; a thematic break ends the last one.
fn sections(text: &str) -> Vec<&str> {
    parts(text, |line| line.starts_with("## "), |line| line.starts_with("## ") || line == "---")
}

/// The checklists of a guide or of one of its sections: `### Checklist ID · Title` up to the next heading.
fn checklists(text: &str) -> Vec<(&str, &str)> {
    let heading = "### Checklist ";
    let ends = |line: &str| line.starts_with("## ") || line.starts_with("### ") || line == "---";
    parts(text, |line| line.starts_with(heading), ends)
        .into_iter()
        .filter_map(|block| Some((block.strip_prefix(heading)?.split_whitespace().next()?, block)))
        .collect()
}

/// The stretches of `text` that begin at a line `starts` accepts and end before the next line `ends` accepts. A line
/// of a code block is neither.
fn parts(text: &str, starts: impl Fn(&str) -> bool, ends: impl Fn(&str) -> bool) -> Vec<&str> {
    let mut found = Vec::new();
    let mut open = None;
    for (offset, line, code) in fenced(text) {
        if !code
            && ends(line)
            && let Some(start) = open.take()
        {
            found.push(&text[start..offset]);
        }
        if !code && starts(line) {
            open = Some(offset);
        }
    }
    if let Some(start) = open {
        found.push(&text[start..]);
    }
    found
}

/// The lines of a Markdown text: where each starts, its text, and whether it belongs to a fenced code block. A fence
/// closes with at least as many of the characters that opened it.
fn fenced(text: &str) -> impl Iterator<Item = (usize, &str, bool)> {
    let mut offset = 0;
    let mut fence: Option<&str> = None;
    text.split_inclusive('\n').map(move |line| {
        let start = offset;
        offset += line.len();
        let bare = line.trim_end();
        let inner = bare.trim_start();
        let marks = &inner[..inner.len() - inner.trim_start_matches(['`', '~']).len()];
        let code = match fence {
            Some(open) => {
                if inner == marks && marks.starts_with(open) {
                    fence = None;
                }
                true
            }
            None if marks.starts_with("```") || marks.starts_with("~~~") => {
                fence = Some(marks);
                true
            }
            None => false,
        };
        (start, bare, code)
    })
}

/// What the files of `init` are stamped with: they are of a release, or of the whole unstable line, where every build
/// has a version of its own.
fn stamp() -> &'static str {
    okkama_build_info::LINE
}

/// The first command of a guide and how much there is: `okkama agents language 0-2`, `step 1 of 6, 91 KB`.
fn start(name: &str, text: &str) -> (String, String) {
    reading(name, text).start()
}

/// The entry page, about one screen.
fn entry(stdlib: &Path) -> String {
    let line = |name: &str, text: &str, what: &str| {
        let (command, size) = start(name, text);
        format!("    {command:<30}{size}: {what}\n")
    };
    format!(
        "# Okkama for AI agents (okkama {version})

Okkama is a statically typed, object-oriented language: immutable objects that answer by behaviour, roles
instead of inheritance, no null, typed failures, resources with an owner and a `destroy`, async with structured
concurrency. Programs run on Sparrow (a JIT). It is new: do not guess its syntax from other languages.

The guides are long, and a tool may show only the start of an output. Run one command per tool call, without a
filter. A guide comes in steps of at most 24 KiB; each step ends with the command of the next one. For the steps, the
sections and their sizes add --index (`okkama agents language --index`); `okkama agents style 1.2` prints one section.

## First: a change or a review?

A request to write, change or fix code: read on, then use the edit loop below. A request to review, explain, compare
or evaluate is read-only: change nothing, run nothing of the project, and do not fix what you find unless asked. Read
the sources from the project's entry files and their clients, with these guides and `okkama man`.

    okkama agents workflow 0      which commands a review may use: `blade check` and `blade test` may write files

## Read before writing code

{language}{workflow}
## Before you propose a design or a verdict

Any substantive task: design, coding, refactoring, tests, module boundaries, review.

    okkama agents idioms          all accepted idioms ({count}) in one pass, {idioms}: read it in full
    okkama agents idioms OI-013   open each one that applies, or might: text, example, exceptions

## Then by task

{style}{design}{layout}    okkama agents std --index     the std map by groups (`okkama agents std http`); to find a module: okkama man -k QUERY

{STD_LOOKUP}

A trivial edit needs only the workflow if it adds no custom helper and proposes no extension. Before you deliver a substantive change or a review:

    okkama agents idioms --checklist        one question per idiom, against the actual result
    okkama agents design --checklist        (one of them: okkama agents design AD-06)
    okkama agents layout --checklist        (one of them: okkama agents layout PL-03)

Only for an explicit request to evaluate or compare designs; other work needs no numerical report:

{evaluate}
    okkama agents init [DIR]      write AGENTS.md for a project (--claude: CLAUDE.md too)

## The edit loop, after every change

    okkama check FILE.ok          every compile-time error, with its place
    okkama fmt -w FILE.ok         the canonical layout (always run it; it rewrites the file)
    okkama lint FILE.ok           errors and warnings to fix, notes to answer
    okkama run -t FILE.ok         the `test` blocks of this file, not of the modules it imports
    okkama run FILE.ok [ARGS]     run `main`

## Looking things up

    okkama man                    every std module with its summary
    okkama man MODULE [NAME]      a module, or one declaration (NAME.ACTION for an action)
    okkama man -k QUERY           search std's documentation

std is in {std}.
",
        version = okkama_build_info::VERSION,
        language = line("language", LANGUAGE, "syntax and semantics, an example per rule (sections 1-8)"),
        workflow = line("workflow", WORKFLOW, "the commands, Blade projects, how to run every test"),
        count = idioms::count(),
        idioms = kilobytes(idioms::size()),
        style = line("style", STYLE, "writing or changing code: allowed, not allowed, why"),
        design = line("design", DESIGN, "changing behaviour: objects, contracts, effects, failures, tests"),
        layout = line("layout", LAYOUT, "adding, moving or splitting files and modules"),
        evaluate = line("evaluate", evaluate::EVALUATE, "how to review and score a design (one card: okkama agents evaluate D-04)"),
        std = stdlib.display()
    )
}

fn entry_json(stdlib: &Path) -> String {
    let reading = GUIDE_NAMES
        .iter()
        .filter_map(|name| Some((name, long_guide(name, stdlib)?.ok()?)))
        .map(|(name, text)| reading(name, &text).discovery())
        .collect::<Vec<_>>()
        .join(",");
    let checklist_ids = GUIDES
        .iter()
        .map(|(name, text, _)| format!("{}:{}", quote(name), quote_all(checklists(text).iter().map(|(id, _)| *id))))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"okkama\":{},\"std\":{},\"sections\":[\"language\",\"style\",\"workflow\",\"std\",\"design\",\"layout\",\"idioms\",\"evaluate\"],\"entry\":{},\"checklists\":{{{checklist_ids}}},\"idioms\":{},\"evaluate\":{},\"reading\":{{{reading}}}}}\n",
        quote(okkama_build_info::VERSION),
        quote(&stdlib.display().to_string()),
        quote(&entry(stdlib)),
        idioms::discovery(),
        evaluate::discovery()
    )
}

/// The std map: where std is, how to read a page, then the index.
fn std_map(index: &str, stdlib: &Path) -> String {
    format!(
        "# The Okkama standard library (okkama {})

This map is {} long and need not be read through. `okkama man -k QUERY` searches std, `okkama man MODULE` prints a
module's page, `okkama agents std --index` lists the groups below and `okkama agents std http` prints one of them.

std is in {}. Import a module with `import \"PATH\" take NAME, NAME;` and read its page with `okkama man PATH`
(one declaration: `okkama man PATH NAME`). Prefer std to writing your own: it covers text, collections, time,
files, processes, networking, HTTP and the web, databases, encodings, compression, cryptography and testing.
std's own modules (`…/internal/…` and `runtime/…`) are left out: do not import them.

{}",
        okkama_build_info::VERSION,
        kilobytes(index.len()),
        stdlib.display(),
        // The index's own title is the page's.
        index.trim_start_matches("# Okkama standard library\n").trim_start()
    )
}

/// The AGENTS.md `init` writes. How the work differs from a review comes before the edit loop (#1736).
fn agents_md() -> String {
    format!(
        "{STAMP}{version} -->
# Working on this Okkama project

This project is written in Okkama, a new language: do not infer its syntax or idioms from other languages.
The installed toolchain teaches it, offline (`okkama agents` is the entry page). The guides are long: `--index` lists a
guide's steps, each fits one tool call and names the next. Run one command per call; a clipped text was not read.

## First: a change or a review?

- **Asked to write, change or fix code:** follow the whole file.
- **Asked to review, explain, compare or evaluate only:** change nothing and run nothing of the project; that request
  is no permission to fix what you find. Read the sources from the entry files `blade.toml` names and their clients,
  with `okkama agents` and `okkama man`. If tools are allowed, `okkama check`, `okkama lint` and `okkama fmt --check`
  only read. `okkama fmt -w` and `okkama agents init` write; `blade check` and `blade test` run generators that may
  write; `run`, `run -t` and builds execute the project. The table is in `okkama agents workflow 0`.

## Read before writing code

- `okkama agents language` — syntax and semantics: read the steps of `okkama agents language --index` in order;
- `okkama agents workflow` — the commands, Blade projects, how to run every test.

Before you propose a design or a verdict (design, coding, refactoring, tests, module boundaries, review), read
`okkama agents idioms` in full, then open those that apply: `okkama agents idioms OI-NNN`.

## Then by task

- writing or changing code: `okkama agents style`;
- changing behaviour (objects, contracts, effects, failures, tests): `okkama agents design`;
- adding, moving or splitting files and modules: `okkama agents layout`;
- using the standard library: `okkama man -k QUERY`, `okkama man MODULE [NAME]`; `okkama agents std --index` is the map.

{STD_LOOKUP}

A trivial edit needs only the workflow if it adds no custom helper and proposes no extension. `okkama agents evaluate` is only for an explicit request to evaluate or compare designs.

## Every change (not in a review)

1. `okkama check FILE.ok` until no error is left.
2. `okkama fmt -w FILE.ok`.
3. `okkama lint FILE.ok`: fix errors and warnings (exit status 1). A note is a question: answer it, then keep the code or
   change it (notes alone exit 0).
4. `okkama run -t FILE.ok` for every module that has tests: it runs the named file's tests, not those of the
   modules it imports, and neither does `blade test`.

## Before you deliver

- any substantive change or review: go through `okkama agents idioms --checklist`;
- a change of behaviour: go through `okkama agents design --checklist`;
- a change of files or modules: go through `okkama agents layout --checklist`.

## Rules of thumb

- Objects answer by behaviour: a client gets the value it was promised, never the parts to make the object's decision.
- Values are immutable (a change is a successor).
- Roles, not inheritance; small objects; errors are enums of your own, never sentinel values.
- No free functions, no `while`, no `+=`.

This file was written by okkama {version}; `okkama agents init --check` tells whether it is current.
",
        version = stamp()
    )
}

fn claude_md() -> String {
    format!(
        "{STAMP}{} -->\nRead AGENTS.md first: it says how to work on this Okkama project, and what a request for a review alone forbids.\nThe commands and the tests are in `okkama agents workflow`.\nBefore you propose a design or a verdict, read `okkama agents idioms` in full.\n",
        stamp()
    )
}

fn init(dir: &Path, force: bool, claude: bool) -> Outcome {
    if !dir.is_dir() {
        return Outcome::failure(format!("okkama agents init: {} is not a directory\n", dir.display()), crate::EXIT_DIAGNOSTICS);
    }
    let mut files = vec![("AGENTS.md", agents_md())];
    if claude {
        files.push(("CLAUDE.md", claude_md()));
    }
    // Nothing is written unless every file may be.
    for (name, _) in &files {
        let path = dir.join(name);
        if path.exists() && !force {
            return Outcome::failure(
                format!("okkama agents init: {} exists; --force replaces it\n", path.display()),
                crate::EXIT_DIAGNOSTICS,
            );
        }
    }
    let mut written = String::new();
    for (name, text) in files {
        let path = dir.join(name);
        if let Err(error) = std::fs::write(&path, text) {
            return Outcome::failure(format!("okkama agents init: {}: {error}\n", path.display()), crate::EXIT_DIAGNOSTICS);
        }
        written.push_str(&format!("wrote {}\n", path.display()));
    }
    Outcome::success(written)
}

/// `--check`: AGENTS.md, and CLAUDE.md when it is asked for or was written by `init`.
fn init_check(dir: &Path, claude: bool) -> Outcome {
    let mut report = match current(&dir.join("AGENTS.md"), &agents_md()) {
        Ok(line) => line,
        Err(line) => return Outcome::failure(line, crate::EXIT_DIAGNOSTICS),
    };
    let path = dir.join("CLAUDE.md");
    if claude || std::fs::read_to_string(&path).is_ok_and(|text| text.starts_with(STAMP)) {
        match current(&path, &claude_md()) {
            Ok(line) => report.push_str(&line),
            Err(line) => return Outcome::failure(line, crate::EXIT_DIAGNOSTICS),
        }
    }
    Outcome::success(report)
}

/// Whether `path` holds what `init` of this very build writes, `fresh`, perhaps with lines of the user's own after it.
/// Two builds may carry one stamp, so an equal one is not enough (#1730).
fn current(path: &Path, fresh: &str) -> Result<String, String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Err(format!("{}: missing; run `okkama agents init`\n", path.display()));
    };
    let refresh = if path.ends_with("CLAUDE.md") { "okkama agents init --claude --force" } else { "okkama agents init --force" };
    let written = text.lines().next().and_then(|line| line.strip_prefix(STAMP)).and_then(|rest| rest.strip_suffix(" -->"));
    match written {
        Some(found) if found == stamp() && !text.replace("\r\n", "\n").starts_with(fresh) => Err(format!(
            "{}: stamped okkama {found}, but its text is not what this build writes: an earlier build of {found} wrote it, or it \
             was edited; save lines of your own, then run `{refresh}`\n",
            path.display()
        )),
        Some(found) if found == stamp() => Ok(format!("{}: current (okkama {found})\n", path.display())),
        Some(found) => Err(format!(
            "{}: written by okkama {found}, this is okkama {}; run `{refresh}`\n",
            path.display(),
            stamp()
        )),
        None => Err(format!("{}: not written by `okkama agents init`; leave it, or replace it with --force\n", path.display())),
    }
}

/// A JSON array of strings.
fn quote_all<'a>(texts: impl Iterator<Item = &'a str>) -> String {
    format!("[{}]", texts.map(quote).collect::<Vec<_>>().join(","))
}

/// A JSON string.
fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\u{0}'..='\u{1f}' => out.push_str(&format!("\\u{:04x}", character as u32)),
            _ => out.push(character),
        }
    }
    out.push('"');
    out
}
