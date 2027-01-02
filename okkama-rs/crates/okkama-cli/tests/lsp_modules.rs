//! #1399: `okkama lsp` analyses an open file with the other files of its module, over the real protocol (stdio):
//! the files `blade.toml` lists, or, outside a project, the files of its directory that declare the same module
//! and that it needs. Unrelated directories, other modules, other versions, separate programs and files a project
//! does not list stay apart; imports stay with their file.

mod tree;

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use serde_json::{Value, json};
use tree::okkama;

/// A protocol client that keeps the last diagnostics published for each URI.
struct Lsp {
    child: std::process::Child,
    input: std::process::ChildStdin,
    messages: Receiver<Value>,
    next: u32,
    /// URI → (version, diagnostics) last published.
    published: HashMap<String, (Value, Vec<Value>)>,
    /// The server's requests to the client.
    asked: Vec<Value>,
}

impl Lsp {
    fn new() -> Self {
        Self::with(json!({}))
    }

    /// A client with `capabilities`.
    fn with(capabilities: Value) -> Self {
        let mut child = okkama()
            .arg("lsp")
            .env_remove("OKKAMA_IMPORT_DIRS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
        let (sender, messages) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(Some(message)) = lsp_server::Message::read(&mut output) {
                if sender.send(serde_json::to_value(message).unwrap()).is_err() {
                    break;
                }
            }
        });
        let mut client = Self { child, input, messages, next: 0, published: HashMap::new(), asked: Vec::new() };
        client.request("initialize", json!({"capabilities": capabilities}));
        client.notify("initialized", json!({}));
        client
    }

    fn send(&mut self, message: Value) {
        let text = message.to_string();
        write!(self.input, "Content-Length: {}\r\n\r\n{}", text.len(), text).unwrap();
        self.input.flush().unwrap();
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// The result of a request; what was published before it is recorded.
    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let message = self.messages.recv_timeout(Duration::from_secs(30)).expect("an LSP response within 30 seconds");
            if message["method"] == "textDocument/publishDiagnostics" {
                let params = &message["params"];
                let diagnostics = params["diagnostics"].as_array().cloned().unwrap_or_default();
                self.published.insert(params["uri"].as_str().unwrap().to_string(), (params["version"].clone(), diagnostics));
            }
            if message.get("method").is_some() && message.get("id").is_some() {
                self.asked.push(message);
                continue;
            }
            if message.get("id") == Some(&json!(id)) {
                assert!(message.get("error").is_none(), "{message}");
                return message["result"].clone();
            }
        }
    }

    fn open(&mut self, uri: &str, text: &str) {
        self.notify("textDocument/didOpen", json!({"textDocument": {"uri": uri, "version": 1, "languageId": "okkama", "text": text}}));
    }

    fn change(&mut self, uri: &str, version: i32, text: &str) {
        self.notify("textDocument/didChange", json!({"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": text}]}));
    }

    /// Wait until every pending check has run (a request runs them first).
    fn settle(&mut self, uri: &str) {
        self.request("textDocument/documentSymbol", json!({"textDocument": {"uri": uri}}));
    }

    /// The last diagnostics of `uri`: (line, severity, message); `None` when none were published.
    fn diagnostics(&self, uri: &str) -> Option<Vec<(u64, u64, String)>> {
        self.published.get(uri).map(|(_, found)| {
            found
                .iter()
                .map(|d| (d["range"]["start"]["line"].as_u64().unwrap(), d["severity"].as_u64().unwrap(), d["message"].as_str().unwrap().to_string()))
                .collect()
        })
    }

    fn version(&self, uri: &str) -> Value {
        self.published.get(uri).map(|(version, _)| version.clone()).unwrap_or(Value::Null)
    }

    fn at(&mut self, method: &str, uri: &str, line: u32, character: u32) -> Value {
        self.request(method, json!({"textDocument": {"uri": uri}, "position": {"line": line, "character": character}}))
    }
}

impl Drop for Lsp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A fresh directory for `name`, canonical (diagnostics carry canonical paths).
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("okkama-lsp-modules-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn write(dir: &Path, file: &str, text: &str) -> String {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    uri(&path)
}

fn uri(path: &Path) -> String {
    format!("file://{}", path.display())
}

fn errors(found: &[(u64, u64, String)]) -> Vec<(u64, String)> {
    found.iter().filter(|d| d.1 == 1).map(|d| (d.0, d.2.clone())).collect()
}

const MAIN: &str = "module sample;\nmain() is int { Helper().number(); }\n";
const HELPER: &str = "module sample;\nobject Helper {\n    Helper();\n    number() is int { 42; }\n}\n";

/// #1399, the issue's reproduction: with only `main.ok` open and its sibling closed, nothing is unknown; hover
/// and definition reach the sibling's declaration; the sibling's own error is published on the sibling, not
/// copied onto `main.ok`; its undocumented declarations publish no `missing-docs` (#1382).
#[test]
fn lsp_a_file_is_analysed_with_the_closed_files_of_its_module() {
    let dir = scratch("closed");
    let main = write(&dir, "main.ok", MAIN);
    let helper = write(&dir, "helper.ok", HELPER);
    let mut client = Lsp::new();
    client.open(&main, MAIN);
    client.settle(&main);
    assert_eq!(client.diagnostics(&main), Some(vec![]), "{:?}", client.published);
    let hover = client.at("textDocument/hover", &main, 1, 17);
    assert!(hover["contents"]["value"].as_str().unwrap().contains("object Helper"), "{hover}");
    let definition = client.at("textDocument/definition", &main, 1, 17);
    assert_eq!(definition["uri"], json!(helper), "{definition}");
    assert_eq!(definition["range"]["start"]["line"], json!(2), "{definition}");

    // The sibling breaks on disk: its error is its own, main.ok stays clean (at its new version).
    write(&dir, "helper.ok", &HELPER.replace("number() is int { 42; }", "number() is int { \"text\"; }"));
    client.change(&main, 2, MAIN);
    client.settle(&main);
    assert_eq!(client.diagnostics(&main), Some(vec![]), "{:?}", client.published);
    assert_eq!(client.version(&main), json!(2));
    let own = client.diagnostics(&helper).expect("the sibling's diagnostics");
    assert!(!errors(&own).is_empty() && errors(&own).iter().all(|(line, _)| *line == 3), "{own:?}");
    for found in client.published.values().flat_map(|(_, found)| found) {
        assert_ne!(found["code"], json!("missing-docs"), "{found}");
    }
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1399: open, edit (unsaved), revert and close a sibling; add and remove one on disk. The open file's
/// diagnostics (with its own version) and its definition targets follow the sibling's current text; true
/// errors stay.
#[test]
fn lsp_a_module_follows_its_files_opened_edited_closed_added_and_removed() {
    let dir = scratch("follow");
    let main = write(&dir, "main.ok", MAIN);
    let helper = write(&dir, "helper.ok", HELPER);
    let mut client = Lsp::new();
    client.open(&main, MAIN);
    client.settle(&main);
    assert_eq!(client.diagnostics(&main), Some(vec![]));

    // The sibling opened and changed, unsaved: its type changes and its declaration moves down a line.
    client.open(&helper, HELPER);
    let changed = HELPER.replace("object Helper {", "\nobject Helper {").replace("number() is int { 42; }", "number() is string { \"x\"; }");
    client.change(&helper, 2, &changed);
    client.settle(&main);
    let found = client.diagnostics(&main).unwrap();
    assert!(errors(&found).iter().any(|(line, _)| *line == 1), "{found:?}");
    assert_eq!(client.version(&main), json!(1));
    assert_eq!(client.version(&helper), json!(2));
    let definition = client.at("textDocument/definition", &main, 1, 17);
    assert_eq!((definition["uri"].clone(), definition["range"]["start"]["line"].clone()), (json!(helper), json!(3)), "{definition}");

    // Reverted: clean, the declaration back where it was.
    client.change(&helper, 3, HELPER);
    client.settle(&main);
    assert_eq!(client.diagnostics(&main), Some(vec![]));
    assert_eq!(client.at("textDocument/definition", &main, 1, 17)["range"]["start"]["line"], json!(2));

    // Changed again, then closed without saving: the file on disk counts again.
    client.change(&helper, 4, &changed);
    client.notify("textDocument/didClose", json!({"textDocument": {"uri": helper}}));
    client.settle(&main);
    assert_eq!(client.diagnostics(&main), Some(vec![]), "{:?}", client.published);
    assert_eq!(client.at("textDocument/definition", &main, 1, 17)["range"]["start"]["line"], json!(2));

    // A use of a file that is not there yet is a true error, until the file is added.
    let uses = "module sample;\nmain() is int { Helper().number() + Extra().n(); }\n";
    client.change(&main, 2, uses);
    client.settle(&main);
    let found = client.diagnostics(&main).unwrap();
    assert!(errors(&found).iter().any(|(line, message)| *line == 1 && message.contains("Extra")), "{found:?}");
    let extra = write(&dir, "extra.ok", "module sample;\nobject Extra { Extra(); n() is int { 1; } }\n");
    client.notify("workspace/didChangeWatchedFiles", json!({"changes": [{"uri": extra, "type": 1}]}));
    client.settle(&main);
    assert_eq!(client.diagnostics(&main), Some(vec![]), "{:?}", client.published);
    assert_eq!(client.version(&main), json!(2));
    std::fs::remove_file(dir.join("extra.ok")).unwrap();
    client.notify("workspace/didChangeWatchedFiles", json!({"changes": [{"uri": extra, "type": 3}]}));
    client.settle(&main);
    let found = client.diagnostics(&main).unwrap();
    assert!(errors(&found).iter().any(|(line, message)| *line == 1 && message.contains("Extra")), "{found:?}");
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1399: what is not the file's module stays out. Another directory with the same module, another module or
/// version in the same directory, a sibling's imports (`Gadget`), separate programs that share a module name,
/// and a file a blade project does not list. A listed file joins even when nothing uses it, and its error is
/// its own.
#[test]
fn lsp_keeps_other_directories_modules_versions_programs_and_unlisted_files_apart() {
    let dir = scratch("apart");
    write(&dir, "b/helper.ok", "module sample;\nobject Helper { Helper(); n() is int { 1; } }\n");
    write(&dir, "a/other.ok", "module other;\nobject Helper { Helper(); n() is int { 1; } }\n");
    write(&dir, "a/versioned.ok", "module sample v1.0.0;\nobject Helper { Helper(); n() is int { 1; } }\n");
    write(&dir, "a/lib.ok", "module lib;\nobject Gadget { Gadget(); n() is int { 1; } }\n");
    write(&dir, "a/tool.ok", "module sample;\nimport \"lib\" take Gadget;\nobject Tool { Tool(); n() is int { Gadget().n(); } }\n");
    let text = "module sample;\nmain() is int {\n    Tool().n();\n    Gadget().n();\n    Helper().n();\n}\n";
    let main = write(&dir, "a/main.ok", text);
    let one_text = "module app;\nobject Box { Box(); n() is int { 1; } }\nmain() is int { Box().n(); }\n";
    let one = write(&dir, "c/one.ok", one_text);
    write(&dir, "c/two.ok", "module app;\nobject Box { Box(); n() is int { 2; } }\nmain() is int { Box().n(); }\n");
    write(&dir, "p/blade.toml", "[module]\nname = \"app\"\n\n[build]\nentry = [\"src/main.ok\", \"src/part.ok\"]\n");
    let project_text = "module app;\nmain() is int {\n    Part().n();\n    Extra().n();\n}\n";
    let project = write(&dir, "p/src/main.ok", project_text);
    let part = write(&dir, "p/src/part.ok", "module app;\nobject Part { Part(); n() is int { 1; } }\nobject Spare { Spare(); n() is int { \"x\"; } }\n");
    let extra_text = "module app;\nobject Extra { Extra(); n() is int { Part().n(); } }\n";
    let extra = write(&dir, "p/src/extra.ok", extra_text);

    let mut client = Lsp::new();
    client.open(&main, text);
    client.settle(&main);
    let found = errors(&client.diagnostics(&main).unwrap());
    assert!(found.iter().any(|(line, message)| *line == 3 && message.contains("Gadget")), "{found:?}");
    assert!(found.iter().any(|(line, message)| *line == 4 && message.contains("Helper")), "{found:?}");
    assert!(found.iter().all(|(line, _)| *line != 2), "Tool joins: {found:?}");

    client.open(&one, one_text);
    client.settle(&one);
    assert_eq!(client.diagnostics(&one), Some(vec![]), "{:?}", client.published);

    client.open(&project, project_text);
    client.settle(&project);
    let found = errors(&client.diagnostics(&project).unwrap());
    assert!(found.iter().any(|(line, message)| *line == 3 && message.contains("Extra")), "{found:?}");
    assert!(found.iter().all(|(line, _)| *line != 2), "Part is listed: {found:?}");
    let spare = errors(&client.diagnostics(&part).expect("the listed file's diagnostics"));
    assert!(!spare.is_empty() && spare.iter().all(|(line, _)| *line == 2), "{spare:?}");
    client.open(&extra, extra_text);
    client.settle(&extra);
    let found = errors(&client.diagnostics(&extra).unwrap());
    assert!(found.iter().any(|(line, message)| *line == 1 && message.contains("Part")), "{found:?}");
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1399: a client that can register file watchers is asked to report changed `.ok` files, `.tok`
/// templates (#1629) and `blade.toml`;
/// one that cannot is not asked.
#[test]
fn lsp_asks_a_client_that_can_watch_files_to_report_module_files() {
    let mut client = Lsp::with(json!({"workspace": {"didChangeWatchedFiles": {"dynamicRegistration": true}}}));
    client.request("shutdown", Value::Null);
    let registrations: Vec<&Value> = client.asked.iter().filter(|asked| asked["method"] == "client/registerCapability").collect();
    assert_eq!(registrations.len(), 1, "{:?}", client.asked);
    let registration = &registrations[0]["params"]["registrations"][0];
    assert_eq!(registration["method"], json!("workspace/didChangeWatchedFiles"));
    assert_eq!(registration["registerOptions"]["watchers"], json!([{"globPattern": "**/*.ok"}, {"globPattern": "**/*.tok"}, {"globPattern": "**/blade.toml"}]));
    let mut plain = Lsp::new();
    plain.request("shutdown", Value::Null);
    assert!(plain.asked.is_empty(), "{:?}", plain.asked);
}

/// #1580: the groups of a regex case are variables of its guard and body: hover gives their types, and a rename
/// reaches the pattern, the guard and the body, not a sibling case.
#[test]
fn lsp_a_regex_case_group_hovers_and_renames_in_its_case() {
    let dir = scratch("regex-case");
    let text = "module app;\nmain() is int {\n    let path = \"/u/7\";\n    let n = match path { case m{^/u/(?<id>\\d+)(?:/(?<tab>\\w+))?$} if id != \"0\": id.length() + (tab else \"\").length(); case _: 0; };\n    let k = match path { case m/(?<id>u)/: id.length(); case _: 0; };\n    n + k;\n}\n";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&main, text);
    client.settle(&main);
    assert_eq!(client.diagnostics(&main), Some(vec![]));
    let shown = |client: &mut Lsp, character: u32| client.at("textDocument/hover", &main, 3, character)["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(shown(&mut client, 69).contains("id is string"), "{}", shown(&mut client, 69));
    assert!(shown(&mut client, 80).contains("id is string"), "{}", shown(&mut client, 80));
    assert!(shown(&mut client, 95).contains("tab is Maybe<string>"), "{}", shown(&mut client, 95));
    let params = json!({"textDocument": {"uri": main}, "position": {"line": 3, "character": 80}, "newName": "user"});
    let edits = client.request("textDocument/rename", params);
    let places: Vec<(u64, u64)> = edits["changes"][&main]
        .as_array()
        .unwrap()
        .iter()
        .map(|edit| (edit["range"]["start"]["line"].as_u64().unwrap(), edit["range"]["start"]["character"].as_u64().unwrap()))
        .collect();
    assert_eq!(places, [(3, 39), (3, 69), (3, 80)], "{edits}");
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1811: text and escaped braces stay inert. Substitutions use the surrounding scope and
/// diagnostics point into the original UTF-16 line, even after an astral character.
#[test]
fn lsp_interpolation_tracks_expressions_and_specifiers() {
    let dir = scratch("interpolation");
    let text = "module app;\nmain() is int {\n    let name = \"Ada\";\n    let row = `😀 {{name}} {name:>10} {name.length()}`;\n    row.length();\n}\n";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&main, text);
    client.settle(&main);
    assert_eq!(client.diagnostics(&main), Some(vec![]), "{:?}", client.published);
    let column = |marker: &str| text.lines().nth(3).unwrap().split_once(marker).unwrap().0.encode_utf16().count() as u32;
    let at = column("name:>10") + 1;
    let definition = client.at("textDocument/definition", &main, 3, at);
    assert_eq!(definition["range"]["start"], json!({"line": 2, "character": 8}), "{definition}");
    let hover = client.at("textDocument/hover", &main, 3, at);
    assert!(hover["contents"]["value"].as_str().unwrap().contains("let name is string"), "{hover}");
    let edits = client.request("textDocument/rename", json!({
        "textDocument": {"uri": main}, "position": {"line": 3, "character": at}, "newName": "label"
    }));
    let starts: Vec<_> = edits["changes"][&main].as_array().unwrap().iter().map(|edit| edit["range"]["start"].clone()).collect();
    assert_eq!(starts, [
        json!({"line": 2, "character": 8}),
        json!({"line": 3, "character": column("name:>10")}),
        json!({"line": 3, "character": column("name.length")}),
    ]);

    client.change(&main, 2, &text.replace("name.length()", "name."));
    let items = client.at("textDocument/completion", &main, 3, column("length()"));
    assert!(items.as_array().unwrap().iter().any(|item| item["label"] == "length"), "{items}");
    for (version, edited, from, width) in [
        (3, text.replace(":>10", ":.2f"), column(">10"), 3),
        (4, text.replace("name:>10", "missing:>10"), column("name:>10"), 7),
    ] {
        client.change(&main, version, &edited);
        client.settle(&main);
        let diagnostics = &client.published[&main].1;
        let range = json!({"start": {"line": 3, "character": from}, "end": {"line": 3, "character": from + width}});
        assert!(diagnostics.iter().any(|d| d["severity"] == 1 && d["range"] == range), "{diagnostics:?}");
    }
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1602: the enum of `[Color...]` hovers as the enum and leads to its declaration.
#[test]
fn lsp_an_enum_spread_names_its_enum() {
    let dir = scratch("enum-spread");
    let text = "module app;\nenum Color = (red, green);\nmain() is int {\n    let all = [Color.red, Color...];\n    all.size();\n}\n";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&main, text);
    client.settle(&main);
    assert_eq!(client.diagnostics(&main), Some(vec![]));
    let hover = client.at("textDocument/hover", &main, 3, 28);
    assert!(hover["contents"]["value"].as_str().unwrap_or_default().contains("enum Color"), "{hover}");
    let definition = client.at("textDocument/definition", &main, 3, 28);
    assert_eq!(definition["range"]["start"]["line"], json!(1), "{definition}");
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1546: an error that knows the right text offers it as a quick fix, and a regex group is a variable to rename.
#[test]
fn lsp_a_regex_mistake_has_a_quick_fix_and_a_group_is_renamed_in_its_pattern() {
    let dir = scratch("regex");
    let wrong = "module app;\nmain() is int {\n    let found = \"ab\" =~ m/(?P<x>a)/;\n    if found { 1; } else { 0; }\n}\n";
    let main = write(&dir, "main.ok", wrong);
    let mut client = Lsp::new();
    client.open(&main, wrong);
    let range = json!({"start": {"line": 2, "character": 30}, "end": {"line": 2, "character": 30}});
    let ask = |range: &Value| json!({"textDocument": {"uri": main}, "range": range, "context": {"diagnostics": []}});
    let actions = client.request("textDocument/codeAction", ask(&range));
    assert_eq!(actions.as_array().map(Vec::len), Some(1), "{actions}");
    assert_eq!((&actions[0]["title"], &actions[0]["kind"]), (&json!("Write m/(?<x>a)/"), &json!("quickfix")));
    let edit = &actions[0]["edit"]["changes"][&main][0];
    assert_eq!(edit["newText"], json!("m/(?<x>a)/"), "{actions}");
    assert_eq!(edit["range"], json!({"start": {"line": 2, "character": 24}, "end": {"line": 2, "character": 35}}));
    let elsewhere = json!({"start": {"line": 3, "character": 4}, "end": {"line": 3, "character": 4}});
    assert_eq!(client.request("textDocument/codeAction", ask(&elsewhere)), json!([]));

    let right = "module app;\nmain() is int {\n    if \"ab\" =~ m/(?<key>a)/ && key == \"a\" { key.length(); } else { 0; }\n}\n";
    client.change(&main, 2, right);
    client.settle(&main);
    assert_eq!(client.diagnostics(&main), Some(vec![]));
    let hover = client.at("textDocument/hover", &main, 2, 33);
    assert!(hover["contents"]["value"].as_str().is_some_and(|text| text.contains("key is string")), "{hover}");
    let params = json!({"textDocument": {"uri": main}, "position": {"line": 2, "character": 33}, "newName": "found"});
    let edits = client.request("textDocument/rename", params);
    let places: Vec<u64> = edits["changes"][&main].as_array().unwrap().iter().map(|edit| edit["range"]["start"]["character"].as_u64().unwrap()).collect();
    assert_eq!(places, [20, 31, 44], "{edits}");
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn lsp_keyed_family_rechecks_imports_and_offers_source_actions() {
    let dir = scratch("keyed-actions");
    let library = "module messages;\nobject Messages { Messages();\n    text(=> \"hello\", name is string) is string { name; }\n} \n";
    let lib = write(&dir, "messages.ok", library);
    let wrong = "module app;\nimport \"messages\" take Messages;\nmain() is int { Messages().text(=> \"helo\", name: \"Ada\"); 0; }\n";
    let main = write(&dir, "main.ok", wrong);
    let mut client = Lsp::new();
    client.open(&lib, library);
    client.open(&main, wrong);
    let range = json!({"start": {"line": 2, "character": 36}, "end": {"line": 2, "character": 36}});
    let actions = client.request("textDocument/codeAction", json!({"textDocument": {"uri": main}, "range": range, "context": {"diagnostics": []}}));
    let actions = actions.as_array().expect("actions");
    assert!(actions.iter().any(|action| action["title"] == "Write \"hello\""), "{actions:?}");
    let add = actions.iter().find(|action| action["title"] == "Add key").expect("Add key action");
    assert!(add["edit"]["changes"][&lib][0]["newText"].as_str().unwrap().contains("text(=> \"helo\")"));
    let right = wrong.replace("helo", "hello");
    client.change(&main, 2, &right);
    client.settle(&main);
    assert!(client.diagnostics(&main).unwrap().iter().all(|(_, severity, _)| *severity != 1));
    client.change(&lib, 2, &library.replace("hello", "renamed"));
    client.settle(&main);
    assert!(client.diagnostics(&main).unwrap().iter().any(|(_, _, message)| message.contains("has no key")));
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn lsp_typed_key_navigation_and_signature_select_the_flat_action() {
    let dir = scratch("typed-keys");
    let text = "module app;\nobject Status {\n    Status();\n    code(=> 200, value is int) is int { value; }\n    code(=> 404 as code, message is string) is int { code; }\n}\nconst MISSING = 404;\nmain() is int { Status().code(=> MISSING, message: \"Ada\"); 0; }\n";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&main, text);
    client.settle(&main);
    assert!(errors(&client.diagnostics(&main).unwrap()).is_empty());
    let line = text.lines().nth(7).unwrap();
    let at = line.find("message:").unwrap() as u32;
    let signature = client.at("textDocument/signatureHelp", &main, 7, at);
    let label = signature["signatures"][0]["label"].as_str().unwrap();
    assert!(label.contains("=> 404") && label.contains("message is string") && !label.contains("value is int"), "{signature}");
    assert_eq!(signature["activeParameter"], json!(1));
    let at = line.find(".code").unwrap() as u32 + 2;
    let definition = client.at("textDocument/definition", &main, 7, at);
    assert_eq!(definition["range"]["start"]["line"], json!(4), "{definition}");
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn lsp_keyed_review_regressions_preserve_selection_names_and_visibility() {
    let dir = scratch("keyed-review");
    let text = "module app;\nobject A { A(); f(=> 1, x is int) is int { x; } f(=> 2, y is string, z is int = 1) is int { z; } hidden f(=> 3) is int { 3; } }\nmain() is int { let a = A(); a.f(=> 2, y: 42); 0; }\n";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&main, text);
    client.settle(&main);
    let line = text.lines().nth(2).unwrap();
    let at = line.find("y:").unwrap() as u32 + 2;
    let signature = client.at("textDocument/signatureHelp", &main, 2, at);
    assert!(signature["signatures"][0]["label"].as_str().unwrap().contains("=> 2, y is string"), "{signature}");
    assert_eq!(signature["activeParameter"], json!(1));
    let diagnostics = client.diagnostics(&main).unwrap();
    assert!(diagnostics.iter().any(|(_, _, message)| message.contains("argument \"y\" must be string, got int")), "{diagnostics:?}");
    let partial = text.replace("y: 42", "");
    client.change(&main, 2, &partial);
    let line = partial.lines().nth(2).unwrap();
    let at = line.find("=> 2, ").unwrap() as u32 + 6;
    let items = client.at("textDocument/completion", &main, 2, at);
    let items = items.as_array().unwrap();
    for name in ["y:", "z:"] { assert!(items.iter().any(|item| item["label"] == name), "{items:?}"); }
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn lsp_second_review_async_keys_and_equivalent_partial_selectors() {
    let dir = scratch("keyed-second-review");
    let text = "module app;\nconst TWO = 1 + 1;\nobject A { A(); async f(=> 1) is int { 1; } f(=> 2, y is string) is int { 2; } hidden f(=> 3) is int { 3; } }\nmain() is int { let a = A(); a.f(=> 2, \"x\"); 0; }\n";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&main, text);
    client.settle(&main);
    assert!(client.diagnostics(&main).unwrap().iter().any(|(_, _, message)| message.contains("hidden action `f(=> 3)`")));
    assert!(client.diagnostics(&main).unwrap().iter().all(|(_, _, message)| !message.contains("$key$")));
    let mut version = 1;
    for key in ["", "2, ", "0x2, ", "TWO, "] {
        version += 1;
        let partial = text.replace("=> 2, \"x\"", &format!("=> {key}"));
        client.change(&main, version, &partial);
        let line = partial.lines().nth(3).unwrap();
        let at = (line.find("=> ").unwrap() + 3 + key.len()) as u32;
        let items = client.at("textDocument/completion", &main, 3, at);
        let items = items.as_array().unwrap();
        if key.is_empty() {
            for key in ["1", "2"] { assert!(items.iter().any(|item| item["label"] == key), "{items:?}"); }
        } else {
            assert!(items.iter().any(|item| item["label"] == "y:"), "{key}: {items:?}");
            let signature = client.at("textDocument/signatureHelp", &main, 3, at);
            assert!(signature["signatures"][0]["label"].as_str().unwrap().contains("=> 2, y is string"), "{signature}");
        }
        version += 1;
        client.change(&main, version, text);
        client.settle(&main);
    }
    let commented = text.replace("a.f(=>", "a.f(/* hi */ =>");
    version += 1;
    client.change(&main, version, &commented);
    client.settle(&main);
    let at = (commented.lines().nth(3).unwrap().find("\"x\"").unwrap() + 1) as u32;
    assert!(!client.at("textDocument/signatureHelp", &main, 3, at).is_null());
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn lsp_inaccessible_enum_is_absent_from_key_fixes_and_completion() {
    let dir = scratch("keyed-inaccessible-enum");
    let library = "module lib; enum E = (a,b); const Ea = E.b; object A { A(); f(=> E.a) is int { 1; } }";
    let lib = write(&dir, "lib.ok", library);
    let text = "module app;\nimport \"lib\" take A, Ea;\nmain() is int { let a = A(); a.f(=> Ea); }\n";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&lib, library);
    client.open(&main, text);
    client.settle(&main);
    let at = text.lines().nth(2).unwrap().find("Ea").unwrap() as u32;
    let range = json!({"start": {"line": 2, "character": at}, "end": {"line": 2, "character": at + 2}});
    let actions = client.request("textDocument/codeAction", json!({"textDocument": {"uri": main}, "range": range, "context": {"diagnostics": []}}));
    assert!(!actions.to_string().contains("E.a"), "{actions}");
    let partial = text.replace("=> Ea", "=> ");
    client.change(&main, 2, &partial);
    let at = (partial.lines().nth(2).unwrap().find("=> ").unwrap() + 3) as u32;
    let items = client.at("textDocument/completion", &main, 2, at);
    assert!(!items.as_array().unwrap().iter().any(|item| item["label"] == "E.a"), "{items}");
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn lsp_third_review_scope_and_canonical_keys_in_unfinished_calls() {
    let dir = scratch("keyed-third-selectors");
    let library = "module lib; const TWO = 1 + 1;";
    let lib = write(&dir, "lib.ok", library);
    let text = "module app;\nimport \"lib\" as l;\nconst k = 1;\nobject A { A(); f(=> 0, z is string) is int { 0; } f(=> 1, x is int) is int { x; } f(=> 2, y is string) is int { 2; } g(=> 2 as k) is int { self.f(/* hi */ => k, \"ok\"); } }\nmain() is int { let a = A(); a.f(=> 2, \"ok\"); 0; }\n";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&lib, library);
    client.open(&main, text);
    client.settle(&main);
    assert!(errors(&client.diagnostics(&main).unwrap()).is_empty());
    let line = text.lines().nth(3).unwrap();
    let signature = client.at("textDocument/signatureHelp", &main, 3, line.find("\"ok\"").unwrap() as u32);
    assert!(signature["signatures"][0]["label"].as_str().unwrap().contains("=> 2, y is string"), "{signature}");
    let mut version = 1;
    for (key, param, line_number) in [("k", "y", 3), ("/* a */ k /* b */", "y", 3), ("l.TWO", "y", 4), ("/* a */ l /* b */ . TWO /* c */", "y", 4), ("0", "z", 4), ("0x0", "z", 4), ("-0", "z", 4), ("-0x0", "z", 4)] {
        let line = text.lines().nth(line_number).unwrap();
        let start = line.find(if line_number == 3 { "=> k" } else { "=> 2" }).unwrap();
        let mut partial = text.lines().take(line_number).collect::<Vec<_>>().join("\n");
        partial.push('\n');
        partial.push_str(&format!("{}=> {key}, ", &line[..start]));
        version += 1;
        client.change(&main, version, &partial);
        let at = partial.lines().last().unwrap().len() as u32;
        let signature = client.at("textDocument/signatureHelp", &main, line_number as u32, at);
        assert!(signature["signatures"][0]["label"].as_str().unwrap_or("").contains(&format!("{param} is string")), "{key}: {signature}");
        let items = client.at("textDocument/completion", &main, line_number as u32, at);
        assert!(items.as_array().unwrap().iter().any(|item| item["label"] == format!("{param}:")), "{key}: {items}");
        version += 1;
        client.change(&main, version, text);
        client.settle(&main);
    }
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn lsp_third_review_shadowed_edits_variadic_snippets_and_internal_names() {
    let dir = scratch("keyed-third-edits");
    let library = "module lib; enum E = (a,b); const Eb = E.b; object A { A(); f(=> E.a, x is int) is int { x; } }";
    let lib = write(&dir, "lib.ok", library);
    let text = "module app;\nimport \"lib\" as l;\nimport \"lib\" take Eb;\nmain() is int { let a = l.A(); let l = 1; a.f(=> Eb, 1); }\n";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&lib, library);
    client.open(&main, text);
    client.settle(&main);
    let at = text.lines().nth(3).unwrap().find("Eb").unwrap() as u32;
    let range = json!({"start": {"line": 3, "character": at}, "end": {"line": 3, "character": at + 2}});
    let actions = client.request("textDocument/codeAction", json!({"textDocument": {"uri": main}, "range": range, "context": {"diagnostics": []}}));
    assert!(!actions.to_string().contains("l.E.a"), "{actions}");
    let partial = text.replace("=> Eb", "=> ");
    client.change(&main, 2, &partial);
    let at = (partial.lines().nth(3).unwrap().find("=> ").unwrap() + 3) as u32;
    let items = client.at("textDocument/completion", &main, 3, at);
    assert!(!items.to_string().contains("l.E.a"), "{items}");
    let variadic = "module app;\nobject B { B(); f(=> 1, x is int, v is ...int) is int { x; } }\nmain() is int { let b = B(); b.f(=> 1, 2, 3); }\n";
    client.change(&main, 3, variadic);
    client.settle(&main);
    let partial = variadic.replace("f(=> 1, 2, 3)", "");
    client.change(&main, 4, &partial);
    let at = (partial.lines().nth(2).unwrap().find("b.;").unwrap() + 2) as u32;
    let items = client.at("textDocument/completion", &main, 2, at);
    assert!(items.as_array().unwrap().iter().any(|item| item["insertText"] == "f(=> 1, ${1:x}, ${2:v})"), "{items}");
    let invalid = "module app; role R { fake {} } object B { B(); step(=> 1) is ^B { self; } } main() is int { R.fake(1, x: 2); let b = B(); b = B(); 0; }";
    client.change(&main, 5, invalid);
    client.settle(&main);
    let diagnostics = client.diagnostics(&main).unwrap();
    assert!(diagnostics.iter().any(|(_, _, message)| message.contains("takes named arguments only")), "{diagnostics:?}");
    assert!(diagnostics.iter().all(|(_, _, message)| !message.contains("$fake") && !message.contains("$key$")), "{diagnostics:?}");
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

/// #1951: the editor says of a package the project does not declare what the build says, however the path is written.
#[test]
fn lsp_an_undeclared_package_is_told_for_every_spelling_of_its_path() {
    let dir = scratch("undeclared");
    write(&dir, "blade.toml", "[module]\nname = \"app\"\n\n[build]\nentry = \"src/main.ok\"\n");
    write(&dir, "pkg/money/blade.toml", "[module]\nname = \"money\"\nversion = \"1.0.0\"\n");
    write(&dir, "pkg/money/src/api.ok", "module money/api;\nobject Money { Money(); n() is int { 1; } }\n");
    let text = |path: &str| format!("module app;\nimport \"{path}\" take Money;\nmain() is int {{ Money().n(); }}\n");
    let main = write(&dir, "src/main.ok", &text("pkg/money/src/api"));
    let mut client = Lsp::new();
    client.open(&main, &text("pkg/money/src/api"));
    for (version, path) in [(2, "pkg/money/src/api"), (3, "../pkg/money/src/api"), (4, "./../src/../pkg/money/src/api")] {
        client.change(&main, version, &text(path));
        client.settle(&main);
        let found = errors(&client.diagnostics(&main).unwrap());
        assert!(found.iter().any(|(line, message)| *line == 1 && message.contains("\"money\" is not a dependency")), "{path}: {found:?}");
    }
    write(&dir, "blade.toml", "[module]\nname = \"app\"\n\n[build]\nentry = \"src/main.ok\"\n\n[dependencies]\nmoney = \"1.0.0\"\n");
    client.change(&main, 5, &text("../pkg/money/src/api"));
    client.settle(&main);
    assert_eq!(errors(&client.diagnostics(&main).unwrap()), []);
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}
