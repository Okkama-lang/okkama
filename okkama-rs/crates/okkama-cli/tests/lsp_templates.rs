//! #1624: template buffers are virtual Okkama modules; all editor positions stay in the template.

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
}

impl Lsp {
    fn new() -> Self {
        Self::with(json!({}))
    }

    /// A client with `capabilities`.
    fn with(capabilities: Value) -> Self {
        Self::with_std(capabilities, &tree::std_dir())
    }

    fn with_std(capabilities: Value, stdlib: &Path) -> Self {
        let mut child = okkama()
            .env("OKKAMA_STDLIB_DIR", stdlib)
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
        let mut client = Self {
            child,
            input,
            messages,
            next: 0,
            published: HashMap::new(),
        };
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
            let message = self
                .messages
                .recv_timeout(Duration::from_secs(90))
                .expect("an LSP response within 90 seconds");
            if message["method"] == "textDocument/publishDiagnostics" {
                let params = &message["params"];
                let diagnostics = params["diagnostics"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                self.published.insert(
                    params["uri"].as_str().unwrap().to_string(),
                    (params["version"].clone(), diagnostics),
                );
            }
            if message.get("method").is_some() && message.get("id").is_some() {
                continue;
            }
            if message.get("id") == Some(&json!(id)) {
                assert!(message.get("error").is_none(), "{message}");
                return message["result"].clone();
            }
        }
    }

    fn open(&mut self, uri: &str, text: &str) {
        self.notify("textDocument/didOpen", json!({"textDocument": {"uri": uri, "version": 1, "languageId": if uri.ends_with(".tok") { "okkama-template" } else { "okkama" }, "text": text}}));
    }

    fn change(&mut self, uri: &str, version: i32, text: &str) {
        self.notify("textDocument/didChange", json!({"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": text}]}));
    }

    /// Wait until every pending check has run (a request runs them first).
    fn settle(&mut self, uri: &str) {
        self.request(
            "textDocument/documentSymbol",
            json!({"textDocument": {"uri": uri}}),
        );
    }

    /// The last diagnostics of `uri`: (line, severity, message); `None` when none were published.
    fn diagnostics(&self, uri: &str) -> Option<Vec<(u64, u64, String)>> {
        self.published.get(uri).map(|(_, found)| {
            found
                .iter()
                .map(|d| {
                    (
                        d["range"]["start"]["line"].as_u64().unwrap(),
                        d["severity"].as_u64().unwrap(),
                        d["message"].as_str().unwrap().to_string(),
                    )
                })
                .collect()
        })
    }

    fn version(&self, uri: &str) -> Value {
        self.published
            .get(uri)
            .map(|(version, _)| version.clone())
            .unwrap_or(Value::Null)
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
    let dir = std::env::temp_dir().join(format!(
        "okkama-lsp-templates-{name}-{}",
        std::process::id()
    ));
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

const BLOG: &str = "module blog;
object Post {
    has title is string;
    Post(:title);
    cap Card {
        title is string { title; }
    }
}
";
const TEMPLATE: &str = "% import \"blog\" take Post;\n% template Card (post is Post::Card);\n<p><%= post::title %></p>\n";
const MAIN: &str = "module main;\nimport \"blog\" take Post;\nimport \"views/card\" take Card;\nmain() is int { Card(post: Post(title: \"Hello\")::Card).html(); 0; }\n";

fn project(name: &str) -> PathBuf {
    let dir = scratch(name);
    write(
        &dir,
        "blade.toml",
        "[module]\nname = \"sample\"\n[build]\nentry = \"main.ok\"\n",
    );
    write(&dir, "blog.ok", BLOG);
    dir
}

fn no_errors(client: &Lsp, uri: &str) {
    let found = client
        .diagnostics(uri)
        .expect("diagnostics published for the template");
    assert!(
        found.iter().all(|(_, severity, _)| *severity != 1),
        "{found:?}"
    );
}

#[test]
fn template_buffers_support_hover_completion_definition_and_symbols() {
    let dir = project("answers");
    let template = write(&dir, "views/card.tok", "% template Old ();\n");
    let main = write(&dir, "main.ok", MAIN);
    let mut client = Lsp::new();
    // The buffer has never been saved; the LSP must generate it rather than read the disk's Old template.
    client.open(&template, TEMPLATE);
    client.settle(&template);
    no_errors(&client, &template);
    assert!(
        !dir.join("target/generated/views/card.ok").exists(),
        "the LSP must never write beside the user's template"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("views/card.tok")).unwrap(),
        "% template Old ();\n"
    );

    for (line, character) in [(1, 18), (2, 8)] {
        let hover = client.at("textDocument/hover", &template, line, character);
        assert!(
            hover["contents"]["value"]
                .as_str()
                .unwrap_or_default()
                .contains("Post::Card"),
            "{hover}"
        );
        let start = &hover["range"]["start"];
        assert_eq!(start["line"], json!(line), "{hover}");
    }
    let parameter = client.at("textDocument/definition", &template, 2, 8);
    assert_eq!(parameter["uri"], json!(template), "{parameter}");
    assert_eq!(
        parameter["range"]["start"],
        json!({"line": 1, "character": 17}),
        "{parameter}"
    );
    let definition = client.at("textDocument/definition", &template, 2, 15);
    assert_eq!(
        definition["uri"],
        json!(uri(&dir.join("blog.ok"))),
        "{definition}"
    );
    assert_eq!(
        definition["range"]["start"]["line"],
        json!(5),
        "{definition}"
    );

    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": template}}),
    );
    let card = symbols
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "Card")
        .expect("template symbol");
    assert_eq!(
        card["selectionRange"]["start"],
        json!({"line": 1, "character": 11}),
        "{symbols}"
    );
    let post = card["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "post")
        .expect("parameter symbol");
    assert_eq!(
        post["selectionRange"]["start"],
        json!({"line": 1, "character": 17}),
        "{symbols}"
    );

    client.open(&main, MAIN);
    client.settle(&main);
    no_errors(&client, &main);
    let definition = client.at("textDocument/definition", &main, 3, 17);
    assert_eq!(definition["uri"], json!(template), "{definition}");
    assert_eq!(
        definition["range"]["start"]["line"],
        json!(1),
        "{definition}"
    );

    let incomplete = TEMPLATE.replace("post::title", "post::");
    client.change(&template, 2, &incomplete);
    let completion = client.at("textDocument/completion", &template, 2, 14);
    let items = completion
        .as_array()
        .or_else(|| completion["items"].as_array())
        .expect("completions");
    assert!(
        items.iter().any(|item| item["label"] == "title"),
        "{completion}"
    );
    assert_eq!(client.version(&template), json!(2));

    client.change(&template, 3, TEMPLATE);
    client.settle(&template);
    no_errors(&client, &template);

    // A closed generated module on disk also redirects to the template through its source map.
    write(&dir, "views/card.tok", TEMPLATE);
    client.notify(
        "textDocument/didClose",
        json!({"textDocument": {"uri": template}}),
    );
    write(
        &dir,
        "target/generated/views/card.ok",
        "// Generated by std:template2/generate from views/card.tok. Do not edit.\nmodule views/card;\nimport \"blog\" take Post;\nobject Card {\n    Card(post is Post::Card) {}\n    html() is string { \"\"; }\n}\n// okkama-source-map v1 \"views/card.tok\" 4:8:4:2:12 5:5:4:2:12\n",
    );
    client.change(&main, 2, MAIN);
    client.settle(&main);
    no_errors(&client, &main);
    let definition = client.at("textDocument/definition", &main, 3, 17);
    assert_eq!(definition["uri"], json!(template), "{definition}");
    assert_eq!(
        definition["range"]["start"],
        json!({"line": 1, "character": 11}),
        "{definition}"
    );
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn template_compile_and_generation_errors_are_published_at_template_positions() {
    let dir = project("diagnostics");
    let template = write(&dir, "views/card.tok", TEMPLATE);
    let mut client = Lsp::new();
    client.open(&template, TEMPLATE);
    client.settle(&template);
    no_errors(&client, &template);
    let typo = TEMPLATE.replace("post::title", "post::titel");
    client.change(&template, 2, &typo);
    client.settle(&template);
    let diagnostics = &client.published[&template].1;
    let error = diagnostics
        .iter()
        .find(|d| d["severity"] == 1 && d["message"].as_str().unwrap_or_default().contains("titel"))
        .expect("unknown member diagnostic");
    assert_eq!(error["range"]["start"]["line"], json!(2), "{diagnostics:?}");
    let column = error["range"]["start"]["character"].as_u64().unwrap();
    assert!(
        (7..18).contains(&column),
        "diagnostic must touch post::titel: {error}"
    );
    assert_eq!(client.version(&template), json!(2));

    let unsafe_context = TEMPLATE.replace(
        "<p><%= post::title %></p>",
        "<script><%= post::title %></script>",
    );
    client.change(&template, 3, &unsafe_context);
    client.settle(&template);
    let diagnostics = &client.published[&template].1;
    let error = diagnostics
        .iter()
        .find(|d| d["severity"] == 1)
        .expect("HTML context generation error");
    assert_eq!(error["range"]["start"]["line"], json!(2), "{diagnostics:?}");
    assert!(
        error["range"]["start"]["character"].as_u64().unwrap() >= 8,
        "{error}"
    );
    assert_eq!(client.version(&template), json!(3));
    assert!(!dir.join("target/generated/views/card.ok").exists());

    client.change(&template, 4, TEMPLATE);
    client.settle(&template);
    no_errors(&client, &template);
    assert_eq!(client.version(&template), json!(4));
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn template_signatures_generation_failure_close_and_generated_notice() {
    let dir = project("signature");
    let template = write(&dir, "views/card.tok", TEMPLATE);
    let mut client = Lsp::new();
    let text = format!("{TEMPLATE}% let extra = Post(title: \"x\");\n");
    client.open(&template, &text);
    client.settle(&template);
    no_errors(&client, &template);
    let signature = client.at("textDocument/signatureHelp", &template, 3, 19);
    assert!(
        signature["signatures"].as_array().is_some_and(|items| items
            .iter()
            .any(|item| item["label"].as_str().unwrap_or_default().contains("title"))),
        "{signature}"
    );
    // An error on the first generation still has to be cleared when the buffer closes.
    client.notify(
        "textDocument/didClose",
        json!({"textDocument": {"uri": template}}),
    );
    client.open(&template, "% template Card ();\n<% end %>\n");
    client.settle(&template);
    assert!(
        client
            .diagnostics(&template)
            .unwrap()
            .iter()
            .any(|(_, severity, _)| *severity == 1)
    );
    client.notify(
        "textDocument/didClose",
        json!({"textDocument": {"uri": template}}),
    );
    client.settle(&template);
    assert_eq!(client.diagnostics(&template), Some(vec![]));
    let generated_text = "// Generated by std:template2/generate from views/card.tok. Do not edit.\nmodule views/card;\nobject Card { Card(); }\n// okkama-source-map v1 \"views/card.tok\" 3:8:4:2:12\n";
    let generated = write(&dir, "target/generated/views/card.ok", generated_text);
    client.open(&generated, generated_text);
    client.settle(&generated);
    assert!(
        client
            .diagnostics(&generated)
            .unwrap()
            .iter()
            .any(|(_, severity, message)| *severity == 3
                && message.contains("Generated from views/card.tok"))
    );
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn template_calls_resolve_other_open_templates_and_their_parameters() {
    let dir = project("partials");
    let card = write(&dir, "views/card.tok", TEMPLATE);
    let text = "% import \"views/card\" take Card;\n% import \"blog\" take Post;\n% template Page(post is Post::Card);\n<%= Card(:post) %>\n";
    let page = write(&dir, "views/page.tok", text);
    let mut client = Lsp::new();
    client.open(&card, TEMPLATE);
    client.open(&page, text);
    client.settle(&page);
    no_errors(&client, &page);
    let target = client.at("textDocument/definition", &page, 3, 5);
    assert_eq!(target["uri"], json!(card), "{target}");
    assert_eq!(
        target["range"]["start"],
        json!({"line": 1, "character": 11})
    );
    let signature = client.at("textDocument/signatureHelp", &page, 3, 10);
    assert!(
        signature["signatures"].as_array().is_some_and(|items| items
            .iter()
            .any(|item| item["label"].as_str().unwrap_or_default().contains("post"))),
        "{signature}"
    );
    assert!(!dir.join("target/generated/views/card.ok").exists());
    assert!(!dir.join("target/generated/views/page.ok").exists());
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shortened_invalid_snapshot_invalidates_importers_and_recovers() {
    let dir = project("invalid-snapshot");
    let tok = write(&dir, "views/card.tok", TEMPLATE);
    let main = write(&dir, "main.ok", MAIN);
    let mut client = Lsp::new();
    client.open(&tok, TEMPLATE);
    client.settle(&tok);
    client.open(&main, MAIN);
    client.settle(&tok);
    no_errors(&client, &main);
    // A stale generated file on disk must be shadowed by the failed virtual module too.
    write(
        &dir,
        "target/generated/views/card.ok",
        "module views/card; import \"blog\" take Post; object Card { Card(post is Post::Card) {} html() is string { \"\"; } }",
    );
    client.change(&tok, 2, "<%");
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": tok}}),
    );
    assert!(
        symbols.is_null() || symbols.as_array().is_some_and(Vec::is_empty),
        "{symbols}"
    );
    assert_eq!(client.version(&tok), json!(2));
    assert!(
        client
            .diagnostics(&tok)
            .unwrap()
            .iter()
            .any(|(_, severity, _)| *severity == 1)
    );
    assert!(
        client
            .diagnostics(&main)
            .unwrap()
            .iter()
            .any(|(_, severity, _)| *severity == 1)
    );
    assert!(client.at("textDocument/definition", &main, 3, 17).is_null());
    client.change(&tok, 3, TEMPLATE);
    client.settle(&tok);
    no_errors(&client, &tok);
    no_errors(&client, &main);
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn importer_sorting_first_sees_new_template_signature_in_same_batch() {
    let dir = project("batch-signature");
    let ztext = "% template Z(value is int);\n<%= value %>\n";
    let atext = "% import \"z\" take Z;\n% template A();\n<%= Z(value: 1) %>\n";
    let a = write(&dir, "a.tok", atext);
    let z = write(&dir, "z.tok", ztext);
    let mut client = Lsp::new();
    client.open(&z, ztext);
    client.open(&a, atext);
    client.settle(&a);
    no_errors(&client, &a);
    client.change(&z, 2, &ztext.replace("value is int", "value is string"));
    client.settle(&a);
    assert!(
        client
            .diagnostics(&a)
            .unwrap()
            .iter()
            .any(|(_, severity, _)| *severity == 1)
    );
    client.change(&z, 3, ztext);
    client.settle(&a);
    no_errors(&client, &a);
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn virtual_template_and_unsaved_ok_exclude_themselves_from_import_search() {
    let dir = project("self-import");
    let mut client = Lsp::new();
    for (file, text) in [
        (
            "json.tok",
            "% import \"json\" take Json;\n% template Page();\n",
        ),
        (
            "json.ok",
            "module local_json;\nimport \"json\" take Json;\n",
        ),
    ] {
        let document = uri(&dir.join(file));
        client.open(&document, text);
        client.settle(&document);
        no_errors(&client, &document);
        client.notify(
            "textDocument/didClose",
            json!({"textDocument": {"uri": document}}),
        );
    }
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_tree(&path, &target);
        } else {
            std::fs::copy(path, target).unwrap();
        }
    }
}

#[test]
fn generator_rebuilds_from_disk_and_buffers_and_retries_failed_builds() {
    let dir = project("generator-rebuild");
    let stdlib = dir.join("std");
    copy_tree(&tree::std_dir(), &stdlib);
    let generate = stdlib.join("template2/generate.ok");
    let original = std::fs::read_to_string(&generate).unwrap();
    let tok = write(&dir, "page.tok", "% template Page();\n");
    let mut client = Lsp::with_std(json!({}), &stdlib);
    client.open(&tok, "% template Page();\n");
    client.settle(&tok);
    no_errors(&client, &tok);
    std::fs::write(&generate, "broken generator").unwrap();
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({"changes": [{"uri": uri(&generate), "type": 2}]}),
    );
    client.settle(&tok);
    assert!(
        client
            .diagnostics(&tok)
            .unwrap()
            .iter()
            .any(|(_, severity, _)| *severity == 1)
    );
    // Retry without invalidating an error cache: repaired disk build succeeds on save.
    std::fs::write(&generate, &original).unwrap();
    client.notify(
        "textDocument/didSave",
        json!({"textDocument": {"uri": tok}}),
    );
    client.settle(&tok);
    no_errors(&client, &tok);
    let generator_uri = uri(&generate);
    client.open(&generator_uri, "broken buffer");
    client.settle(&tok);
    assert!(
        client
            .diagnostics(&tok)
            .unwrap()
            .iter()
            .any(|(_, severity, _)| *severity == 1)
    );
    client.change(&generator_uri, 2, &original);
    client.settle(&tok);
    no_errors(&client, &tok);
    // A successful rebuild must execute changed code, rather than cached bytecode.
    let changed = "module template2/generate; import \"io/stdout\" take Stderr; main() is int { Stderr().writeln(\"rebuilt generator\"); 1; }";
    client.change(&generator_uri, 3, changed);
    client.settle(&tok);
    assert!(
        client
            .diagnostics(&tok)
            .unwrap()
            .iter()
            .any(|(_, _, message)| message.contains("rebuilt generator"))
    );
    client.change(&generator_uri, 4, &original);
    client.settle(&tok);
    no_errors(&client, &tok);
    std::fs::write(&generate, changed).unwrap();
    client.notify(
        "textDocument/didClose",
        json!({"textDocument": {"uri": generator_uri}}),
    );
    client.settle(&tok);
    assert!(
        client
            .diagnostics(&tok)
            .unwrap()
            .iter()
            .any(|(_, _, message)| message.contains("rebuilt generator"))
    );
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn hanging_generator_does_not_block_ok_hover_and_superseded_results_are_discarded() {
    let dir = project("generator-hang");
    let stdlib = dir.join("std");
    copy_tree(&tree::std_dir(), &stdlib);
    let generator = stdlib.join("template2/generate.ok");
    let original = std::fs::read_to_string(&generator).unwrap();
    std::fs::write(
        &generator,
        "module template2/generate; main() is int { loop {} 0; }",
    )
    .unwrap();
    let tok = write(&dir, "page.tok", "% template Page();\n");
    let ordinary = write(
        &dir,
        "ordinary.ok",
        "module ordinary; main() is int { let value = 42; value; }\n",
    );
    let mut client = Lsp::with_std(json!({}), &stdlib);
    client.open(
        &ordinary,
        "module ordinary; main() is int { let value = 42; value; }\n",
    );
    client.open(&tok, "% template Page();\n");
    let start = std::time::Instant::now();
    let hover = client.at("textDocument/hover", &ordinary, 0, 50);
    assert!(!hover.is_null(), "{hover}");
    assert!(start.elapsed() < Duration::from_secs(3));
    client.settle(&tok);
    assert!(
        client
            .diagnostics(&tok)
            .unwrap()
            .iter()
            .any(|(_, _, message)| message.contains("template generator timed out")),
        "{:?}",
        client.diagnostics(&tok)
    );
    // Start another hanging run, then supersede its version while it runs.
    client.change(&tok, 2, "% template Old();\n");
    client.at("textDocument/hover", &ordinary, 0, 50);
    std::fs::write(&generator, original).unwrap();
    client.change(&tok, 3, "% template Current();\n");
    client.settle(&tok);
    no_errors(&client, &tok);
    assert_eq!(client.version(&tok), json!(3));
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": tok}}),
    );
    assert!(
        symbols
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["name"] == "Current"),
        "{symbols}"
    );
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn malformed_disk_maps_keep_definition_in_generated_file() {
    let dir = project("malformed-map");
    write(&dir, "views/card.tok", TEMPLATE);
    let main = write(&dir, "main.ok", MAIN);
    let generated = dir.join("target/generated/views/card.ok");
    std::fs::create_dir_all(generated.parent().unwrap()).unwrap();
    let mut client = Lsp::new();
    for (index, entries) in [
        "garbage",
        "4:8:999:2:12",
        "4:8:4:99:12",
        "4:8:4:2:1",
        "4:8:x:4:2:12",
    ]
    .iter()
    .enumerate()
    {
        std::fs::write(&generated, format!("// Generated by std:template2/generate\nmodule views/card;\nimport \"blog\" take Post;\nobject Card {{ Card(post is Post::Card) {{}} html() is string {{ \"\"; }} }}\n// okkama-source-map v1 \"views/card.tok\" {entries}\n")).unwrap();
        if index == 0 {
            client.open(&main, MAIN);
        } else {
            client.change(&main, index as i32 + 1, MAIN);
        }
        client.settle(&main);
        no_errors(&client, &main);
        let target = client.at("textDocument/definition", &main, 3, 17);
        assert_eq!(target["uri"], json!(uri(&generated)), "{entries}: {target}");
    }
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn generation_failure_reconciles_previously_published_dependency_diagnostics() {
    let dir = project("dependency-diagnostics");
    let tok = write(&dir, "views/card.tok", TEMPLATE);
    let blog = write(&dir, "blog.ok", &BLOG.replace("{ title; }", "{ missing; }"));
    let mut client = Lsp::new();
    client.open(&tok, TEMPLATE);
    client.settle(&tok);
    assert!(
        client
            .diagnostics(&blog)
            .unwrap()
            .iter()
            .any(|(_, severity, _)| *severity == 1)
    );
    client.change(&tok, 2, "<%");
    client.settle(&tok);
    assert_eq!(client.diagnostics(&blog), Some(vec![]));
    assert!(
        client
            .diagnostics(&tok)
            .unwrap()
            .iter()
            .any(|(_, severity, _)| *severity == 1)
    );
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn real_module_conflicts_with_generated_template_overlay() {
    let dir = project("real-conflict");
    let tok = write(&dir, "views/card.tok", TEMPLATE);
    let main = write(&dir, "main.ok", MAIN);
    write(&dir, "views/card.ok", "module handwritten;\n");
    let mut client = Lsp::new();
    client.open(&tok, TEMPLATE);
    client.settle(&tok);
    client.open(&main, MAIN);
    client.settle(&main);
    assert!(client.diagnostics(&main).unwrap().iter().any(|(_, severity, message)|
        *severity == 1 && message.contains("and its generated module")));
    assert!(!dir.join("target/generated/views/card.ok").exists());
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn named_render_names_complete_define_and_report_invalid_calls() {
    let dir = project("named-render");
    write(&dir, "blade.toml", "[module]\nname = \"sample\"\n[[generate]]\ninputs = [\"views/**/*.tok\"]\ngenerator = \"std:template2/generate\"\n");
    let tok = write(&dir, "views/admin/users.tok", "<p>users</p>");
    let text = "module main; import \"template2\" take Template2; main() is int { Template2().render(\"admin/users\").html(); 0; }";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&tok, "<p>users</p>");
    client.settle(&tok);
    no_errors(&client, &tok);
    client.open(&main, text);
    client.settle(&main);
    no_errors(&client, &main);
    let column = text.find("admin/users").unwrap() as u32 + 3;
    let found = client.at("textDocument/definition", &main, 0, column);
    assert_eq!(found["uri"], tok, "{found}");
    let found = client.at("textDocument/completion", &main, 0, column);
    assert!(found.as_array().unwrap().iter().any(|item| item["label"] == "admin/users"), "{found}");
    client.change(&main, 2, &text.replace("admin/users", "admin/missing"));
    client.settle(&main);
    assert!(client.diagnostics(&main).unwrap().iter().any(|(_,_,message)| message.contains("Unknown template admin/missing")));
    client.change(&main, 3, &text.replace("\"admin/users\")", "\"admin/users\", extra: 1)"));
    client.settle(&main);
    assert!(client.diagnostics(&main).unwrap().iter().any(|(_,_,message)| message.contains("Parameters do not match template admin/users")));
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}
