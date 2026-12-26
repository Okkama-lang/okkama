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
    assert!(page.starts_with(&format!("# Okkama for AI agents (okkama {})", env!("CARGO_PKG_VERSION"))), "{page}");
    for needle in ["okkama check", "okkama fmt -w", "okkama lint", "okkama run -t", "okkama man -k"] {
        assert!(page.contains(needle), "{needle}: {page}");
    }
    assert!(page.contains(&tree::std_dir().display().to_string()), "the std directory: {page}");
    for section in ["language", "style", "workflow", "std", "design", "layout", "init"] {
        assert!(page.contains(&format!("okkama agents {section}")), "{section}: {page}");
    }
    let (code, json, _) = agents(&["--format", "json"]);
    assert_eq!(code, Some(0));
    assert!(json.starts_with(&format!("{{\"okkama\":\"{}\"", env!("CARGO_PKG_VERSION"))), "{json}");
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["sections"], serde_json::json!(["language", "style", "workflow", "std", "design", "layout"]));
    assert_eq!(json["checklists"]["design"], serde_json::json!(ids("AD", 9)));
    assert_eq!(json["checklists"]["layout"], serde_json::json!(ids("PL", 8)));
    // Every section the list names, and every checklist, is there to be read.
    for section in json["sections"].as_array().unwrap() {
        let (code, _, err) = agents(&[section.as_str().unwrap()]);
        assert_eq!(code, Some(0), "{err}");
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

/// #1732: design v0.6. Every section names its idioms, the nine together all the accepted ones and no other.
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
    assert!(full.starts_with("# Okkama application design (v0.6)\n"), "{full}");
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

/// #1733: Project Layout v0.4. Eight checklists with 31 items, each section with its own one and with references to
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
    assert!(full.starts_with("# Okkama project layout (v0.4)\n"), "{full}");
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
    assert!(written.starts_with(&format!("<!-- written by `okkama agents init`, okkama {} -->", env!("CARGO_PKG_VERSION"))));
    for route in [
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
    assert!(written.lines().count() <= 45, "AGENTS.md stays short: {written}");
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
