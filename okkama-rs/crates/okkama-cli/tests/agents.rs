//! #1190, #1680: `okkama agents`, the entry point for AI agents. `okkama help` points to it; it prints the entry
//! page, the language reference, the style guide, the workflow, the std map and the design and layout guides with
//! their checklists, all built into this binary; `init` writes a project's AGENTS.md (and CLAUDE.md), never over an
//! existing file without `--force`, and `--check` tells a current file from a stale or foreign one.
mod tree;

fn agents(args: &[&str]) -> (Option<i32>, String, String) {
    let output = tree::okkama().arg("agents").args(args).output().unwrap();
    (output.status.code(), String::from_utf8_lossy(&output.stdout).into_owned(), String::from_utf8_lossy(&output.stderr).into_owned())
}

#[test]
fn help_points_agents_to_the_agents_command() {
    let output = tree::okkama().arg("help").output().unwrap();
    let help = String::from_utf8_lossy(&output.stdout);
    let first = help.lines().find(|line| line.contains("AI agents")).expect("an agents line");
    assert!(first.contains("okkama agents"), "{first}");
    assert!(help.contains("\n    agents    For AI agents"), "{help}");
    let page = tree::okkama().args(["help", "agents"]).output().unwrap();
    assert!(String::from_utf8_lossy(&page.stdout).starts_with("okkama agents — the entry point for AI agents"));
}

#[test]
fn the_entry_page_names_the_workflow_std_and_every_section() {
    let (code, page, _) = agents(&[]);
    assert_eq!(code, Some(0));
    assert!(page.starts_with(&format!("# Okkama for AI agents (okkama {})", okkama_build_info::VERSION)), "{page}");
    for needle in ["okkama check", "okkama fmt -w", "okkama lint", "okkama run -t", "okkama man -k"] {
        assert!(page.contains(needle), "{needle}: {page}");
    }
    assert!(page.contains(&tree::std_dir().display().to_string()), "the std directory: {page}");
    for section in ["language", "style", "workflow", "std", "design", "layout", "idioms", "evaluate", "init"] {
        assert!(page.contains(&format!("okkama agents {section}")), "{section}: {page}");
    }
    let (code, json, _) = agents(&["--format", "json"]);
    assert_eq!(code, Some(0));
    assert!(json.starts_with(&format!("{{\"okkama\":\"{}\"", okkama_build_info::VERSION)), "{json}");
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["sections"], serde_json::json!(["language", "style", "workflow", "std", "design", "layout", "idioms", "evaluate"]));
    assert_eq!(json["checklists"]["design"], serde_json::json!(ids("AD", 9)));
    assert_eq!(json["checklists"]["layout"], serde_json::json!(ids("PL", 8)));
    // Every section the list names, and every checklist, is there to be read.
    for section in json["sections"].as_array().unwrap() {
        let (code, _, err) = agents(&[section.as_str().unwrap()]);
        assert_eq!(code, Some(0), "{err}");
    }
}

#[test]
fn both_entry_points_require_existing_solutions_before_extensions() {
    let dir = std::env::temp_dir().join(format!("okkama-agents-std-lookup-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let (code, _, err) = agents(&["init", dir.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{err}");
    let written = std::fs::read_to_string(dir.join("AGENTS.md")).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();

    let (code, page, err) = agents(&[]);
    assert_eq!(code, Some(0), "{err}");
    for text in [&page, &written] {
        assert!(text.len() < 24 * 1024, "{} bytes", text.len());
        for needle in [
            "Check builtins and std before writing a custom helper",
            "Before proposing an extension",
            "show the simplest existing solution",
            "Apply the same check when reviewing an extension",
            "proposes no extension",
            "`okkama agents workflow 8`",
        ] {
            assert!(text.contains(needle), "{needle}: {text}");
        }
    }

    let (code, workflow, err) = agents(&["workflow", "8"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(workflow.len() <= 24 * 1024);
    for needle in [
        "`okkama --version`",
        "`okkama env`",
        "`okkama agents language --index`",
        "`okkama agents std --index`",
        "`okkama man -k QUERY`",
        "`okkama man MODULE [NAME]`",
        "show it and stop",
        "name the exact",
        "Reviewers apply the same criterion",
    ] {
        assert!(workflow.contains(needle), "{needle}: {workflow}");
    }
}

fn ids(prefix: &str, count: u32) -> Vec<String> {
    (1..=count).map(|number| format!("{prefix}-{number:02}")).collect()
}

fn json(args: &[&str]) -> serde_json::Value {
    let (code, out, err) = agents(&[args, &["--format", "json"]].concat());
    assert_eq!(code, Some(0), "{args:?}: {err}");
    serde_json::from_str(&out).unwrap()
}

#[test]
fn the_full_guide_the_checklists_and_each_id_agree() {
    for (name, prefix, count, source) in [
        ("design", "AD", 9, include_str!("../../../../docs/agents/design.md")),
        ("layout", "PL", 8, include_str!("../../../../docs/agents/layout.md")),
    ] {
        let (code, full, _) = agents(&[name]);
        assert_eq!(code, Some(0));
        assert_eq!(full, source, "{name} is embedded whole");
        let (code, lists, _) = agents(&[name, "--checklist"]);
        assert_eq!(code, Some(0));
        assert!(lists.contains("## How to apply the checklists"), "{lists}");
        // The IDs are unique and complete, in order.
        let headings: Vec<&str> = full
            .lines()
            .filter_map(|line| line.strip_prefix("### Checklist "))
            .map(|rest| rest.split_whitespace().next().unwrap())
            .collect();
        assert_eq!(headings, ids(prefix, count), "{name}");
        assert_eq!(json(&[name])["checklists"], serde_json::json!(headings));
        assert_eq!(json(&[name])["markdown"], full.as_str());
        let view = json(&[name, "--checklist"]);
        assert_eq!((view["view"].as_str(), view["markdown"].as_str()), (Some("checklist"), Some(lists.as_str())));
        let mut boxes = 0;
        for id in &headings {
            let (code, section, _) = agents(&[name, id]);
            assert_eq!(code, Some(0), "{id}");
            let body = section.split_once("\n\n").unwrap().1;
            assert!(body.starts_with("## ") && full.contains(body), "{id} is a whole section: {section}");
            assert_eq!(body.matches("\n## ").count(), 0, "{id} is one section");
            assert_eq!(body.matches("### Checklist ").count(), 1, "{id}: {section}");
            let block = &body[body.find(&format!("### Checklist {id} ")).expect("its checklist")..];
            let block: Vec<&str> =
                block.lines().skip(1).skip_while(|line| line.is_empty()).take_while(|line| line.starts_with("- [ ] ")).collect();
            assert!(!block.is_empty(), "{id}");
            for line in &block {
                assert!(lists.contains(line), "{id} in --checklist: {line}");
            }
            boxes += block.len();
            let found = json(&[name, id]);
            assert_eq!((found["id"].as_str(), found["markdown"].as_str()), (Some(*id), Some(section.as_str())));
        }
        assert_eq!(lists.matches("\n- [ ] ").count(), boxes, "{name}: no checklist item is lost or added");
    }
    // The stopping criteria travel with the last checklist of design.
    let (_, last, _) = agents(&["design", "AD-09"]);
    assert!(last.contains("### When to end the review") && last.contains("probabilistic"), "{last}");
}

/// #1732, #1789: design v0.8. Every section names its idioms, the nine together all the accepted ones and no other.
#[test]
fn the_design_guide_names_every_accepted_idiom() {
    const ACCEPTED: [&str; 18] = [
        "OI-001", "OI-002", "OI-003", "OI-004", "OI-007", "OI-009", "OI-013", "OI-014", "OI-028", "OI-029", "OI-033", "OI-036",
        "OI-038", "OI-055", "OI-060", "OI-061", "OI-064", "OI-065",
    ];
    // The IDs written in a text; `OI-NNN` stands for any of them.
    fn idioms(text: &str) -> std::collections::BTreeSet<&str> {
        let id = |at: usize| text[at..].split(|c: char| !c.is_ascii_alphanumeric() && c != '-').next().unwrap();
        text.match_indices("OI-").map(|(at, _)| id(at)).filter(|id| *id != "OI-NNN").collect()
    }
    let accepted: std::collections::BTreeSet<&str> = ACCEPTED.into();
    let (code, full, _) = agents(&["design"]);
    assert_eq!(code, Some(0));
    assert!(full.starts_with("# Okkama application design (v0.8)\n"), "{full}");
    assert_eq!(idioms(&full), accepted, "the guide names the accepted idioms and no other");
    for command in ["okkama agents idioms`", "okkama agents idioms OI-013`", "okkama agents idioms --checklist`"] {
        assert!(full.contains(command), "{command}");
    }
    let (code, lists, _) = agents(&["design", "--checklist"]);
    assert_eq!(code, Some(0));
    let headings = |text: &str| -> Vec<String> {
        let ids = text.lines().filter_map(|line| line.strip_prefix("### Checklist "));
        ids.map(|rest| rest.split_whitespace().next().unwrap().to_string()).collect()
    };
    assert_eq!(headings(&full), ids("AD", 9));
    assert_eq!(headings(&lists), ids("AD", 9));
    let mut named = std::collections::BTreeSet::new();
    let mut questions = 0;
    for (index, id) in ids("AD", 9).iter().enumerate() {
        let (code, section, _) = agents(&["design", id]);
        assert_eq!(code, Some(0), "{id}");
        assert_eq!(headings(&section), [id.as_str()], "{id} holds its own checklist alone");
        assert!(section.contains(&format!("\n## {}. ", index + 1)), "{id} is in section {}: {section}", index + 1);
        let line = section.lines().find_map(|line| line.strip_prefix("Related idioms: "));
        let line = line.unwrap_or_else(|| panic!("{id} names its idioms"));
        let related = idioms(line);
        assert!(!related.is_empty() && related.is_subset(&accepted), "{id}: {line}");
        named.extend(related.into_iter().map(str::to_string));
        // Every line of a checklist is a question of its own: no blank line, no broken one.
        let list = section.split_once("### Checklist ").unwrap().1;
        let list: Vec<&str> = list.lines().skip(2).take_while(|line| !line.starts_with('#')).collect();
        let list = list.join("\n");
        for line in list.trim_end().lines() {
            let question = line.strip_prefix("- [ ] ").unwrap_or_else(|| panic!("{id}: not a question: {line:?}"));
            assert!(question.contains('?') && question.ends_with(['?', '.']), "{id}: {question}");
            assert!(lists.contains(line), "{id} in --checklist: {line}");
            questions += 1;
        }
        assert_eq!(json(&["design", id])["markdown"], section.as_str(), "{id}");
    }
    let accepted: std::collections::BTreeSet<String> = accepted.into_iter().map(str::to_string).collect();
    assert_eq!(named, accepted, "the sections cover them all");
    assert_eq!(lists.matches("\n- [ ] ").count(), questions, "every question is in --checklist, once");
    assert_eq!(json(&["design"])["markdown"], full.as_str());
    assert_eq!(json(&["design", "--checklist"])["markdown"], lists.as_str());
}

/// #1733, #1789: Project Layout v0.5. Eight checklists with 31 items, each section with its own one and with references to
/// idioms and design checklists that exist.
#[test]
fn the_layout_guide_has_eight_checklists_31_items_and_real_references() {
    const IDIOMS: [&str; 18] = [
        "001", "002", "003", "004", "007", "009", "013", "014", "028", "029", "033", "036", "038", "055", "060", "061", "064", "065",
    ];
    /// The numbers written after `prefix`, without the placeholder of a command (`OI-NNN`).
    fn numbers<'a>(text: &'a str, prefix: &str) -> Vec<&'a str> {
        text.split(prefix)
            .skip(1)
            .map(|rest| rest.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap())
            .filter(|number| !number.starts_with('N'))
            .collect()
    }
    let items = |text: &str| text.lines().filter(|line| line.starts_with("- [ ] ")).map(str::to_string).collect::<Vec<_>>();
    let design = ids("AD", 9);
    let (_, full, _) = agents(&["layout"]);
    assert!(full.starts_with("# Okkama project layout (v0.5)\n"), "{full}");
    let (_, lists, _) = agents(&["layout", "--checklist"]);
    let headings = |text: &str| {
        let lines = text.lines().filter_map(|line| line.strip_prefix("### Checklist "));
        lines.map(|rest| rest.split(' ').next().unwrap().to_string()).collect::<Vec<_>>()
    };
    assert_eq!(headings(&full), ids("PL", 8));
    assert_eq!(headings(&lists), ids("PL", 8));
    assert_eq!(items(&full).len(), 31);
    assert_eq!(items(&lists), items(&full));
    let mut seen = Vec::new();
    for (id, count) in ids("PL", 8).iter().zip([3, 3, 4, 3, 4, 4, 6, 4]) {
        let (_, section, _) = agents(&["layout", id]);
        assert_eq!(headings(&section), [id.as_str()], "{id} holds its own checklist alone");
        assert_eq!(items(&section).len(), count, "{id}");
        assert_eq!(json(&["layout", id])["markdown"], section.as_str());
        // The definitions are named at the head of the section, with the commands that print them.
        let head = section.split("\n\n").nth(2).unwrap();
        assert!(head.starts_with("Definitions: OI-") && head.contains("(`okkama agents idioms OI-NNN`)"), "{id}: {head}");
        assert!(head.contains("(`okkama agents design AD-NN`)") && !numbers(head, "AD-").is_empty(), "{id}: {head}");
        seen.extend(items(&section));
    }
    assert_eq!(seen, items(&full), "the sections together hold every item once");
    for number in numbers(&full, "OI-") {
        assert!(IDIOMS.contains(&number), "OI-{number} is not an accepted idiom");
    }
    for number in numbers(&full, "AD-") {
        assert!(design.contains(&format!("AD-{number}")), "AD-{number} is not a design checklist");
    }
    for number in numbers(&full, "PL-") {
        assert!(ids("PL", 8).contains(&format!("PL-{number}")), "PL-{number} is not a layout checklist");
    }
    assert_eq!(json(&["layout", "--checklist"])["checklists"], serde_json::json!(ids("PL", 8)));
}

#[test]
fn a_wrong_checklist_request_says_what_to_run() {
    for (args, message) in [
        (&["design", "AD-10"][..], "`okkama agents design` has AD-01, AD-02"),
        (&["design", "ad-01"], "unknown checklist `ad-01`"),
        (&["design", "PL-03"], "run `okkama agents layout PL-03`"),
        (&["layout", "AD-06"], "run `okkama agents design AD-06`"),
        (&["style", "AD-01"], "run `okkama agents design AD-01`"),
        (&["PL-02"], "run `okkama agents layout PL-02`"),
        (&["design", "AD-01", "--checklist"], "drop the ID or --checklist"),
        (&["style", "--checklist"], "--checklist goes with"),
        (&["--checklist"], "--checklist goes with"),
        (&["init", "--checklist"], "--checklist goes with"),
        (&["design", "--claude"], "go with `okkama agents init`"),
        (&["init", ".", "--check", "--force"], "--force does not apply"),
        (&["design", "AD-01", "AD-02"], "one section"),
    ] {
        let (code, out, err) = agents(args);
        assert_eq!(code, Some(2), "{args:?}: {err}");
        assert!(err.contains(message), "{args:?}: {err}");
        assert!(out.is_empty(), "{args:?}: {out}");
    }
}

#[test]
fn every_section_prints_its_markdown() {
    for section in ["language", "style", "workflow"] {
        let (code, text, _) = agents(&[section]);
        assert_eq!(code, Some(0), "{section}");
        assert!(text.starts_with("# "), "{section}: {text}");
    }
    // #1189: the style guide in full, a draft until the owner reviews it, with its explicit exceptions.
    let (_, style, _) = agents(&["style"]);
    assert!(style.starts_with("# Okkama style guide (draft 1)"), "{style}");
    assert!(style.contains("## 11. Pragmatic exceptions"), "{style}");
    let (code, map, _) = agents(&["std"]);
    assert_eq!(code, Some(0), "{map}");
    assert!(map.contains("`io/stdout`"), "the std map lists io/stdout: {map}");
    assert!(map.contains("okkama man PATH"), "{map}");
    assert!(
        !map.lines().any(|line| line.starts_with("- `runtime/") || (line.starts_with("- `") && line.contains("/internal/"))),
        "std's own modules are left out: {map}"
    );
    assert_eq!(map.matches("\n## top level\n").count(), 1, "{map}");
}

#[test]
fn init_writes_once_refuses_to_overwrite_and_checks_its_version() {
    let dir = std::env::temp_dir().join(format!("okkama-agents-init-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.to_str().unwrap();
    let (code, out, _) = agents(&["init", path, "--claude"]);
    assert_eq!(code, Some(0), "{out}");
    let written = std::fs::read_to_string(dir.join("AGENTS.md")).unwrap();
    assert!(written.starts_with(&format!("<!-- written by `okkama agents init`, okkama {} -->", okkama_build_info::LINE)));
    for route in [
        "okkama man -k QUERY",
        "okkama agents language",
        "okkama agents workflow",
        "okkama agents style",
        "okkama agents design`",
        "okkama agents layout`",
        "okkama agents design --checklist",
        "okkama agents layout --checklist",
        "okkama run -t",
    ] {
        assert!(written.contains(route), "{route}: {written}");
    }
    assert!(written.lines().count() <= 60 && written.len() <= 4800, "AGENTS.md stays short: {written}");
    assert!(std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap().contains("Read AGENTS.md first"));
    // An existing file is kept, unless --force.
    std::fs::write(dir.join("AGENTS.md"), "# mine\n").unwrap();
    let (code, _, err) = agents(&["init", path]);
    assert_eq!(code, Some(1));
    assert!(err.contains("exists; --force replaces it"), "{err}");
    assert_eq!(std::fs::read_to_string(dir.join("AGENTS.md")).unwrap(), "# mine\n");
    let (code, _, err) = agents(&["init", path, "--check"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("not written by `okkama agents init`"), "{err}");
    // A file of another version is stale; a fresh one is current.
    std::fs::write(dir.join("AGENTS.md"), "<!-- written by `okkama agents init`, okkama 0.0.1 -->\n").unwrap();
    let (code, _, err) = agents(&["init", path, "--check"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("written by okkama 0.0.1"), "{err}");
    let (code, _, _) = agents(&["init", path, "--force"]);
    assert_eq!(code, Some(0));
    let (code, out, _) = agents(&["init", path, "--check"]);
    assert_eq!(code, Some(0));
    assert!(out.contains("current") && out.contains("CLAUDE.md"), "{out}");
    // A CLAUDE.md of another version is stale too; one of the user's is theirs, unless --claude asks for ours.
    std::fs::write(dir.join("CLAUDE.md"), "<!-- written by `okkama agents init`, okkama 0.0.1 -->\n").unwrap();
    let (code, _, err) = agents(&["init", path, "--check"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("CLAUDE.md: written by okkama 0.0.1"), "{err}");
    std::fs::write(dir.join("CLAUDE.md"), "# mine\n").unwrap();
    let (code, out, _) = agents(&["init", path, "--check"]);
    assert_eq!(code, Some(0), "{out}");
    let (code, _, err) = agents(&["init", path, "--check", "--claude"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("CLAUDE.md: not written by"), "{err}");
    let (code, _, err) = agents(&["init", path, "--claude"]);
    assert_eq!(code, Some(1), "nothing is written over a user's file: {err}");
    assert_eq!(std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap(), "# mine\n");
    std::fs::remove_file(dir.join("CLAUDE.md")).unwrap();
    let (code, _, err) = agents(&["init", path, "--check", "--claude"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("CLAUDE.md: missing"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wrong_use_is_a_usage_error() {
    for args in [&["nonsense"][..], &["--force"], &["language", "extra"], &["init", "--format", "json"], &["--format", "xml"]] {
        let (code, _, err) = agents(args);
        assert_eq!(code, Some(2), "{args:?}: {err}");
    }
}

/// #1730: the accepted idioms of the pinned catalogue revision, in order.
const IDIOMS: [&str; 18] = [
    "OI-001", "OI-002", "OI-003", "OI-004", "OI-007", "OI-009", "OI-013", "OI-014", "OI-028", "OI-029", "OI-033", "OI-036",
    "OI-038", "OI-055", "OI-060", "OI-061", "OI-064", "OI-065",
];
const IDIOM_REVISION: &str = "def8999ff293188b3502cf0826d7185a6bbb0fe5";

fn idiom_manifest() -> serde_json::Value {
    serde_json::from_str(include_str!("../../../../docs/agents/idioms/manifest.json")).unwrap()
}

/// The accepted text at the end of a record of `docs/agents/idioms/`.
fn accepted_text(id: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../../docs/agents/idioms/{id}.md"));
    let record = std::fs::read_to_string(path).unwrap();
    record.split_once("replaces everything below this line -->\n").expect("the marker").1.to_string()
}

#[test]
fn the_idioms_are_the_accepted_set_in_one_short_pass() {
    let (code, list, err) = agents(&["idioms"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(list.len() <= 12 * 1024, "the list is {} bytes", list.len());
    assert!(list.starts_with("# The accepted Okkama idioms (18/18)\n") && list.ends_with("End of the list: 18/18.\n"), "{list}");
    assert!(list.contains(IDIOM_REVISION));
    let headings: Vec<&str> = list.lines().filter_map(|line| line.strip_prefix("## ")).collect();
    assert_eq!(headings.iter().map(|line| line.split_once(" · ").unwrap().0).collect::<Vec<_>>(), IDIOMS);
    // Each entry is a definition, a trigger, a question and a limit.
    for entry in list.split("\n## ").skip(1) {
        let lines: Vec<&str> = entry.lines().filter(|line| line.starts_with("- **")).collect();
        for (line, label) in lines.iter().zip(["In short", "When", "Ask", "Limit"]) {
            assert!(line.starts_with(&format!("- **{label}:** ")) && line.len() > 60, "{entry}");
        }
        assert_eq!(lines.len(), 4, "{entry}");
        assert!(lines[2].ends_with('?'), "{entry}");
    }
    // The checklist has the same idioms with the same questions.
    let (code, checklist, _) = agents(&["idioms", "--checklist"]);
    assert_eq!(code, Some(0));
    assert!(checklist.contains("(18/18)") && checklist.contains(IDIOM_REVISION), "{checklist}");
    let asked = list.lines().filter_map(|line| line.strip_prefix("- **Ask:** "));
    let expected: Vec<String> = headings.iter().zip(asked).map(|(name, question)| format!("- [ ] **{name}:** {question}")).collect();
    assert_eq!(checklist.lines().filter(|line| line.starts_with("- [ ] ")).collect::<Vec<_>>(), expected);
}

#[test]
fn an_idiom_page_has_its_guidance_and_the_accepted_text() {
    let (_, list, _) = agents(&["idioms"]);
    let language = include_str!("../../../../docs/agents/language.md");
    let style = include_str!("../../../../docs/agents/style.md");
    for id in IDIOMS {
        let (code, page, err) = agents(&["idioms", id]);
        assert_eq!(code, Some(0), "{id}: {err}");
        // The page starts with the entry of the list and ends with the accepted text.
        let entry = list.split("\n## ").find(|entry| entry.starts_with(id)).unwrap();
        let entry = entry.split("\nEnd of the list").next().unwrap().trim_end();
        assert!(page.starts_with(&format!("# {entry}\n")), "{id}: {page}");
        let accepted = accepted_text(id);
        assert!(page.trim_end().ends_with(accepted.trim_end()), "{id} has the accepted text whole");
        assert!(page.contains(IDIOM_REVISION) && page.contains("MIT License"), "{id}");
        for part in ["## Worked example", "## Counterexample", "## Justified exception", "## Related", "## Accepted text"] {
            assert_eq!(page.matches(&format!("\n{part}\n")).count(), 1, "{id}: {part}");
        }
        // The page says where the accepted text starts, and which command prints it alone when a tool clips the page.
        assert!(page.contains(&format!("`okkama agents idioms {id} --accepted`")), "{id}");
        let (_, alone, _) = agents(&["idioms", id, "--accepted"]);
        assert!(alone.starts_with(&format!("# {id} · ")) && alone.trim_end().ends_with(accepted.trim_end()), "{id}: {alone}");
        assert!(alone.contains(IDIOM_REVISION) && alone.len() <= 24 * 1024, "{id}: {} bytes", alone.len());
        let start: usize = page.split_once("The accepted text starts at line ").expect("a line").1.split(' ').next().unwrap().parse().unwrap();
        assert_eq!(page.lines().nth(start - 1), accepted.lines().next(), "{id}: line {start}");
        assert!(page.contains(&format!("line {start} of {};", page.lines().count())), "{id}");
        // What it refers to exists.
        let row = json(&["idioms", id])["idioms"][0].clone();
        let named = |field: &str| -> Vec<String> {
            let values = row["references"][field].as_array().unwrap_or_else(|| panic!("{id}: {field}"));
            values.iter().map(|value| value.as_str().unwrap().to_string()).collect()
        };
        for (field, known) in [("idioms", IDIOMS.map(String::from).to_vec()), ("checklists", [ids("AD", 9), ids("PL", 8)].concat())] {
            let found = named(field);
            assert!(!found.is_empty() && found.iter().all(|other| known.contains(other) && other != id), "{id}: {found:?}");
        }
        for (field, guide) in [("language", language), ("style", style)] {
            let found = named(field);
            assert!(!found.is_empty(), "{id}: {field}");
            for number in found {
                let headings = [format!("### {number} "), format!("## {number}. ")];
                assert!(guide.lines().any(|line| headings.iter().any(|start| line.starts_with(start))), "{id}: {field} {number}");
            }
        }
        for word in page.split(&accepted).next().unwrap().split(|c: char| !c.is_ascii_alphanumeric() && c != '-') {
            let idiom = word.strip_prefix("OI-").is_some_and(|number| number.bytes().all(|byte| byte.is_ascii_digit()));
            assert!(!idiom || IDIOMS.contains(&word), "{id} names {word}");
        }
    }
}

#[test]
fn the_accepted_texts_are_those_of_the_manifest() {
    use sha2::Digest;
    let manifest = idiom_manifest();
    assert_eq!(manifest["revision"], IDIOM_REVISION);
    assert_eq!(manifest["reserved"], serde_json::json!(["OI-048"]));
    let rows = manifest["idioms"].as_array().unwrap();
    assert_eq!(rows.iter().map(|row| row["id"].as_str().unwrap()).collect::<Vec<_>>(), IDIOMS);
    for row in rows {
        let id = row["id"].as_str().unwrap();
        let digest: String = sha2::Sha256::digest(accepted_text(id)).iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(row["sha256"], digest.as_str(), "{id}: edited by hand? docs/agents/idioms/README.md");
        assert!(accepted_text(id).starts_with(&format!("# {id} — {}\n", row["title"].as_str().unwrap())), "{id}");
        assert_eq!(row["source"], format!("idioms/{id}.md"));
        assert!(row["decision"].as_str().unwrap().starts_with("decisions/DEC-"), "{id}");
        assert_eq!(json(&["idioms", id])["idioms"][0]["sha256"], digest.as_str());
    }
}

#[test]
fn the_json_of_the_idioms_agrees_with_the_markdown() {
    let entry = json(&[]);
    assert_eq!(entry["idioms"], serde_json::json!({"revision": IDIOM_REVISION, "ids": IDIOMS}));
    for (args, view) in [(&["idioms"][..], "summary"), (&["idioms", "--checklist"], "checklist"), (&["idioms", "OI-064"], "idiom")] {
        let found = json(args);
        let (_, text, _) = agents(args);
        assert_eq!((found["section"].as_str(), found["view"].as_str()), (Some("idioms"), Some(view)));
        assert_eq!(found["markdown"], text.as_str(), "{args:?}");
        assert_eq!((&found["revision"], &found["ids"]), (&entry["idioms"]["revision"], &entry["idioms"]["ids"]));
        let shown: Vec<&str> = found["idioms"].as_array().unwrap().iter().map(|row| row["id"].as_str().unwrap()).collect();
        assert_eq!(shown, if view == "idiom" { vec!["OI-064"] } else { IDIOMS.to_vec() });
        for row in found["idioms"].as_array().unwrap() {
            assert!(text.contains(&format!("{} · {}", row["id"].as_str().unwrap(), row["title"].as_str().unwrap())), "{row}");
            assert!(text.contains(row["ask"].as_str().unwrap()), "{row}");
        }
    }
    assert_eq!(json(&["idioms", "OI-064"])["id"], "OI-064");
}

#[test]
fn a_wrong_idiom_request_says_what_to_run() {
    for (args, message) in [
        (&["idioms", "OI-999"][..], "unknown idiom `OI-999`: `okkama agents idioms` has OI-001, OI-002"),
        (&["idioms", "oi-013"], "run `okkama agents idioms OI-013`"),
        (&["idioms", "OI-048"], "`OI-048` is a reserved number of the catalogue, not an accepted idiom"),
        (&["OI-048"], "is a reserved number"),
        (&["design", "OI-048"], "is a reserved number"),
        (&["idioms", "AD-02"], "run `okkama agents design AD-02`"),
        (&["idioms", "PL-03"], "run `okkama agents layout PL-03`"),
        (&["design", "OI-013"], "run `okkama agents idioms OI-013`"),
        (&["layout", "OI-060"], "run `okkama agents idioms OI-060`"),
        (&["style", "OI-001"], "run `okkama agents idioms OI-001`"),
        (&["OI-001"], "`OI-001` is an idiom, not a section: run `okkama agents idioms OI-001`"),
        (&["idioms", "OI-001", "--checklist"], "drop the ID or --checklist"),
        (&["idioms", "OI-001", "OI-002"], "one section"),
        (&["idioms", "--claude"], "go with `okkama agents init`"),
        (&["idioms", "--accepted"], "--accepted goes with one idiom"),
        (&["design", "AD-01", "--accepted"], "--accepted goes with one idiom"),
    ] {
        let (code, out, err) = agents(args);
        assert_eq!(code, Some(2), "{args:?}: {err}");
        assert!(err.contains(message), "{args:?}: {err}");
        assert!(out.is_empty(), "{args:?}: {out}");
    }
}

#[test]
fn every_entry_point_leads_to_the_idioms() {
    let help = tree::okkama().arg("--help").output().unwrap();
    let help = String::from_utf8_lossy(&help.stdout).into_owned();
    assert!(help.lines().take(5).any(|line| line.contains("read `okkama agents idioms` in full")), "{help}");
    let (_, usage, _) = agents(&["--help"]);
    assert!(usage.contains("read `okkama agents idioms` in full"), "{usage}");
    let (_, page, _) = agents(&[]);
    assert!(page.contains("all accepted idioms (18/18)") && page.contains("okkama agents idioms --checklist"), "{page}");
    // The idioms come before the guides that are chosen by task.
    assert!(page.find("okkama agents idioms") < page.find("## Then by task"), "{page}");
    for section in ["style", "workflow"] {
        let (_, text, _) = agents(&[section]);
        let start: String = text.lines().take(30).collect::<Vec<_>>().join("\n");
        assert!(start.contains("`okkama agents idioms` in full"), "{section}: {start}");
    }
    let dir = std::env::temp_dir().join(format!("okkama-agents-route-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(agents(&["init", dir.to_str().unwrap(), "--claude"]).0, Some(0));
    for (file, routes) in [
        ("AGENTS.md", &["`okkama agents idioms` in full", "okkama agents idioms OI-NNN", "okkama agents idioms --checklist"][..]),
        ("CLAUDE.md", &["`okkama agents idioms` in full"]),
    ] {
        let text = std::fs::read_to_string(dir.join(file)).unwrap();
        for route in routes {
            assert!(text.contains(route), "{file}: {route}: {text}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn init_check_finds_a_file_of_an_earlier_build_of_the_same_version() {
    let dir = std::env::temp_dir().join(format!("okkama-agents-stale-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.to_str().unwrap();
    assert_eq!(agents(&["init", path, "--claude"]).0, Some(0));
    assert_eq!(agents(&["init", path, "--check"]).0, Some(0));
    for (name, refresh) in [("AGENTS.md", "okkama agents init --force"), ("CLAUDE.md", "okkama agents init --claude --force")] {
        let file = dir.join(name);
        let fresh = std::fs::read_to_string(&file).unwrap();
        // The same stamp over another text, as a build before the idioms wrote it.
        let older: String = fresh.lines().filter(|line| !line.contains("okkama agents idioms")).map(|line| format!("{line}\n")).collect();
        assert_eq!(older.lines().next(), fresh.lines().next());
        std::fs::write(&file, &older).unwrap();
        let (code, _, err) = agents(&["init", path, "--check"]);
        assert_eq!(code, Some(1), "{err}");
        assert!(err.contains(&format!("{name}: stamped okkama")) && err.contains("or it was edited"), "{err}");
        assert!(err.contains(&format!("save lines of your own, then run `{refresh}`")), "{err}");
        // Nothing is replaced without --force.
        assert_eq!(agents(&["init", path, "--claude"]).0, Some(1));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), older);
        // The user's own lines after the text, and CRLF line ends, leave it current.
        std::fs::write(&file, format!("{fresh}\n## Ours\n\nRun make first.\n").replace('\n', "\r\n")).unwrap();
        let (code, out, err) = agents(&["init", path, "--check"]);
        assert_eq!(code, Some(0), "{out}{err}");
        std::fs::write(&file, fresh).unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// #1734: a view of `okkama agents evaluate`.
fn evaluate(args: &[&str]) -> String {
    let (code, text, err) = agents(&[&["evaluate"], args].concat());
    assert_eq!(code, Some(0), "{args:?}: {err}");
    text
}

/// What follows the title of a view, and for a card the line that points to the rules of the scale.
fn evaluate_body(view: &str) -> &str {
    let body = view.split_once("\n\n").unwrap().1;
    if body.starts_with("How to choose") { body.split_once("\n\n").unwrap().1 } else { body }
}

/// The rows of the Markdown tables of a text, without their heads: the cells of each.
fn table_rows(text: &str) -> Vec<Vec<&str>> {
    let rows = text.lines().filter(|line| line.starts_with("| "));
    rows.map(|line| line.trim_matches('|').split(" | ").map(str::trim).collect()).collect()
}

const EVALUATE_PARTS: [&str; 7] = ["protocol", "evidence", "idioms", "design", "scoring", "calibration", "report"];

/// #1734, #1789: Design Evaluation v0.3. Every card is whole: a mark for each of 0, 1, 2, N/A and missing evidence, or the
/// eleven levels, 110 in all, no two alike.
#[test]
fn the_evaluation_guide_has_18_idiom_cards_and_ten_properties_of_11_levels() {
    let full = evaluate(&[]);
    assert_eq!(full, include_str!("../../../../docs/agents/evaluate.md"), "the guide is embedded whole");
    assert!(full.starts_with("# Okkama design evaluation (v0.3)\n"), "{full}");
    assert!(full.contains("awaits independent validation"));
    let cards: Vec<&str> = full
        .lines()
        .filter_map(|line| line.strip_prefix("### "))
        .filter(|line| line.starts_with("OI-") || line.starts_with("D-"))
        .collect();
    let expected: Vec<String> = IDIOMS.iter().map(|id| id.to_string()).chain(ids("D", 10)).collect();
    assert_eq!(cards.iter().map(|line| line.split(" · ").next().unwrap()).collect::<Vec<_>>(), expected);
    let report = evaluate(&["report"]);
    let known: Vec<String> = [expected.clone(), ids("AD", 9), ids("PL", 8)].concat();
    let mut levels = std::collections::BTreeSet::new();
    for (id, heading) in expected.iter().zip(&cards) {
        let view = evaluate(&[id]);
        let card = evaluate_body(&view);
        assert!(card.starts_with(&format!("### {heading}\n")) && full.contains(card.trim_end()), "{id}: {view}");
        assert_eq!(card.matches("### ").count(), 1, "{id} is one card");
        assert_eq!(report.matches(&format!("\n| {heading} | | | |\n")).count(), 1, "{id} has its row in the report");
        if id.starts_with("OI-") {
            assert!(card.contains(&format!("`okkama agents idioms {id}`")), "{id} points to its definition");
            assert_eq!(agents(&["idioms", id]).0, Some(0), "{id} has a definition");
            for part in ["**Applies when.** ", "**What to check.** ", "- **2** — ", "- **1** — ", "- **0** — ", "- **N/A** — "] {
                assert_eq!(card.matches(&format!("\n{part}")).count(), 1, "{id}: {part}");
            }
            assert_eq!(card.matches("\n- **Insufficient evidence** — ").count(), 1, "{id}");
        } else {
            assert!(card.contains("\n**Criterion.** ") && card.contains("\n**Evidence.** "), "{id}");
            let rows = table_rows(card);
            assert_eq!(rows[0], ["Score", "Observable grounds"], "{id}");
            assert_eq!(rows[1..].iter().map(|row| row[0].to_string()).collect::<Vec<_>>(), (0..=10).map(|n| n.to_string()).collect::<Vec<_>>());
            for row in &rows[1..] {
                assert!(row.len() == 2 && row[1].len() > 30 && row[1].ends_with('.'), "{id}: {row:?}");
                levels.insert(row[1].to_string());
            }
        }
        // The references of a card are what its text names, and they exist.
        let found = json(&["evaluate", id]);
        assert_eq!((found["view"].as_str(), found["id"].as_str()), (Some("card"), Some(id.as_str())));
        let line = card.lines().find(|line| line.contains("References: ")).unwrap_or_else(|| panic!("{id}: no references"));
        let named = line.split_once("References: ").unwrap().1.trim_end_matches('.');
        let mut listed = Vec::new();
        for field in ["idioms", "checklists", "properties"] {
            listed.extend(found["references"][field].as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_string()));
        }
        for name in named.split(", ") {
            assert!(listed.iter().any(|other| other == name), "{id}: {name} in {listed:?}");
        }
        assert!(listed.iter().all(|other| known.contains(other) && other != id), "{id}: {listed:?}");
    }
    assert_eq!(levels.len(), 110, "every level has a description of its own");
}

#[test]
fn the_views_of_the_evaluation_guide_agree() {
    let full = evaluate(&[]);
    let mut covered = 0;
    for (number, args) in EVALUATE_PARTS.iter().map(|part| [*part]).chain([["--checklist"]]).enumerate() {
        let view = evaluate(&args);
        let body = evaluate_body(&view);
        assert!(view.starts_with("# Okkama design evaluation (v0.3)\n\n"), "{args:?}: {view}");
        assert!(body.starts_with(&format!("## {}. ", number + 1)) && full.contains(body.trim_end()), "{args:?}: {view}");
        assert_eq!(body.matches("\n## ").count(), 0, "{args:?} is one section");
        assert!(full.contains(&format!("`okkama agents evaluate {}`", args[0])), "{args:?} is in the index");
        covered += body.trim_end().len() + 2;
    }
    let start = full.find("## 1. ").unwrap();
    assert_eq!(covered, full.len() - start + 1, "the parts hold everything from section 1 on");
    // The JSON has the text of the Markdown view, the version and the ordered IDs.
    let expected: Vec<String> = IDIOMS.iter().map(|id| id.to_string()).chain(ids("D", 10)).collect();
    let views = EVALUATE_PARTS.iter().map(|part| (vec![*part], *part));
    for (args, name) in [(vec![], "guide"), (vec!["--checklist"], "checklist"), (vec!["OI-007"], "card"), (vec!["D-08"], "card")]
        .into_iter()
        .chain(views)
    {
        let found = json(&[&["evaluate"], &args[..]].concat());
        assert_eq!((found["section"].as_str(), found["view"].as_str()), (Some("evaluate"), Some(name)), "{args:?}");
        assert_eq!(found["version"], "0.3");
        assert_eq!(found["ids"], serde_json::json!(expected));
        assert_eq!(found["markdown"], evaluate(&args).as_str(), "{args:?}");
        assert_eq!(found["id"].is_null(), name != "card", "{args:?}");
    }
    let named = json(&["evaluate"])["references"].clone();
    assert_eq!((&named["idioms"], &named["properties"]), (&serde_json::json!(IDIOMS), &serde_json::json!(ids("D", 10))));
    let entry = json(&[]);
    assert_eq!((&entry["evaluate"]["version"], &entry["evaluate"]["ids"]), (&"0.3".into(), &serde_json::json!(expected)));
    for part in entry["evaluate"]["parts"].as_array().unwrap() {
        assert!(part == "checklist" || EVALUATE_PARTS.contains(&part.as_str().unwrap()), "{part}");
    }
}

#[test]
fn the_evaluation_checklist_and_report_are_complete() {
    let checklist = evaluate(&["--checklist"]);
    let items: Vec<&str> = checklist.lines().filter(|line| line.starts_with("- [ ] ")).collect();
    assert_eq!(items.len(), 10, "{checklist}");
    assert!(items.iter().all(|item| item.contains('?')), "{checklist}");
    let report = evaluate(&["report"]);
    for heading in ["7.1. Scope and conclusion", "7.2. Ownership of decisions", "7.3. Observations", "7.4. Two profiles", "7.5. Priorities"] {
        assert_eq!(report.matches(&format!("\n### {heading}\n")).count(), 1, "{heading}");
    }
    let rows = table_rows(&report);
    assert_eq!(rows.iter().filter(|row| row[0].starts_with("OI-")).count(), 18);
    assert_eq!(rows.iter().filter(|row| row[0].starts_with("D-")).count(), 10);
    assert!(report.contains("**OI total** — ") && report.contains("**D total** — "), "{report}");
}

/// The guide's own examples, computed again.
#[test]
fn the_worked_examples_of_the_evaluation_guide_are_right() {
    // The text without its line breaks.
    let flat = |part: &str| evaluate(&[part]).split_whitespace().collect::<Vec<_>>().join(" ");
    let scoring = flat("scoring");
    assert!(scoring.contains("11 twos, 4 ones, 1 zero, 1 N/A and 1 insufficient evidence: 18 rows in total"), "{scoring}");
    let (sum, scored) = (11 * 2 + 4, 11 + 4 + 1);
    assert_eq!(scored + 2, 18);
    // 81.25 is rounded half up, in tenths.
    let tenths = (2 * sum * 1000 / (2 * scored) + 1) / 2;
    let percent = format!("{}.{}", tenths / 10, tenths % 10);
    assert_eq!(percent, "81.3");
    assert!(scoring.contains(&format!("the result is {sum}/{} → {percent}%", 2 * scored)), "{percent}: {scoring}");
    assert!(scoring.contains(&format!("nine scores give 67 points and one row has insufficient evidence. Publish 67/{}", 9 * 10)));
    let calibration = flat("calibration");
    let band = |score: i32| if score <= 2 { 0 } else { (score - 1) / 2 };
    let pairs = [(7, 8), (7, 9), (8, 9)];
    let count = |test: &dyn Fn(i32, i32) -> bool| pairs.iter().filter(|(one, other)| test(*one, *other)).count();
    let line = format!(
        "Exact matches are {}/3, within one point {}/3, in the same band {}/3. The mean absolute difference is {}/3.",
        count(&|one, other| one == other),
        count(&|one, other| (one - other).abs() <= 1),
        count(&|one, other| band(one) == band(other)),
        pairs.iter().map(|(one, other)| (one - other).abs()).sum::<i32>()
    );
    assert!(line.contains("0/3, within one point 2/3, in the same band 1/3") && calibration.contains(&line), "{line}: {calibration}");
    assert!(calibration.contains("the mean absolute deviation from it is 2/3, and the mean bias of these three scores is zero"));
    assert!(calibration.contains("4 TP, 1 FP, 2 FN and 9 TN. Then precision is 4/5, recall 4/6 and the share of false positives 1/10"));
}

#[test]
fn a_wrong_evaluation_request_says_what_to_run() {
    for (args, message) in [
        (&["evaluate", "D-11"][..], "unknown ID or part `D-11`: `okkama agents evaluate` has the parts protocol, evidence"),
        (&["evaluate", "OI-999"], "--checklist and the IDs OI-001, OI-002"),
        (&["evaluate", "nonsense"], "unknown ID or part `nonsense`"),
        (&["evaluate", "d-04"], "run `okkama agents evaluate D-04`"),
        (&["evaluate", "OI-048"], "`OI-048` is a reserved number"),
        (&["evaluate", "AD-02"], "run `okkama agents design AD-02`"),
        (&["evaluate", "PL-03"], "run `okkama agents layout PL-03`"),
        (&["evaluate", "checklist"], "run `okkama agents evaluate --checklist`"),
        (&["evaluate", "D-04", "--checklist"], "drop `D-04` or --checklist"),
        (&["evaluate", "report", "--checklist"], "drop `report` or --checklist"),
        (&["evaluate", "D-04", "D-05"], "one section"),
        (&["evaluate", "--force"], "go with `okkama agents init`"),
        (&["evaluate", "--format", "xml"], "--format needs markdown or json"),
        (&["evaluate", "--score"], "unknown option `--score`"),
        (&["D-04"], "run `okkama agents evaluate D-04`"),
        (&["design", "D-04"], "run `okkama agents evaluate D-04`"),
        (&["idioms", "D-04"], "run `okkama agents evaluate D-04`"),
        (&["style", "D-04"], "run `okkama agents evaluate D-04`"),
        // An idiom without a section is its definition.
        (&["OI-013"], "run `okkama agents idioms OI-013`"),
    ] {
        let (code, out, err) = agents(args);
        assert_eq!(code, Some(2), "{args:?}: {err}");
        assert!(err.contains(message), "{args:?}: {err}");
        assert!(out.is_empty(), "{args:?}: {out}");
    }
}

/// #1734: the guide is for an explicit evaluation; ordinary work is not sent there.
#[test]
fn the_entry_points_offer_the_evaluation_for_an_explicit_request_only() {
    let (_, usage, _) = agents(&["--help"]);
    let (_, page, _) = agents(&[]);
    let dir = std::env::temp_dir().join(format!("okkama-agents-evaluate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(agents(&["init", dir.to_str().unwrap()]).0, Some(0));
    let written = std::fs::read_to_string(dir.join("AGENTS.md")).unwrap();
    // The command writes nothing where it runs.
    let output = tree::okkama().args(["agents", "evaluate"]).current_dir(&dir).output().unwrap();
    assert!(output.status.success());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
    for (name, text) in [("help", usage), ("entry", page), ("AGENTS.md", written)] {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(text.contains("okkama agents evaluate"), "{name}: {text}");
        assert!(text.contains("explicit request"), "{name}: {text}");
        assert!(name == "AGENTS.md" || text.contains("no numerical report"), "{name}: {text}");
    }
}

/// #1736: the guides that come in steps, with their source.
const LONG: [(&str, &str); 6] = [
    ("language", include_str!("../../../../docs/agents/language.md")),
    ("style", include_str!("../../../../docs/agents/style.md")),
    ("workflow", include_str!("../../../../docs/agents/workflow.md")),
    ("design", include_str!("../../../../docs/agents/design.md")),
    ("layout", include_str!("../../../../docs/agents/layout.md")),
    ("evaluate", include_str!("../../../../docs/agents/evaluate.md")),
];

/// The arguments after `okkama agents` in a command an index or a page names.
fn arguments(command: &str) -> Vec<&str> {
    command.strip_prefix("okkama agents ").unwrap_or_else(|| panic!("not a command: {command}")).split(' ').collect()
}

/// The text of a page of a guide without its header and its navigation.
fn page_text<'a>(page: &'a str, source: &str) -> &'a str {
    let mut text = page.rsplit_once("\n\n---\n\n").expect("a footer").0;
    let title = source.lines().next().unwrap();
    // Section 0 begins with the title itself, then prose; any other page has a heading under its header.
    if let Some(rest) = text.strip_prefix(title).map(str::trim_start)
        && let Some(at) = rest.find('#').filter(|_| rest.starts_with(['#', 'P', 'T']) && !source.starts_with(text))
    {
        text = &rest[at..];
    }
    text
}

#[test]
fn the_steps_of_a_guide_are_the_whole_guide_in_order_and_each_fits() {
    const LIMIT: u64 = 24 * 1024;
    for (name, source) in LONG {
        let index = json(&[name, "--index"]);
        assert_eq!((index["view"].as_str(), index["limit"].as_u64(), index["bytes"].as_u64()), (Some("index"), Some(LIMIT), Some(source.len() as u64)));
        let steps = index["steps"].as_array().unwrap();
        let mut whole = String::new();
        for (at, step) in steps.iter().enumerate() {
            let args = arguments(step["command"].as_str().unwrap());
            let (code, page, err) = agents(&args);
            assert_eq!(code, Some(0), "{args:?}: {err}");
            assert!(page.len() as u64 <= LIMIT, "{args:?} prints {} bytes", page.len());
            assert_eq!(step["bytes"].as_u64(), Some(page.len() as u64), "{args:?}");
            assert!(agents(&[&args[..], &["--format", "json"]].concat()).1.len() < 30_000, "{args:?} in JSON");
            // Each step names the next one, and a code block is never cut.
            let footer = page.trim_end().lines().last().unwrap();
            match steps.get(at + 1) {
                Some(next) => assert!(footer.contains(&format!("Next: `{}`", next["command"].as_str().unwrap())), "{footer}"),
                None if steps.len() > 1 => assert!(footer.contains("the end of the guide"), "{footer}"),
                None => {}
            }
            let text = page_text(&page, source);
            assert_eq!(text.lines().filter(|line| line.starts_with("```")).count() % 2, 0, "{args:?}");
            if !whole.is_empty() {
                whole.push_str("\n\n");
            }
            whole.push_str(text);
        }
        assert_eq!(whole, source.trim_end(), "{name}: the steps lose or change nothing");
        // Only the workflow is short enough for one step.
        assert_eq!(steps.len() == 1, name == "workflow", "{name}");
    }
}

#[test]
fn the_index_lists_every_heading_with_the_size_of_what_its_command_prints() {
    for (name, source) in LONG {
        let (code, text, err) = agents(&[name, "--index"]);
        assert_eq!(code, Some(0), "{err}");
        assert!(text.len() < 12 * 1024, "{name}: the index is short");
        let index = json(&[name, "--index"]);
        assert_eq!(index["markdown"], text.as_str());
        let parts = index["parts"].as_array().unwrap();
        // The headings of the source, those in code blocks left out.
        let mut code = false;
        let headings: Vec<&str> = source
            .lines()
            .filter(|line| {
                code ^= line.starts_with("```");
                !code && (line.starts_with("## ") || line.starts_with("### "))
            })
            .collect();
        assert_eq!(parts.len(), headings.len() + 1, "{name}");
        for (part, heading) in parts[1..].iter().zip(&headings) {
            let (selector, bare) = (part["selector"].as_str().unwrap(), part["heading"].as_str().unwrap());
            assert!(heading.ends_with(bare), "{name}: {heading} is {part}");
            // A number the guide prints is the selector.
            let printed = heading.trim_start_matches(['#', ' ']).trim_end_matches(bare).trim_end().trim_end_matches('.');
            assert!(printed.is_empty() || printed == selector, "{name}: {heading} is {selector}");
            assert!(text.contains(&format!("| {selector} | {bare} | {} | `{}`", part["bytes"], part["command"].as_str().unwrap())), "{part}");
        }
        for part in parts {
            let command = part["command"].as_str().unwrap();
            let (code, page, err) = agents(&arguments(command));
            assert_eq!(code, Some(0), "{command}: {err}");
            assert_eq!(part["bytes"].as_u64(), Some(page.len() as u64), "{command}");
            // The number works too where a name or an ID is the usual command, and prints the same text.
            let selector = part["selector"].as_str().unwrap();
            let (code, by_number, err) = agents(&[name, selector]);
            assert_eq!(code, Some(0), "{name} {selector}: {err}");
            let text = page_text(&by_number, source);
            assert!(source.contains(text) && page.contains(text), "{name} {selector}");
        }
    }
}

#[test]
fn a_section_of_a_guide_prints_by_its_number() {
    let language = LONG[0].1;
    let (_, declarations, _) = agents(&["language", "3"]);
    // The whole chapter stays available, and says how to read it in pieces.
    assert!(declarations.contains("## 3. Declarations\n") && declarations.contains("### 3.13 Views"), "{declarations}");
    let start: String = declarations.chars().take(400).collect();
    assert!(start.contains("in steps: `okkama agents language 3-3."), "{start}");
    let (_, roles, _) = agents(&["language", "3.5"]);
    assert!(roles.starts_with("# Okkama for agents: the language\n\nPart of section 3, Declarations.\n\n### 3.5 Roles\n"), "{roles}");
    assert!(!roles.contains("### 3.6") && roles.contains("Next: `okkama agents language 3.6`"), "{roles}");
    let (_, tasks, _) = agents(&["language", "3.10"]);
    assert!(tasks.contains("### 3.10 Async") && !tasks.contains("### 3.1 ") && !tasks.contains("### 3.11"), "{tasks}");
    let (_, last, _) = agents(&["language", "9"]);
    assert!(last.contains("All sections: `okkama agents language --index`") && !last.contains("Next:"), "{last}");
    let (_, start, _) = agents(&["language", "0"]);
    assert!(language.starts_with(page_text(&start, language)), "the introduction is whole: {start}");
    // A section and a checklist with the same number are different things.
    let (_, section, _) = agents(&["design", "2"]);
    assert!(section.contains("## 2. Divide") && section.contains("### Checklist AD-02 "), "{section}");
    let view = json(&["style", "1.2"]);
    assert_eq!((view["view"].as_str(), view["selector"].as_str(), view["next"].as_str()), (Some("section"), Some("1.2"), Some("okkama agents style 1.3")));
    assert_eq!(view["markdown"], agents(&["style", "1.2"]).1.as_str());
    // std goes by its groups.
    let index = json(&["std", "--index"]);
    let (_, map, _) = agents(&["std"]);
    let groups: Vec<&str> = map.lines().filter_map(|line| line.strip_prefix("## ")).collect();
    let parts = index["parts"].as_array().unwrap();
    assert_eq!(parts[1..].iter().map(|part| part["heading"].as_str().unwrap()).collect::<Vec<_>>(), groups);
    // Every run reads all of std: several at a time.
    let group = |part: &serde_json::Value| {
        let (code, page, err) = agents(&arguments(part["command"].as_str().unwrap()));
        assert_eq!(code, Some(0), "{err}");
        assert_eq!(part["bytes"].as_u64(), Some(page.len() as u64));
        page.lines().filter(|line| line.starts_with("- `")).count()
    };
    let modules: usize = std::thread::scope(|scope| {
        let workers = parts[1..].chunks(parts.len().div_ceil(6)).map(|some| scope.spawn(move || some.iter().map(group).sum::<usize>()));
        workers.collect::<Vec<_>>().into_iter().map(|worker| worker.join().unwrap()).sum()
    });
    assert_eq!(modules, map.lines().filter(|line| line.starts_with("- `")).count());
}

#[test]
fn a_wrong_section_number_names_the_index() {
    for (args, message) in [
        (&["language", "3.99"][..], "section 3 has parts up to 3.13; `okkama agents language --index` lists them"),
        (&["language", "12"], "no section `12` in `okkama agents language`: `okkama agents language --index`"),
        (&["language", "1.1"], "section 1 has no parts"),
        (&["language", "roles"], "`okkama agents language --index` lists them"),
        (&["style", "5-2"], "`okkama agents style --index` lists them"),
        (&["style", "1.2-1.99"], "`okkama agents style --index` lists them"),
        (&["design", "10"], "`okkama agents design --index` lists them"),
        (&["evaluate", "9"], "`okkama agents evaluate --index` lists them"),
        (&["std", "json"], "`okkama man json` prints a module's page"),
        (&["language", "3", "4"], "at most one number"),
        (&["idioms", "--index"], "run `okkama agents idioms`"),
        (&["language", "3", "--index"], "run `okkama agents language --index`"),
        (&["design", "--index", "--checklist"], "run `okkama agents design --index`"),
        (&["--index"], "--index goes with one of the guides"),
        (&["init", "--index"], "--index goes with one of the guides"),
        (&["design", "AD-99"], "`okkama agents design --index` lists the sections"),
    ] {
        let (code, out, err) = agents(args);
        assert_eq!(code, Some(2), "{args:?}: {err}");
        assert!(err.contains(message), "{args:?}: {err}");
        assert!(out.is_empty(), "{args:?}: {out}");
    }
}

/// #1736: a reader whose tool shows 30 000 bytes of an output, who starts at `okkama --help` and runs only commands it
/// was shown, gets every required guide whole, without a filter.
#[test]
fn a_reader_with_a_clipping_tool_reaches_every_guide() {
    const SHOWN: usize = 30_000;
    let clipped = |mut text: String| {
        let mut end = text.len().min(SHOWN);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text
    };
    // The start of a full guide, printed by someone who did not look at the index, already names the way out.
    for (name, source) in LONG.into_iter().filter(|(name, _)| *name != "workflow") {
        let start = &source[..source.char_indices().nth(1000).unwrap().0];
        let kilobytes = format!("**This guide is {} KB,", (source.len() + 500) / 1000);
        assert!(start.contains(&kilobytes), "{name} is {} bytes: {start}", source.len());
        let first = json(&[name, "--index"])["steps"][0]["command"].as_str().unwrap().to_string();
        assert!(start.contains(&format!("`{first}`")) && start.contains(&format!("`okkama agents {name} --index`")), "{name}: {start}");
    }
    let (_, map, _) = agents(&["std"]);
    assert!(map[..600].contains("okkama man -k QUERY") && map[..600].contains("okkama agents std --index"), "{map}");
    let help = clipped(String::from_utf8_lossy(&tree::okkama().arg("--help").output().unwrap().stdout).into_owned());
    assert!(help.contains("okkama agents"));
    // Follow every command seen, `okkama agents …` with a number, a range, an ID or a flag.
    let mut waiting = vec![String::from("okkama agents")];
    let mut seen = std::collections::BTreeSet::new();
    let mut whole = std::collections::BTreeSet::new();
    while let Some(command) = waiting.pop() {
        // `init` shows nothing, it writes into the directory it runs in.
        if command == "okkama agents init" || !seen.insert(command.clone()) {
            continue;
        }
        let args: Vec<&str> = command.split(' ').skip(2).collect();
        let (code, page, _) = agents(&args);
        if code != Some(0) {
            continue;
        }
        if page.len() <= SHOWN {
            whole.insert(command.clone());
        }
        let page = clipped(page);
        // Only the entry page and the navigation lead on here: the prose of the guides names many commands.
        let shown: Vec<&str> = if args.is_empty() { page.lines().collect() } else { page.lines().rev().take(1).collect() };
        for line in shown {
            for at in line.match_indices("okkama agents ").map(|(at, _)| at) {
                let words: Vec<&str> = line[at..].split(['`', ' ', ')', ':']).take(4).collect();
                let last = words.get(3).copied().unwrap_or_default();
                let takes = last.starts_with("--index") || last.starts_with(|c: char| c.is_ascii_digit());
                waiting.push(words[..if takes { 4 } else { 3 }].join(" "));
            }
        }
    }
    for name in ["language", "style", "design", "layout", "evaluate"] {
        for step in json(&[name, "--index"])["steps"].as_array().unwrap() {
            assert!(whole.contains(step["command"].as_str().unwrap()), "{step} was not reached: {whole:?}");
        }
    }
    for command in ["okkama agents workflow", "okkama agents idioms", "okkama agents std --index"] {
        assert!(whole.contains(command), "{command}: {whole:?}");
    }
}

#[test]
fn the_json_of_the_entry_page_lists_the_steps() {
    let entry = json(&[]);
    for (name, source) in LONG {
        let index = json(&[name, "--index"]);
        let reading = &entry["reading"][name];
        assert_eq!((&reading["bytes"], &reading["steps"]), (&index["bytes"], &index["steps"]), "{name}");
        let full = json(&[name]);
        assert_eq!((full["markdown"].as_str(), full["bytes"].as_u64()), (Some(source), Some(source.len() as u64)), "{name}");
        assert_eq!(full["index"], format!("okkama agents {name} --index"));
        // The way to the pieces stands before the text, where a clipped output still has it.
        let raw = agents(&[name, "--format", "json"]).1;
        assert!(raw.find("--index").unwrap() < raw.find("\"markdown\"").unwrap(), "{name}");
    }
    assert_eq!(entry["reading"]["std"]["index"], "okkama agents std --index");
}

/// #1736: a review is read-only, and every entry point says so before the edit loop.
#[test]
fn every_entry_point_tells_a_review_from_a_change() {
    let dir = std::env::temp_dir().join(format!("okkama-agents-review-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(agents(&["init", dir.to_str().unwrap(), "--claude"]).0, Some(0));
    let written = std::fs::read_to_string(dir.join("AGENTS.md")).unwrap();
    let pointer = std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(pointer.contains("review alone forbids"), "{pointer}");
    let (_, page, _) = agents(&[]);
    let (_, workflow, _) = agents(&["workflow"]);
    let (_, evaluation, _) = agents(&["evaluate", "protocol"]);
    for (name, text) in [("AGENTS.md", &written), ("entry", &page), ("workflow", &workflow)] {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let review = text.find("review, explain, compare").unwrap_or_else(|| panic!("{name}: {text}"));
        let edit = text.find("okkama fmt -w FILE.ok").unwrap_or_else(|| panic!("{name}: {text}"));
        assert!(review < edit, "{name}: the mode comes before the edit loop: {text}");
        assert!(text.contains("`blade check`") && text.contains("may write"), "{name}: {text}");
    }
    assert!(written.contains("okkama agents workflow 0") && page.contains("okkama agents workflow 0"));
    // The edit loop keeps its formatting and its tests of every module.
    assert!(written.contains("2. `okkama fmt -w FILE.ok`.") && written.contains("`okkama run -t FILE.ok` for every module"), "{written}");
    let (_, table, _) = agents(&["workflow", "0"]);
    for command in ["okkama check", "okkama lint", "okkama fmt --check", "okkama agents init --check", "okkama fmt -w", "blade test", "okkama run -t"] {
        assert!(table.lines().any(|line| line.starts_with("| ") && line.contains(&format!("`{command}`"))), "{command}: {table}");
    }
    assert!(evaluation.contains("no permission\nto edit or to run it") && evaluation.contains("okkama agents workflow 0"), "{evaluation}");
}

/// Every file below `dir` with its bytes and the time it was last written.
fn files(dir: &std::path::Path) -> std::collections::BTreeMap<std::path::PathBuf, (Vec<u8>, std::time::SystemTime)> {
    let mut found = std::collections::BTreeMap::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(dir) = open.pop() {
        found.insert(dir.clone(), (Vec::new(), std::fs::metadata(&dir).unwrap().modified().unwrap()));
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else {
                found.insert(path.clone(), (std::fs::read(&path).unwrap(), std::fs::metadata(&path).unwrap().modified().unwrap()));
            }
        }
    }
    found
}

#[test]
fn the_static_commands_of_a_review_leave_the_project_as_it_is() {
    let dir = std::env::temp_dir().join(format!("okkama-agents-static-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("blade.toml"), "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n\n[build]\nentry = \"src/main.ok\"\n").unwrap();
    std::fs::write(
        dir.join("src/main.ok"),
        "module shop;\n\nimport \"cart\" take Cart;\n\nmain() is int { Cart(count: 0).size(); }\n\ntest \"an empty cart\" {\n    test.is(Cart(count: 0).size(), 0);\n}\n",
    )
    .unwrap();
    // Not in the canonical layout, and with an accessor: the commands have something to say.
    std::fs::write(
        dir.join("src/cart.ok"),
        "module cart;\n\n// A cart.\nobject Cart {\n    has count is int;\n\n    // A cart of count items.\n    Cart(:count);\n\n    // The items.\n    size() is int {\n        count;\n    }\n}\n",
    )
    .unwrap();
    assert_eq!(agents(&["init", dir.to_str().unwrap(), "--claude"]).0, Some(0));
    let before = files(&dir);
    for (args, code) in [
        (&["check", "src/main.ok"][..], 0),
        (&["lint", "src/main.ok", "src/cart.ok"], 0),
        (&["fmt", "--check", "src/main.ok"], 0),
        (&["fmt", "--check", "src/cart.ok"], 1),
        (&["agents", "init", "--check"], 0),
        (&["agents", "init", "--check", "--claude"], 0),
        (&["agents", "design", "2"], 0),
        (&["man", "./src/cart.ok"], 0),
    ] {
        let output = tree::okkama().args(args).current_dir(&dir).output().unwrap();
        assert_eq!(output.status.code(), Some(code), "{args:?}: {}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        assert!(files(&dir) == before, "{args:?} changed the project");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// #1736: the clarified rules for a tie, a missing fact and a project in one file, in every view that shows them.
#[test]
fn the_evaluation_says_how_to_settle_a_tie_and_how_to_score_one_file() {
    let flat = |args: &[&str]| evaluate(args).split_whitespace().collect::<Vec<_>>().join(" ");
    let rules = flat(&["3.1-3.2"]);
    for rule in [
        "Choose N/A only when that subject is absent",
        "a missing fact could change the mark, record insufficient evidence",
        "choose the lower one; record both readings and the fact that decides between them",
        "do not lower a mark for missing evidence, and do not average",
        "**A tie.**",
        "**A missing fact.**",
    ] {
        assert!(rules.contains(rule), "{rule}: {rules}");
        assert!(flat(&["idioms"]).contains(rule), "{rule} in the part");
    }
    // A card says where its rules are, by a command that works.
    assert!(evaluate(&["OI-013"]).contains("`okkama agents evaluate 3.1-3.2`"));
    let design = evaluate(&["D-08"]);
    assert!(design.contains("`okkama agents evaluate 4.1-4.2`") && evaluate(&["4.1-4.2"]).contains("### How to justify the neighbouring scores"));
    assert!(design.contains("**One file can earn any score.**"), "{design}");
    for level in ["- **8.** ", "- **9.** ", "- **10.** "] {
        assert_eq!(design.matches(&format!("\n{level}")).count(), 1, "{level}: {design}");
    }
    assert!(!evaluate(&["D-10"]).contains("One file"), "D-10 stays about the participants");
    // The revision is in the guide, in the JSON and in the report; the version and the scales stay.
    let found = json(&["evaluate", "report"]);
    assert_eq!((found["version"].as_str(), found["revision"].as_str()), (Some("0.3"), Some("0.3.0")));
    assert_eq!(json(&[])["evaluate"]["revision"], "0.3.0");
    assert!(evaluate(&["report"]).contains("(v0.3, revision 0.3.0)") && flat(&["0"]).contains("- **0.3.0** (2026-12-27)."));
}

/// #1789: what the short views themselves say, without the rest of the guide: a claim about authority names its path and
/// its promise, a claim about scattered maintenance names one edit and two places.
#[test]
fn the_short_views_hold_the_rules_for_authority_and_for_file_boundaries() {
    let flat = |args: &[&str]| {
        let (code, text, err) = agents(args);
        assert_eq!(code, Some(0), "{args:?}: {err}");
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    for (args, parts) in [
        (
            &["evaluate", "OI-013"][..],
            &["Name the consumer, the call path and the promise", "even if the reader never calls it", "an independent path. Count it only when the promise covers that path",
              "the substitution is systematic and supports 0", "state the missing fact and use insufficient evidence"][..],
        ),
        (&["evaluate", "OI-007"], &["no material timing choice is N/A", "is unknown, use insufficient evidence", "`once let` is optional"]),
        (
            &["evaluate", "D-08"],
            &["For 7, name one requested edit, two production sites that must change together", "only to find the owner can justify 8", "For 4, identify the forced export"],
        ),
        (&["evaluate", "--checklist"], &["through which path and under which promise?", "distinguish lookup costs, coordinated edits and forced exports"]),
        (&["design", "AD-03"], &["**Trace the authority to its source.**", "Does the promise cover an independent path?"]),
        (&["design", "AD-05"], &["**Try removal first.**", "Can you remove the step before adding a boundary?"]),
        (&["design", "AD-09"], &["**Match the evidence to the claim.**", "mark any proposed check as unrun"]),
        (&["layout", "PL-02"], &["Two copies of one rule risk disagreement", "moving it inside the same build module and crossing an import"]),
        (&["layout", "PL-06"], &["need not let a client install it in an existing resource", "Which test modules does the selected command reach?"]),
    ] {
        let text = flat(args);
        for part in parts {
            assert!(text.contains(part), "{args:?}: {part}: {text}");
        }
    }
    // The questions of a section are those of `--checklist`.
    for (guide, id) in [("design", "AD-03"), ("design", "AD-05"), ("design", "AD-09"), ("layout", "PL-02"), ("layout", "PL-06")] {
        let (_, lists, _) = agents(&[guide, "--checklist"]);
        assert!(agents(&[guide, id]).1.lines().filter(|line| line.starts_with("- [ ] ")).all(|line| lists.contains(line)), "{id}");
    }
    // The accepted idiom stays as it was: the scope is guidance for its assessment.
    assert!(!flat(&["idioms", "OI-013", "--accepted"]).contains("independent path"));
}

/// The files of a small program in a directory of its own, and one command on them: its exit status and its output.
fn program(files: &[(&str, &str)], args: &[&str]) -> (Option<i32>, String) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("okkama-agents-program-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let output = tree::okkama().args(args).current_dir(&dir).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    (output.status.code(), format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)))
}

/// #1789: the contrast of AD-03 and of the card of OI-013, in the language: a reader of drafts and their registrar.
#[test]
fn a_view_narrows_one_draft_and_a_public_constructor_is_another_path() {
    const DRAFTS: &str = r#"
module drafts;

role Reading { text() is string; }

object Draft does Reading {
    has words is string;

    Draft(:words);

    text() is string { words; }
    withdrawn() is string { "withdrawn: " + words; }
}

object Registrar {
    Registrar();

    view() is Reading { Draft(words: "charter"); }
    whole() is Draft { Draft(words: "charter"); }
}
"#;
    let reader = |body: &str| format!("module reader;\n\nimport \"drafts\" take {body}");
    let check = |drafts: &str, reader: &str| program(&[("drafts.ok", drafts), ("reader.ok", reader)], &["check", "reader.ok"]);
    // The narrow result: the draft behind the view cannot be withdrawn through it.
    let (code, refused) = check(DRAFTS, &reader("Registrar;\n\nmain() is int { Registrar().view().withdrawn().length(); }\n"));
    assert!(code == Some(1) && refused.contains("Role \"Reading\" has no action \"withdrawn\""), "{refused}");
    // The wider result permits it: a leak, whether or not a reader calls it.
    assert_eq!(check(DRAFTS, &reader("Registrar;\n\nmain() is int { Registrar().whole().withdrawn().length(); }\n")).0, Some(0));
    // Another draft is an independent path. It is open here, and nothing in this module reserves creation.
    let own = reader("Draft;\n\nmain() is int { Draft(words: \"mine\").withdrawn().length(); }\n");
    assert_eq!(check(DRAFTS, &own).0, Some(0));
    // With creation promised to the registrar alone, a hidden object keeps the promise and the view still works.
    let reserved = DRAFTS.replace("object Draft does", "hidden object Draft does").replace("    whole() is Draft { Draft(words: \"charter\"); }\n", "");
    let (code, refused) = check(&reserved, &own);
    assert!(code == Some(1) && refused.contains("cannot take hidden declaration \"Draft\""), "{refused}");
    assert_eq!(check(&reserved, &reader("Registrar;\n\nmain() is int { Registrar().view().text().length(); }\n")).0, Some(0));
}

/// #1789: the contrast of PL-02 and D-08: a file of the same build module keeps a name hidden and its tests in the run, an
/// import needs the name public and leaves the tests to another run; two places that hold one rule can disagree.
#[test]
fn a_file_split_a_module_export_and_a_second_copy_have_different_prices() {
    const PARCEL: &str = "module parcels;\n\nmain() is int { Zone(weight: 2).rate() - 7; }\n";
    const ZONE: &str = r#"module parcels;

hidden object Zone {
    has weight is int;

    Zone(:weight);

    rate() is int { if weight > 10 { 9; } else { 7; } }
}

test "a light parcel" { test.is(Zone(weight: 2).rate(), 7); }
"#;
    let files = |main: &str, zones: &str, args: &[&str]| program(&[("main.ok", main), ("zones.ok", zones)], args);
    // Split inside one build module.
    assert_eq!(files(PARCEL, ZONE, &["run", "main.ok", "zones.ok"]).0, Some(0));
    let (code, tests) = files(PARCEL, ZONE, &["run", "-t", "main.ok", "zones.ok"]);
    assert!(code == Some(0) && tests.contains("PASS: a light parcel"), "{tests}");
    // The same split across an import: refused while hidden, accepted once the name and its constructor are public.
    let importing = PARCEL.replace("module parcels;", "module parcels;\n\nimport \"zones\" take Zone;");
    let imported = ZONE.replace("module parcels;", "module zones;");
    let (code, refused) = files(&importing, &imported, &["check", "main.ok"]);
    assert!(code == Some(1) && refused.contains("cannot take hidden declaration \"Zone\""), "{refused}");
    let public = imported.replace("hidden object", "object");
    assert_eq!(files(&importing, &public, &["run", "main.ok"]).0, Some(0));
    let (code, tests) = files(&importing, &public, &["run", "-t", "main.ok"]);
    assert!(code == Some(4) && !tests.contains("a light parcel"), "{tests}");
    // One edit, a new rate. With one owner it is one place, wherever the file is; a label with a copy of the rate is wrong
    // when only the owner changes.
    let label = |rate: &str| format!("module parcels;\n\nmain() is int {{ Zone(weight: 2).rate() - {rate}; }}\n");
    let changed = ZONE.replace("7;", "8;");
    assert_eq!(files(&label("Zone(weight: 3).rate()"), &changed, &["run", "main.ok", "zones.ok"]).0, Some(0));
    assert_eq!(files(&label("7"), &changed, &["run", "main.ok", "zones.ok"]).0, Some(1));
}
