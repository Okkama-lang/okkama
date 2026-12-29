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
    shows Card {
        title is string { title; }
    }
}
";
const TEMPLATE: &str = "% import \"blog\" take Post;\n% params (post is Post::Card);\n<p><%= post::title %></p>\n";
const MAIN: &str = "module main;\nimport \"blog\" take Post;\nimport \"views/card\" take Rendering;\nmain() is int { Rendering(post: Post(title: \"Hello\")::Card).html(); 0; }\n";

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
    let template = write(&dir, "views/card.tok", "% params ();\n");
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
        "% params ();\n"
    );

    for (line, character) in [(1, 11), (2, 8)] {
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
        json!({"line": 1, "character": 10}),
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
        .find(|s| s["name"] == "Rendering")
        .expect("template symbol");
    assert_eq!(
        card["selectionRange"]["start"],
        json!({"line": 1, "character": 0}),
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
        json!({"line": 1, "character": 10}),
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
        "// Generated by std:template2/generate from views/card.tok. Do not edit.\nmodule views/card;\nimport \"blog\" take Post;\nobject Rendering {\n    Rendering(post is Post::Card) {}\n    html() is string { \"\"; }\n}\n// okkama-source-map v1 \"views/card.tok\" 5:15:4:2:11\n",
    );
    client.change(&main, 2, MAIN);
    client.settle(&main);
    no_errors(&client, &main);
    let definition = client.at("textDocument/definition", &main, 3, 17);
    assert_eq!(definition["uri"], json!(template), "{definition}");
    assert_eq!(
        definition["range"]["start"],
        json!({"line": 1, "character": 0}),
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

    let explicit_context = TEMPLATE.replace(
        "<p><%= post::title %></p>",
        "<script><%= post::title %></script>",
    );
    client.change(&template, 3, &explicit_context);
    client.settle(&template);
    no_errors(&client, &template);
    let filtered_typo = explicit_context.replace("post::title %>", "post::titel | html %>");
    client.change(&template, 4, &filtered_typo);
    client.settle(&template);
    let diagnostics = &client.published[&template].1;
    let error = diagnostics
        .iter()
        .find(|d| d["severity"] == 1 && d["message"].as_str().unwrap_or_default().contains("titel"))
        .expect("filtered expression diagnostic");
    assert_eq!(error["range"]["start"]["line"], json!(2), "{diagnostics:?}");
    let column = error["range"]["start"]["character"].as_u64().unwrap();
    assert!((12..23).contains(&column), "{error}");

    let unknown_filter = explicit_context.replace("post::title %>", "post::title | missing %>");
    client.change(&template, 5, &unknown_filter);
    client.settle(&template);
    let diagnostics = &client.published[&template].1;
    let error = diagnostics
        .iter()
        .find(|d| d["severity"] == 1)
        .expect("unknown filter generation error");
    assert_eq!(error["range"]["start"]["line"], json!(2), "{diagnostics:?}");
    assert!(
        error["range"]["start"]["character"].as_u64().unwrap() >= 8,
        "{error}"
    );
    assert_eq!(client.version(&template), json!(5));
    assert!(!dir.join("target/generated/views/card.ok").exists());

    client.change(&template, 6, TEMPLATE);
    client.settle(&template);
    no_errors(&client, &template);
    assert_eq!(client.version(&template), json!(6));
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
    client.open(&template, "% params ();\n<% end %>\n");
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
    let generated_text = "// Generated by std:template2/generate from views/card.tok. Do not edit.\nmodule views/card;\nobject Rendering { Card(); }\n// okkama-source-map v1 \"views/card.tok\" 3:8:4:2:12\n";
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
    let text = "% import \"views/card\" as card;\n% import \"blog\" take Post;\n% params (post is Post::Card);\n<%= card.Rendering(:post) %>\n";
    let page = write(&dir, "views/page.tok", text);
    let mut client = Lsp::new();
    client.open(&card, TEMPLATE);
    client.open(&page, text);
    client.settle(&page);
    no_errors(&client, &page);
    let target = client.at("textDocument/definition", &page, 3, 10);
    assert_eq!(target["uri"], json!(card), "{target}");
    assert_eq!(
        target["range"]["start"],
        json!({"line": 1, "character": 0})
    );
    let signature = client.at("textDocument/signatureHelp", &page, 3, 20);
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
        "module views/card; import \"blog\" take Post; object Rendering { Rendering(post is Post::Card) {} html() is string { \"\"; } }",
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
    let ztext = "% params (value is int);\n<%= value %>\n";
    let atext = "% import \"z\" as z;\n% params ();\n<%= z.Rendering(value: 1) %>\n";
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
            "% import \"json\" take Json;\n% params ();\n",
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
    let tok = write(&dir, "page.tok", "% params ();\n");
    let mut client = Lsp::with_std(json!({}), &stdlib);
    client.open(&tok, "% params ();\n");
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
    let tok = write(&dir, "page.tok", "% params ();\n");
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
    client.open(&tok, "% params ();\n");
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
    client.change(&tok, 2, "% params ();\n");
    client.at("textDocument/hover", &ordinary, 0, 50);
    std::fs::write(&generator, original).unwrap();
    client.change(&tok, 3, "% params ();\n");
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
            .any(|s| s["name"] == "Rendering"),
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
        std::fs::write(&generated, format!("// Generated by std:template2/generate\nmodule views/card;\nimport \"blog\" take Post;\nobject Rendering {{ Rendering(post is Post::Card) {{}} html() is string {{ \"\"; }} }}\n// okkama-source-map v1 \"views/card.tok\" {entries}\n")).unwrap();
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
    for key in ["about", "404", "new-post"] { write(&dir, &format!("views/{key}.tok"), "OK"); }
    let text = "module main; import \"template2\" take Template2; main() is int { Template2().render(=> \"admin/users\").html(); 0; }";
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
    let empty = text.replace("Template2().render(=> \"admin/users\")", "let t = Template2(); t.render(=> \"\")");
    client.change(&main, 10, &empty);
    client.settle(&main);
    let column = empty.find("=> \"\"").unwrap() as u32 + 4;
    let found = client.request("textDocument/completion", json!({"textDocument":{"uri":main},"position":{"line":0,"character":column},"context":{"triggerKind":2,"triggerCharacter":"\""}}));
    let labels: Vec<_> = found.as_array().unwrap().iter().map(|item| item["label"].as_str().unwrap()).collect();
    assert_eq!(labels, ["404", "about", "admin/users", "new-post"], "{found}");
    client.change(&main, 2, &text.replace("admin/users", "admin/missing"));
    client.settle(&main);
    assert!(client.diagnostics(&main).unwrap().iter().any(|(_,_,message)| message.contains("has no key \"admin/missing\"")));
    client.change(&main, 3, &text.replace("\"admin/users\")", "\"admin/users\", extra: 1)"));
    client.settle(&main);
    assert!(client.diagnostics(&main).unwrap().iter().any(|(_,_,message)| message.contains("selected Template2.render")));
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn generated_add_key_creates_source_and_regenerates_without_overwriting() {
    let dir = project("add-key");
    write(&dir, "blade.toml", "[module]\nname = \"sample\"\n[build]\nentry = \"main.ok\"\n[[generate]]\ninputs = [\"views/**/*.tok\"]\ngenerator = \"std:template2/generate\"\n");
    write(&dir, "views/about.tok", "<p>about</p>\n");
    let text = "module main; import \"template2\" take Template2; object Other { Other(); render(=> \"auth/new\", count is int) is int { count; } } main() is int { Other().render(=> \"auth/new\", count: 1); let t = Template2(); t.render(=> \"auth/new\", email: \"a\", count: 2).html(); 0; }";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&main, text);
    client.settle(&main);
    let column = text.rfind("auth/new").unwrap() as u32;
    let fixes = client.request("textDocument/codeAction", json!({"textDocument":{"uri":main},"range":{"start":{"line":0,"character":column},"end":{"line":0,"character":column+8}},"context":{"diagnostics":[]}}));
    let action = fixes.as_array().unwrap().iter().find(|a| a["title"] == "Add key").unwrap_or_else(|| panic!("template Add key action: {fixes}; diagnostics: {:?}", client.diagnostics(&main)));
    assert!(action.get("edit").is_none(), "{action}");
    assert_eq!(fixes.as_array().unwrap().iter().filter(|a| a["title"] == "Add key").count(), 1, "{fixes}");
    client.request("workspace/executeCommand", action["command"].clone());
    client.settle(&main);
    assert_eq!(std::fs::read_to_string(dir.join("views/auth/new.tok")).unwrap(), "% params (email is string, count is int);\n");
    assert!(std::fs::read_to_string(dir.join("target/generated/template2.ok")).unwrap().contains("render(=> \"auth/new\""));
    no_errors(&client, &main);
    let fixes = client.request("textDocument/codeAction", json!({"textDocument":{"uri":main},"range":{"start":{"line":0,"character":column},"end":{"line":0,"character":column+8}},"context":{"diagnostics":[]}}));
    assert!(!fixes.as_array().unwrap().iter().any(|a| a["title"] == "Add key"));
    let unknown = text.replace("auth/new", "auth/untyped").replace("email: \"a\", count: 2", "email: \"a\" + \"b\"");
    client.change(&main, 2, &unknown);
    client.settle(&main);
    let column = unknown.rfind("auth/untyped").unwrap() as u32;
    let fixes = client.request("textDocument/codeAction", json!({"textDocument":{"uri":main},"range":{"start":{"line":0,"character":column},"end":{"line":0,"character":column+12}},"context":{"diagnostics":[]}}));
    let action = fixes.as_array().unwrap().iter().find(|a| a["title"] == "Add key").expect("untyped template Add key");
    client.request("workspace/executeCommand", action["command"].clone());
    assert_eq!(std::fs::read_to_string(dir.join("views/auth/untyped.tok")).unwrap(), "% params ();\n% // Add parameter names and types.\n");
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn keyed_render_signatures_and_typo_fixes_use_the_selected_template() {
    let dir = project("key-signatures");
    write(&dir, "blade.toml", "[module]\nname = \"sample\"\n[[generate]]\ninputs = [\"views/**/*.tok\"]\ngenerator = \"std:template2/generate\"\n");
    write(&dir, "views/auth/login.tok", "% params (email, password is string);\n<p><%= email %></p>\n");
    write(&dir, "views/about.tok", "<p>about</p>\n");
    let text = "module main; import \"template2\" take Template2; main() is int { let t = Template2(); t.render(=> \"auth/login\", email: \"a\", password: \"b\").html(); 0; }";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&main, text);
    client.settle(&main);
    no_errors(&client, &main);
    let column = text.find("email:").unwrap() as u32 + 3;
    let signature = client.at("textDocument/signatureHelp", &main, 0, column);
    let label = signature["signatures"][0]["label"].as_str().unwrap();
    assert!(label.contains("=> \"auth/login\"") && label.contains("email is string") && label.contains("password is string"), "{signature}");
    assert!(!label.contains("about"));
    let typo = text.replace("auth/login", "auth/logn");
    client.change(&main, 2, &typo);
    client.settle(&main);
    let column = typo.find("auth/logn").unwrap() as u32;
    let fixes = client.request("textDocument/codeAction", json!({"textDocument":{"uri":main},"range":{"start":{"line":0,"character":column},"end":{"line":0,"character":column+9}},"context":{"diagnostics":[]}}));
    let spelling = fixes.as_array().unwrap().iter().find(|a| a["title"] == "Write \"auth/login\"").expect("near-typo fix");
    let edits = spelling["edit"]["changes"][&main].as_array().unwrap();
    assert_eq!(edits[0]["newText"], "\"auth/login\"");
    assert_eq!(edits[0]["range"], json!({"start":{"line":0,"character":column-1},"end":{"line":0,"character":column+10}}));
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn handwritten_template2_family_never_uses_template_catalog() {
    let dir = project("own-family");
    write(&dir, "views/card.tok", "OK");
    let text = "module main; object Template2 { Template2(); render(=> \"card\") is int { 1; } } main() is int { let t = Template2(); t.render(=> \"card\"); t.render(=> \"other\"); 0; }";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&main, text);
    client.settle(&main);
    let column = text.rfind("card").unwrap() as u32;
    let definition = client.at("textDocument/definition", &main, 0, column);
    assert_eq!(definition["uri"], main, "{definition}");
    let column = text.find("other").unwrap() as u32;
    let fixes = client.request("textDocument/codeAction", json!({"textDocument":{"uri":main},"range":{"start":{"line":0,"character":column},"end":{"line":0,"character":column+5}},"context":{"diagnostics":[]}}));
    let adds: Vec<_> = fixes.as_array().unwrap().iter().filter(|a| a["title"] == "Add key").collect();
    assert_eq!(adds.len(), 1, "{fixes}");
    assert!(adds[0].get("command").is_none());
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn deleting_last_template_invalidates_generated_registry() {
    let dir = project("last-template");
    write(&dir, "blade.toml", "[module]\nname = \"test\"\n[[generate]]\ninputs = [\"views/**/*.tok\"]\ngenerator = \"std:template2/generate\"\n");
    let tok = write(&dir, "views/about.tok", "OK");
    let text = "module main; import \"template2\" take Template2; main() is int { Template2().render(=> \"about\").html(); 0; }";
    let main = write(&dir, "main.ok", text);
    let mut client = Lsp::new();
    client.open(&main, text);
    client.settle(&main);
    no_errors(&client, &main);
    write(&dir, "target/generated/template2.ok", "// Generated by std:template2/generate from template2. Do not edit.\nmodule template2; import \"template2/html\" take Html, HtmlRendering; import \"io/stream\" take WritingText; object Old does HtmlRendering { Old(); write(destination is WritingText) is void {} html() is Html { Html.trusted(\"OK\"); } } object Template2 { Template2(); render(=> \"about\") is HtmlRendering { Old(); } }");
    std::fs::remove_file(dir.join("views/about.tok")).unwrap();
    client.notify("workspace/didChangeWatchedFiles", json!({"changes":[{"uri":tok,"type":3}]}));
    client.settle(&main);
    assert!(client.diagnostics(&main).unwrap().iter().any(|(_,severity,_)| *severity == 1));
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn partial_and_layout_type_errors_point_to_the_source_argument() {
    for (name, source) in [
        ("include", "<p>begin</p>\n<%= include \"panel\", title: 42, content: Html.trusted(\"\") %>"),
        ("layout", "% params ();\n% layout \"panel\", title: 42;\nbody"),
    ] {
        let dir = project(name);
        write(&dir, "blade.toml", "[module]\nname = \"test\"\n[[generate]]\ninputs = [\"views/**/*.tok\"]\ngenerator = \"std:template2/generate\"\n");
        write(&dir, "views/panel.tok", "% params (title is string, content is Html);\n<%= title %><%= content %>");
        let tok = write(&dir, "views/page.tok", source);
        let mut client = Lsp::new();
        client.open(&tok, source);
        client.settle(&tok);
        let errors = json!(client.published[&tok].1);
        assert!(errors.as_array().unwrap().iter().any(|d| d["severity"] == 1 && d["range"]["start"]["line"] == 1 && d["range"]["start"]["character"].as_u64().unwrap() == source.lines().nth(1).unwrap().find("42").unwrap() as u64), "{errors}");
        drop(client);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn virtual_generated_families_never_offer_key_edits() {
    let dir = project("virtual-generated-keys");
    let mut client = Lsp::new();
    for (index, (relative, header)) in [
        ("target/generated/other.ok", ""),
        ("virtual.ok", "// Generated by example. Do not edit.\n"),
    ].into_iter().enumerate() {
        let path = dir.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        assert!(!path.exists());
        let text = format!("{header}module other; object Other {{ Other(); render(=> \"known\") is int {{ 1; }} }} main() is int {{ Other().render(=> \"unknown\"); 0; }}");
        let document = uri(&path);
        client.open(&document, &text);
        client.settle(&document);
        let line = u32::from(!header.is_empty());
        let column = text.lines().last().unwrap().find("unknown").unwrap() as u32;
        let fixes = client.request("textDocument/codeAction", json!({"textDocument":{"uri":document},"range":{"start":{"line":line,"character":column},"end":{"line":line,"character":column+7}},"context":{"diagnostics":[]}}));
        assert!(!fixes.as_array().unwrap().iter().any(|a| a["title"] == "Add key"), "case {index}: {fixes}");
    }
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn add_key_refuses_uncreatable_paths_and_preserves_repeated_suffix() {
    let dir = project("uncreatable-keys");
    write(&dir, "blade.toml", "[module]\nname = \"sample\"\n[[generate]]\ninputs = [\"views/**/*.tok\"]\ngenerator = \"std:template2/generate\"\n");
    write(&dir, "views/card.tok", "OK");
    let repeated = write(&dir, "views/card.tok.tok", "OK");
    write(&dir, "views/source.ok", "module views/source;");
    let main = uri(&dir.join("main.ok"));
    let mut client = Lsp::new();
    for (index, key) in ["card.ok", "foo.ok", "a*b", "a?b", "a[b]", "card.tok/item", "source", "../escape", "a//b", ".hidden/page", "card.tok"].into_iter().enumerate() {
        let text = format!("module main; import \"template2\" take Template2; main() is int {{ Template2().render(=> \"{key}\").html(); 0; }}");
        if index == 0 { client.open(&main, &text); } else { client.change(&main, index as i32 + 1, &text); }
        client.settle(&main);
        let column = text.find(key).unwrap() as u32;
        let fixes = client.request("textDocument/codeAction", json!({"textDocument":{"uri":main},"range":{"start":{"line":0,"character":column},"end":{"line":0,"character":column+key.len() as u32}},"context":{"diagnostics":[]}}));
        assert!(!fixes.as_array().unwrap().iter().any(|a| a["title"] == "Add key"), "{key}: {fixes}");
        if key == "card.tok" {
            no_errors(&client, &main);
            let definition = client.at("textDocument/definition", &main, 0, column);
            assert_eq!(definition["uri"], repeated, "{definition}");
            let completion = client.at("textDocument/completion", &main, 0, column);
            assert!(completion.as_array().unwrap().iter().any(|item| item["label"] == "card.tok"), "{completion}");
        }
    }
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}


#[test]
fn filter_input_type_errors_map_to_the_expression_and_typos_keep_their_position() {
    let dir = project("filter-inputs");
    let tok = write(&dir, "views/page.tok", "");
    let mut client = Lsp::new();
    let mut version = 0;
    for typ in ["Html", "HtmlRendering", "@int", "%string:int", "Post"] {
        version += 1;
        let source = format!("% import \"blog\" take Post;\n% params (value is {typ});\n<p>😀<%= value | html %>");
        if version == 1 { client.open(&tok, &source); } else { client.change(&tok, version, &source); }
        client.settle(&tok);
        let errors: Vec<_> = client.published[&tok].1.iter().filter(|d| d["severity"] == 1).collect();
        assert_eq!(errors.len(), 1, "{typ}: {errors:?}");
        assert!(errors[0]["message"].as_str().unwrap().contains("on object \"FilterInput\" accepts"), "{errors:?}");
        assert_eq!(errors[0]["range"], json!({"start":{"line":2,"character":9},"end":{"line":2,"character":14}}), "{typ}: {errors:?}");
    }
    version += 1;
    let source = "% params (value is string);\n<p>😀<%= valu | html %>";
    client.change(&tok, version, source);
    client.settle(&tok);
    let errors: Vec<_> = client.published[&tok].1.iter().filter(|d| d["severity"] == 1).collect();
    assert!(errors.iter().any(|d| d["message"].as_str().unwrap().contains("Undefined variable \"valu\"")), "{errors:?}");
    // The compiler can still report the poisoned overload. It must never point
    // to the header, and the typed result prevents another output-call cascade.
    assert!(errors.len() <= 2, "{errors:?}");
    for error in errors {
        assert_eq!(error["range"], json!({"start":{"line":1,"character":9},"end":{"line":1,"character":13}}), "{error}");
    }
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn malformed_template_headers_and_braces_publish_exact_positions() {
    let dir = project("generator-ranges");
    let tok = write(&dir, "views/page.tok", "");
    let mut client = Lsp::new();
    for (i, (source, column)) in [
        ("% params x;", 9), ("% params (;", 9),
        ("<%= 1 } %>", 6), ("% filter f = 1; }", 16), ("% filter f = };", 13),
    ].into_iter().enumerate() {
        let source = format!("\n{source}");
        if i == 0 { client.open(&tok, &source); } else { client.change(&tok, i as i32 + 1, &source); }
        client.settle(&tok);
        let errors: Vec<_> = client.published[&tok].1.iter().filter(|d| d["severity"] == 1).collect();
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
        assert_eq!(errors[0]["range"], json!({"start":{"line":1,"character":column},"end":{"line":1,"character":column}}), "{source}: {errors:?}");
        assert!(!errors[0]["message"].as_str().unwrap().contains("RuntimeError"), "{errors:?}");
    }
    // A multiline token must not shift a subsequent expression's source map.
    let source = "% let x = ```a\n\nb```;\n<%= missing %>";
    client.change(&tok, 10, source);
    client.settle(&tok);
    let errors: Vec<_> = client.published[&tok].1.iter().filter(|d| d["severity"] == 1).collect();
    let error = errors.iter().find(|d| d["message"].as_str().unwrap().contains("Undefined variable")).unwrap();
    assert_eq!(error["range"], json!({"start":{"line":3,"character":4},"end":{"line":3,"character":11}}), "{errors:?}");
    drop(client);
    std::fs::remove_dir_all(dir).unwrap();
}
