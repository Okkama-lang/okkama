//! `okkama lsp` — сервер языка (Language Server Protocol, stdio).
//!
//! Каждый открытый файл после изменения проверяется заново целиком: разбор,
//! импорты (открытые файлы берутся из буферов редактора), мягкий анализ
//! ([`okkama_compiler::commands::inspect_module`]). A file is analysed with the
//! other files of its module (#1399, [`source_set`]): the ones `blade.toml`
//! lists, or, outside a project, the files of its directory that declare the
//! same module and that it needs. Проверка программы со всей std
//! занимает ~0.1 с, поэтому кэша анализа нет (only closed files' headers are
//! kept); изменения, пришедшие подряд, объединяются в одну проверку.
//!
//! Возможности: диагностики, наведение, переход к определению, структура
//! файла, дополнение, подсказка сигнатуры, вхождения и подсветка, переименование
//! и форматирование. Пока файл не разбирается или его импорт либо путь std не
//! разрешается, ответы берутся из последней проанализированной проверки
//! (`ide::Answering`, #1128); диагностики — из текущей.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::process::ExitCode;
use std::str::FromStr;

use lsp_server::{Connection, Message, Notification, Request, Response};
use lsp_types::{
    DiagnosticSeverity, DocumentSymbol, DocumentSymbolResponse, GotoDefinitionResponse, Hover,
    HoverContents, HoverProviderCapability, MarkupContent, MarkupKind, OneOf,
    PublishDiagnosticsParams, ServerCapabilities, ServerInfo, SymbolKind,
    TextDocumentSyncCapability, TextDocumentSyncKind, Uri,
    notification::{
        DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument,
        Notification as _, PublishDiagnostics,
    },
    request::{
        CodeActionRequest, Completion, DocumentHighlightRequest, DocumentSymbolRequest, Formatting, GotoDefinition,
        HoverRequest, PrepareRenameRequest, References, Rename, Request as _, ResolveCompletionItem, SignatureHelpRequest,
    },
};
use okkama_compiler::ide::{self, Inspection, LineIndex, OutlineItem, OutlineKind};
use okkama_compiler::SourceFile;
use okkama_compiler::lowering::ModuleLoader as _;
use serde_json::Value;

use super::FileLoader;

pub(crate) mod source_set;
mod template;

/// One versioned document snapshot: source, generated overlay, map and inspection.
/// Template edits invalidate the entire generated state before scheduling work.
struct Document {
    path: PathBuf,
    template: Option<template::Template>,
    /// Local completion only: a coherent historical (generated text, inspection) pair.
    /// Never used for ranges, definitions, overlays, or after generation failure.
    completion_fallback: Option<(Rc<str>, Rc<Inspection>)>,
    /// Shared, not copied, with the loaders' overlays and `answers` (#472).
    text: Rc<str>,
    inspection: Rc<Inspection>,
    /// The inspection the editor's answers use: the last analysed one (`ide::Answering`, #1128).
    answers: ide::Answering,
    /// Пути, в которые публиковались диагностики этого файла.
    published: Vec<String>,
    /// Версия текста от клиента: диагностики публикуются с ней (#48).
    version: Option<i32>,
}

struct Server {
    connection: Connection,
    documents: HashMap<String, Document>,
    stdlib: Option<PathBuf>,
    import_dirs: Vec<PathBuf>,
    /// Closed files' module headers, for finding a file's module (#1399).
    headers: source_set::Headers,
    generation: std::sync::mpsc::Sender<template::Job>,
    generated: std::sync::mpsc::Receiver<template::Batch>,
    generated_overlays: Vec<(PathBuf, String)>,
    revision: u64,
    generating: bool,
    pending: Vec<String>,
    deferred: Vec<Request>,
}

/// The id of the server's request that asks the client to report changed `.ok` files and `blade.toml` (#1399).
const WATCH_REQUEST: &str = "okkama/watch-sources";

/// The client can be asked to report changed files (`workspace/didChangeWatchedFiles`) by registration.
fn watches_files(params: &Value) -> bool {
    params
        .pointer("/capabilities/workspace/didChangeWatchedFiles/dynamicRegistration")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// The position encoding to use with a client (#48): UTF-8 — byte offsets,
/// no conversion — or UTF-32 when the client offers them, else UTF-16, the
/// protocol's default.
fn negotiate_encoding(params: &Value) -> ide::Encoding {
    let offered: Vec<&str> = params
        .pointer("/capabilities/general/positionEncodings")
        .and_then(Value::as_array)
        .map(|kinds| kinds.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if offered.contains(&"utf-8") {
        ide::Encoding::Utf8
    } else if offered.contains(&"utf-32") {
        ide::Encoding::Utf32
    } else {
        ide::Encoding::Utf16
    }
}

pub fn run() -> ExitCode {
    let (connection, threads) = Connection::stdio();
    let (id, params) = match connection.initialize_start() {
        Ok(started) => started,
        Err(error) => {
            eprintln!("okkama lsp: {error}");
            return ExitCode::FAILURE;
        }
    };
    let encoding = negotiate_encoding(&params);
    ide::set_encoding(encoding);
    let capabilities = ServerCapabilities {
        position_encoding: Some(match encoding {
            ide::Encoding::Utf8 => lsp_types::PositionEncodingKind::UTF8,
            ide::Encoding::Utf16 => lsp_types::PositionEncodingKind::UTF16,
            ide::Encoding::Utf32 => lsp_types::PositionEncodingKind::UTF32,
        }),
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        definition_provider: Some(OneOf::Left(true)),
        document_symbol_provider: Some(OneOf::Left(true)),
        document_formatting_provider: Some(OneOf::Left(true)),
        code_action_provider: Some(lsp_types::CodeActionProviderCapability::Options(lsp_types::CodeActionOptions {
            code_action_kinds: Some(vec![lsp_types::CodeActionKind::QUICKFIX]),
            ..lsp_types::CodeActionOptions::default()
        })),
        execute_command_provider: Some(lsp_types::ExecuteCommandOptions { commands: vec!["okkama.template2.addKey".into()], ..Default::default() }),
        references_provider: Some(OneOf::Left(true)),
        document_highlight_provider: Some(OneOf::Left(true)),
        rename_provider: Some(OneOf::Right(lsp_types::RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: lsp_types::WorkDoneProgressOptions::default(),
        })),
        completion_provider: Some(lsp_types::CompletionOptions {
            resolve_provider: Some(true),
            trigger_characters: Some(
                [".", "(", ",", "\"", "/"]
                    .iter()
                    .map(|found| found.to_string())
                    .collect(),
            ),
            ..lsp_types::CompletionOptions::default()
        }),
        signature_help_provider: Some(lsp_types::SignatureHelpOptions {
            trigger_characters: Some(vec!["(".to_string(), ",".to_string()]),
            ..lsp_types::SignatureHelpOptions::default()
        }),
        ..ServerCapabilities::default()
    };
    let result = serde_json::json!({
        "capabilities": capabilities,
        "serverInfo": ServerInfo {
            name: "okkama".to_string(),
            version: Some(env!("CARGO_PKG_VERSION").to_string()),
        },
    });
    if connection.initialize_finish(id, result).is_err() {
        return ExitCode::FAILURE;
    }
    let options = params
        .get("initializationOptions")
        .cloned()
        .unwrap_or(Value::Null);
    let stdlib = options
        .get("stdlibPath")
        .and_then(Value::as_str)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    let import_dirs = options
        .get("importDirs")
        .and_then(Value::as_array)
        .map(|dirs| {
            dirs.iter()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default();
    if watches_files(&params) {
        // A file added, changed or removed on disk changes the modules of the open files (#1399).
        let registration = serde_json::json!({"registrations": [{
            "id": "okkama-sources",
            "method": "workspace/didChangeWatchedFiles",
            "registerOptions": {"watchers": [{"globPattern": "**/*.ok"}, {"globPattern": "**/*.tok"}, {"globPattern": "**/blade.toml"}]},
        }]});
        let request = Request::new(WATCH_REQUEST.to_string().into(), "client/registerCapability".to_string(), registration);
        let _ = connection.sender.send(Message::Request(request));
    }
    let (generation, generated) = template::worker();
    let mut server = Server {
        connection,
        documents: HashMap::new(),
        stdlib,
        import_dirs,
        headers: source_set::Headers::default(),
        generation, generated, generated_overlays: Vec::new(), revision: 0, generating: false, pending: Vec::new(), deferred: Vec::new(),
    };
    let code = server.serve();
    drop(server);
    let _ = threads.join();
    code
}

/// An `exit` notification that came without `shutdown` before it: the
/// protocol ends the server with code 1 then (#1017: it ended with 0). After
/// `shutdown`, `handle_shutdown` takes the `exit` itself and ends with 0.
fn is_exit(message: &Message) -> bool {
    matches!(message, Message::Notification(notification) if notification.method == "exit")
}

impl Server {
    fn serve(&mut self) -> ExitCode {
        loop {
            self.finish_generation();
            let message = match self.connection.receiver.recv_timeout(std::time::Duration::from_millis(10)) {
                Ok(message) => message,
                Err(error) if error.is_timeout() => continue,
                Err(_) => return ExitCode::SUCCESS,
            };
            let mut dirty = Vec::new();
            if is_exit(&message) {
                return ExitCode::FAILURE;
            }
            if self.handle(message, &mut dirty) {
                return ExitCode::SUCCESS;
            }
            // Изменения подряд — одна проверка.
            while let Ok(message) = self.connection.receiver.try_recv() {
                if is_exit(&message) {
                    return ExitCode::FAILURE;
                }
                if self.handle(message, &mut dirty) {
                    return ExitCode::SUCCESS;
                }
            }
            self.check_pending(&mut dirty);
        }
    }

    /// Generate changed templates before checking the modules that import their overlays.
    fn check_pending(&mut self, dirty: &mut Vec<String>) {
        if dirty.is_empty() { return; }
        self.revision += 1;
        self.pending.append(dirty);
        self.pending.sort();
        self.pending.dedup();
        if !self.generating { self.start_generation(); }
    }

    fn start_generation(&mut self) {
        self.pending.extend(self.documents.keys().cloned());
        self.pending.sort();
        self.pending.dedup();
        let mut inputs: Vec<_> = self.documents.iter().filter_map(|(uri, d)| {
            let t = d.template.as_ref()?;
            Some((uri.clone(), d.version, t.path.clone(), t.source.clone()))
        }).collect();
        for document in self.documents.values().filter(|d| d.template.is_none()) {
            for (_, path) in template::catalog(&document.path) {
                if !inputs.iter().any(|(_,_,p,_)| *p == path) && let Ok(source) = std::fs::read_to_string(&path) {
                    inputs.push((path.display().to_string(), None, path, source));
                }
            }
        }
        if inputs.is_empty() {
            self.generated_overlays.clear();
            for uri in std::mem::take(&mut self.pending) { self.check(&uri); }
            self.answer_deferred();
            return;
        }
        let loader = self.loader(false);
        let buffers = self.documents.values().filter(|d| d.template.is_none())
            .map(|d| (source_set::canonical(&d.path), d.text.to_string())).collect();
        self.generating = self.generation.send((self.revision, std::fs::canonicalize(&loader.stdlib).unwrap_or(loader.stdlib), buffers, inputs)).is_ok();
    }

    fn finish_generation(&mut self) {
        let Ok((revision, results, overlays)) = self.generated.try_recv() else { return; };
        self.generating = false;
        if revision != self.revision {
            self.start_generation();
            return;
        }
        self.generated_overlays = overlays;
        let failed = results.iter().any(|(_, _, result)| result.is_err());
        // Install every overlay before inspecting any importer, regardless of URI order.
        for (uri, version, result) in results {
            let Some(document) = self.documents.get_mut(&uri).filter(|d| d.version == version) else { continue; };
            let Some(old) = document.template.take() else { continue; };
            document.inspection = Rc::default();
            document.answers = ide::Answering::default();
            match result {
                Ok(text) => {
                    document.template = Some(template::Template::parse(old.path, old.source, &text));
                    document.text = Rc::from(text);
                }
                Err(message) => {
                    document.completion_fallback = None;
                    document.text = Rc::from("");
                    let error = template::generation_error(&message, &old.source);
                    document.template = Some(template::Template { error: Some(error), map: Vec::new(), ..old });
                }
            }
        }
        if failed {
            // Import failure must not keep historical constructor signatures alive.
            for document in self.documents.values_mut() {
                document.answers = ide::Answering::default();
                document.completion_fallback = None;
            }
        }
        for uri in std::mem::take(&mut self.pending) { self.check(&uri); }
        self.answer_deferred();
    }

    fn answer_deferred(&mut self) {
        for request in std::mem::take(&mut self.deferred) {
            let response = self.request(request);
            let _ = self.connection.sender.send(Message::Response(response));
        }
    }

    /// `true` — конец сеанса.
    fn handle(&mut self, message: Message, dirty: &mut Vec<String>) -> bool {
        match message {
            Message::Request(request) => {
                if self.connection.handle_shutdown(&request).unwrap_or(true) {
                    return true;
                }
                // Запрос отвечает по текущему тексту: сначала незавершённые проверки.
                self.check_pending(dirty);
                if self.generating && request.params.pointer("/textDocument/uri").and_then(Value::as_str)
                    .is_some_and(|uri| self.documents.get(uri).is_some_and(|d| d.template.is_some()) || request.method == DocumentSymbolRequest::METHOD) {
                    self.deferred.push(request);
                    return false;
                }
                if self.generating && let Some(uri) = request.params.pointer("/textDocument/uri").and_then(Value::as_str) {
                    // Requests for ordinary code stay responsive, including fresh edits.
                    // Bulk dependency checks wait until the complete overlay batch is installed.
                    self.check(uri);
                }
                let response = self.request(request);
                let _ = self.connection.sender.send(Message::Response(response));
            }
            Message::Notification(notification) => self.notification(notification, dirty),
            Message::Response(_) => {}
        }
        false
    }

    fn notification(&mut self, notification: Notification, dirty: &mut Vec<String>) {
        let params = notification.params;
        match notification.method.as_str() {
            DidOpenTextDocument::METHOD => {
                let Some(document) = params.get("textDocument") else {
                    return;
                };
                let (Some(uri), Some(text)) = (
                    document.get("uri").and_then(Value::as_str),
                    document.get("text").and_then(Value::as_str),
                ) else {
                    return;
                };
                let Some(path) = uri_path(uri) else {
                    return;
                };
                self.documents.insert(
                    uri.to_string(),
                    Document {
                        completion_fallback: None,
                        template: (path.extension().is_some_and(|e| e == "tok")).then(|| template::Template { path: path.clone(), source: text.to_string(), ..Default::default() }),
                        path: if path.extension().is_some_and(|e| e == "tok") { template::generated_path(&path) } else { path.clone() },
                        text: if path.extension().is_some_and(|e| e == "tok") { Rc::from("") } else { Rc::from(text) },
                        inspection: Rc::default(),
                        answers: ide::Answering::default(),
                        published: Vec::new(),
                        version: document.get("version").and_then(Value::as_i64).and_then(|v| i32::try_from(v).ok()),
                    },
                );
                // Сразу: правки, пришедшие следом, не должны лишить файл
                // проанализированного варианта (дополнение опирается на него).
                if self.documents.get(uri).is_some_and(|d| d.template.is_some() || !template::catalog(&d.path).is_empty()) { dirty.push(uri.to_string()); } else { self.check(uri); }
                dirty.extend(self.documents.keys().filter(|other| *other != uri).cloned());
            }
            DidChangeTextDocument::METHOD => {
                let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) else {
                    return;
                };
                let text = params
                    .get("contentChanges")
                    .and_then(Value::as_array)
                    .and_then(|changes| changes.last())
                    .and_then(|change| change.get("text"))
                    .and_then(Value::as_str);
                let version = params.pointer("/textDocument/version").and_then(Value::as_i64).and_then(|v| i32::try_from(v).ok());
                if let (Some(document), Some(text)) = (self.documents.get_mut(uri), text) {
                    if let Some(template) = &mut document.template {
                        if let Some((text, inspection)) = document.answers.answering() {
                            document.completion_fallback = Some((Rc::clone(text), Rc::clone(inspection)));
                        }
                        *template = template::Template { path: template.path.clone(), source: text.to_string(), ..Default::default() };
                        document.text = Rc::from("");
                        document.inspection = Rc::default();
                        document.answers = ide::Answering::default();
                    }
                    else { document.text = Rc::from(text); }
                    document.version = version;
                    dirty.push(uri.to_string());
                }
                // Изменение файла меняет и проверку импортирующих его.
                dirty.extend(self.documents.keys().filter(|other| *other != uri).cloned());
            }
            DidSaveTextDocument::METHOD => {
                if let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) {
                    dirty.push(uri.to_string());
                }
            }
            "workspace/didChangeWatchedFiles" => {
                // Another file of a module, a listing or an import changed on disk: every open file again.
                for change in params.get("changes").and_then(Value::as_array).into_iter().flatten() {
                    if let Some(path) = change.get("uri").and_then(Value::as_str).and_then(uri_path) {
                        self.headers.forget(&source_set::canonical(&path));
                    }
                }
                dirty.extend(self.documents.keys().cloned());
            }
            DidCloseTextDocument::METHOD => {
                let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) else {
                    return;
                };
                if let Some(document) = self.documents.remove(uri) {
                    for path in document.published.iter().filter(|path| !self.open_path(path)) {
                        let path = if path == &source_set::canonical(&document.path).display().to_string() {
                            document.template.as_ref().map_or_else(|| path.clone(), |t| t.path.display().to_string())
                        } else { path.clone() };
                        self.publish(&path, Vec::new(), None);
                    }
                }
                dirty.retain(|other| other != uri);
                dirty.extend(self.documents.keys().cloned());
            }
            _ => {}
        }
    }

    fn loader(&self, test_mode: bool) -> FileLoader {
        let mut loader = FileLoader::from_env();
        // A file is published by its URI: names stay whole (#1119).
        loader.base = None;
        if let Some(stdlib) = &self.stdlib {
            loader.set_stdlib(stdlib.clone());
        }
        loader.import_dirs.extend(self.import_dirs.iter().cloned());
        loader.test_mode = test_mode;
        for document in self.documents.values().filter(|d| d.template.is_none()) {
            if let Some(root) = blade::manifest::package_root(&document.path)
                && let Ok(manifest) = blade::manifest::Manifest::read(&root)
                && manifest.generate.iter().any(|s| s.generator == "std:template2/generate")
                && template::catalog(&document.path).is_empty()
                && !self.documents.values().any(|d| d.template.as_ref().is_some_and(|t| t.path.starts_with(&root))) {
                loader.unavailable.insert(source_set::canonical(&root.join("target/generated/template2.ok")));
            }
        }
        for (path, text) in &self.generated_overlays { loader.overlay.insert(source_set::canonical(path), Rc::from(text.as_str())); }
        for document in self.documents.values().filter(|d| d.template.is_none()).chain(self.documents.values().filter(|d| d.template.is_some() && !d.text.is_empty())) {
            let canonical =
                std::fs::canonicalize(&document.path).unwrap_or_else(|_| document.path.clone());
            loader.overlay.insert(canonical, Rc::clone(&document.text));
        }
        for document in self.documents.values().filter(|d| d.template.is_some() && d.text.is_empty()) {
            loader.unavailable.insert(source_set::canonical(&document.path));
        }
        loader
    }

    /// The open documents' texts by canonical path.
    fn open_texts(&self) -> HashMap<PathBuf, Rc<str>> {
        self.documents
            .values()
            .filter(|d| d.template.is_none()).chain(self.documents.values().filter(|d| d.template.is_some() && !d.text.is_empty()))
            .map(|document| (source_set::canonical(&document.path), Rc::clone(&document.text)))
            .collect()
    }

    fn check(&mut self, uri: &str) {
        if let Some(document) = self.documents.get(uri)
            && let Some(template) = &document.template {
            if let Some((range, message)) = &template.error {
                let path = template.path.display().to_string();
                for old in document.published.iter().filter(|old| **old != path && !self.open_path(old)) {
                    self.publish(old, Vec::new(), None);
                }
                self.publish(&path, vec![lsp_diagnostic(*range, ide::Severity::Error, message.clone())], document.version);
                self.documents.get_mut(uri).unwrap().published = vec![path];
                return;
            }
            if document.text.is_empty() { return; }
        }
        let Some(document) = self.documents.get(uri) else {
            return;
        };
        let name = source_set::canonical(&document.path).display().to_string();
        // The file and the other files of its module (#1399), in name order, as `okkama check` takes them.
        let open = self.open_texts();
        let (path, text) = (document.path.clone(), Rc::clone(&document.text));
        let set = source_set::source_set(&path, &text, &open, &[], &mut self.headers);
        let mut sources = Vec::with_capacity(set.len());
        for (path, text) in &set {
            match SourceFile::new(path.display().to_string(), text.to_string()) {
                Ok(file) => sources.push(file),
                Err(_) if path.display().to_string() == name => return,
                Err(_) => {}
            }
        }
        let Some(checked) = sources.iter().position(|file| file.name() == name) else {
            return;
        };
        let inspection = Rc::new(okkama_compiler::commands::inspect_module(&sources, checked, &mut |test_mode| {
            self.loader(test_mode)
        }));
        let source = &sources[checked];
        let directory = Path::new(source.name()).parent().map(|dir| dir.display().to_string()).unwrap_or_default();
        let in_module = |path: &str| sources.iter().any(|file| file.name() == path);

        // Диагностики по файлам; ошибки других файлов — ещё и на первом импорте корня. The module's other files
        // are not imported: their errors are only in them.
        let mut by_path: HashMap<String, Vec<lsp_types::Diagnostic>> = HashMap::new();
        by_path.entry(source.name().to_string()).or_default();
        let shown: Vec<&ide::Diagnostic> = inspection.diagnostics.iter().filter(|found| shown_in_editor(found)).collect();
        let import_range = shown
            .iter()
            .any(|found| !in_module(&found.path))
            .then(|| first_import_range(source));
        for found in shown {
            let mut diagnostic = lsp_diagnostic(found.range, found.severity, found.message.clone());
            if let Some(code) = &found.code {
                diagnostic.code = Some(lsp_types::NumberOrString::String(code.clone()));
                // The rule's idiom (#1633), the page `okkama lint` names under the finding.
                diagnostic.code_description = ide::rule_doc(code)
                    .and_then(|doc| Uri::from_str(&doc.url()).ok())
                    .map(|href| lsp_types::CodeDescription { href });
            }
            if found.unnecessary {
                diagnostic.tags = Some(vec![lsp_types::DiagnosticTag::UNNECESSARY]);
            }
            if !in_module(&found.path)
                && let Some(range) = import_range {
                    // Named as diagnostics name a found file (#1119), from where the checked file is.
                    let file = okkama_compiler::source::display_name(&found.path, &directory);
                    by_path
                        .entry(source.name().to_string())
                        .or_default()
                        .push(lsp_diagnostic(
                            range,
                            found.severity,
                            format!("{file}:{}: {}", found.range.start.line + 1, found.message),
                        ));
                }
            by_path
                .entry(found.path.clone())
                .or_default()
                .push(diagnostic);
        }
        if document.template.is_none() && text.starts_with("// Generated by ") && let Some((file, _)) = template::source_map(&text) {
            by_path.entry(source.name().to_string()).or_default().push(lsp_diagnostic(ide::Range::default(), ide::Severity::Note, format!("Generated from {file}; edit the template instead (generated file).")));
        }
        // Another open file publishes its own, fuller set (its linter, its
        // documentation links): what this file's check sees of it does not replace
        // that (#1017: the file checked last in a batch won).
        by_path.retain(|path, _| path == source.name() || !self.open_path(path));
        let own_path = if let Some(template) = &document.template {
            let own = template.path.display().to_string();
            if let Some(diagnostics) = by_path.remove(source.name()) {
                by_path.insert(own.clone(), diagnostics.into_iter().map(|mut d| {
                    d.range = lsp_range(template.diagnostic_range(&document.text, ide::Range {
                        start: ide::Position { line: d.range.start.line, character: d.range.start.character },
                        end: ide::Position { line: d.range.end.line, character: d.range.end.character },
                    }));
                    d
                }).collect());
            }
            own
        } else { source.name().to_string() };
        let previous = self
            .documents
            .get(uri)
            .map(|document| document.published.clone())
            .unwrap_or_default();
        for path in previous.iter().filter(|path| !by_path.contains_key(*path) && !self.open_path(path)) {
            self.publish(path, Vec::new(), None);
        }
        let published: Vec<String> = by_path.keys().cloned().collect();
        // The checked text's version on its own file; other files are not
        // the client's open text of this version.
        let version = self.documents.get(uri).and_then(|document| document.version);
        for (path, diagnostics) in by_path {
            let own = path == own_path;
            self.publish(&path, diagnostics, if own { version } else { None });
        }
        if let Some(document) = self.documents.get_mut(uri) {
            document.answers.record(&document.text, &inspection);
            document.inspection = inspection;
            document.published = published;
        }
    }

    /// Whether `path` (a canonical file name, as diagnostics carry it) is a
    /// document open in the editor.
    fn open_path(&self, path: &str) -> bool {
        self.documents.values().any(|document| {
            std::fs::canonicalize(&document.path).unwrap_or_else(|_| document.path.clone()).as_os_str() == path
        })
    }

    fn publish(&self, path: &str, diagnostics: Vec<lsp_types::Diagnostic>, version: Option<i32>) {
        let Some(uri) = path_uri(path) else {
            return;
        };
        let params = PublishDiagnosticsParams {
            uri,
            diagnostics,
            version,
        };
        let _ = self
            .connection
            .sender
            .send(Message::Notification(Notification::new(
                PublishDiagnostics::METHOD.to_string(),
                params,
            )));
    }

    fn request(&mut self, request: Request) -> Response {
        let id = request.id.clone();
        let params = &request.params;
        let result = match request.method.as_str() {
            "workspace/executeCommand" if params["command"] == "okkama.template2.addKey" => {
                let result = (|| -> Result<(), String> {
                    let args = params["arguments"].as_array().ok_or("missing arguments")?;
                    let uri = args.first().and_then(Value::as_str).ok_or("missing document")?;
                    let key = args.get(1).and_then(Value::as_str).ok_or("missing key")?;
                    let document = self.documents.get(uri).ok_or("document is closed")?;
                    let start = args.get(2).and_then(Value::as_u64).ok_or("missing call position")?;
                    let end = args.get(3).and_then(Value::as_u64).ok_or("missing call range")?;
                    let call = template::render_calls(&document.text).into_iter().find(|call| call.name == key && u64::from(call.span.start) == start && u64::from(call.span.end) == end && Self::is_template_call(document, call)).ok_or("call no longer exists")?;
                    let target = template::new_template(&document.path, key)?;
                    let content = self.template_stub(document, &call);
                    std::fs::create_dir_all(target.parent().ok_or("no parent")?).map_err(|e| e.to_string())?;
                    use std::io::Write;
                    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(target).map_err(|e| e.to_string())?;
                    file.write_all(content.as_bytes()).map_err(|e| e.to_string())?;
                    let root = blade::manifest::package_root(&document.path).ok_or("no Blade project")?;
                    blade::project::generate(&blade::project::Project::read(&root)?)?;
                    Ok(())
                })();
                if let Err(message) = result { return Response::new_err(id, lsp_server::ErrorCode::RequestFailed as i32, message); }
                self.revision += 1;
                self.start_generation();
                Value::Null
            },
            HoverRequest::METHOD => self.hover(params).map_or(Value::Null, |hover| {
                serde_json::to_value(hover).unwrap_or(Value::Null)
            }),
            GotoDefinition::METHOD => self.definition(params).map_or(Value::Null, |found| {
                serde_json::to_value(found).unwrap_or(Value::Null)
            }),
            DocumentSymbolRequest::METHOD => self.outline(params).map_or(Value::Null, |found| {
                serde_json::to_value(found).unwrap_or(Value::Null)
            }),
            CodeActionRequest::METHOD => serde_json::to_value(self.quick_fixes(params)).unwrap_or(Value::Null),
            Completion::METHOD => self.completion(params).map_or(Value::Null, |found| {
                serde_json::to_value(found).unwrap_or(Value::Null)
            }),
            ResolveCompletionItem::METHOD => self.resolve_completion(params),
            SignatureHelpRequest::METHOD => {
                self.signature_help(params).map_or(Value::Null, |found| {
                    serde_json::to_value(found).unwrap_or(Value::Null)
                })
            }
            References::METHOD => self.references(params).map_or(Value::Null, |found| {
                serde_json::to_value(found).unwrap_or(Value::Null)
            }),
            DocumentHighlightRequest::METHOD => {
                self.highlights(params).map_or(Value::Null, |found| {
                    serde_json::to_value(found).unwrap_or(Value::Null)
                })
            }
            PrepareRenameRequest::METHOD => match self.renamable(params) {
                Ok(range) => serde_json::to_value(range).unwrap_or(Value::Null),
                Err(message) => {
                    return Response::new_err(
                        id,
                        lsp_server::ErrorCode::RequestFailed as i32,
                        message,
                    );
                }
            },
            Rename::METHOD => match self.rename(params) {
                Ok(edit) => serde_json::to_value(edit).unwrap_or(Value::Null),
                Err(message) => {
                    return Response::new_err(
                        id,
                        lsp_server::ErrorCode::RequestFailed as i32,
                        message,
                    );
                }
            },
            Formatting::METHOD => match self.format(params) {
                Ok(edits) => serde_json::to_value(edits).unwrap_or(Value::Null),
                Err(message) => {
                    return Response::new_err(
                        id,
                        lsp_server::ErrorCode::RequestFailed as i32,
                        message,
                    );
                }
            },
            _ => {
                return Response::new_err(
                    id,
                    lsp_server::ErrorCode::MethodNotFound as i32,
                    format!("unsupported request {}", request.method),
                );
            }
        };
        Response::new_ok(id, result)
    }

    /// Символ под позицией запроса — из последней проанализированной проверки
    /// (текущей, если её текст проанализирован; `ide::Answering`, #1128).
    fn symbol(&self, params: &Value) -> Option<ide::Symbol> {
        let uri = params.pointer("/textDocument/uri")?.as_str()?;
        let line = params.pointer("/position/line")?.as_u64()? as u32;
        let character = params.pointer("/position/character")?.as_u64()? as u32;
        let document = self.documents.get(uri)?;
        if document.template.as_ref().is_some_and(|t| t.error.is_some()) { return None; }
        let position = ide::Position { line, character };
        let (text, inspection) = document.answers.answering()?;
        let (text, inspection) = (&**text, &**inspection);
        let offset = if let Some(template) = &document.template { template.offset(&document.text, position)? } else { LineIndex::new(text).offset(position) };
        inspection.symbol_at(offset).cloned()
    }

    /// Документ, позиция запроса в его текущем тексте и последняя
    /// проанализированная проверка (её текст и результат).
    fn position(&self, params: &Value) -> Option<(&Document, u32, &str, &Inspection)> {
        let uri = params.pointer("/textDocument/uri")?.as_str()?;
        let line = params.pointer("/position/line")?.as_u64()? as u32;
        let character = params.pointer("/position/character")?.as_u64()? as u32;
        let document = self.documents.get(uri)?;
        if document.template.as_ref().is_some_and(|t| t.error.is_some()) { return None; }
        let offset = if let Some(template) = &document.template { template.offset(&document.text, ide::Position { line, character })? } else { LineIndex::new(&document.text).offset(ide::Position { line, character }) };
        let (text, inspection) = document.answers.answering()?;
        let (text, inspection) = (&**text, &**inspection);
        Some((document, offset, text, inspection))
    }

    /// Путь `std.…` у курсора (§5.2.1): папки, модули и объявления std с
    /// диска. Не зависит от анализа документа: `std.` посреди набора ещё не
    /// разбирается.
    fn std_completion(&self, params: &Value) -> Option<lsp_types::CompletionResponse> {
        let uri = params.pointer("/textDocument/uri")?.as_str()?;
        let line = params.pointer("/position/line")?.as_u64()? as u32;
        let character = params.pointer("/position/character")?.as_u64()? as u32;
        let document = self.documents.get(uri)?;
        if document.template.as_ref().is_some_and(|t| t.error.is_some()) { return None; }
        let offset = if let Some(template) = &document.template { template.offset(&document.text, ide::Position { line, character })? } else { LineIndex::new(&document.text).offset(ide::Position { line, character }) };
        let loader = self.loader(false);
        let found = ide::std_completions(&document.text, offset, &ide::DiskStd::with_overlay(&loader.stdlib, &loader.overlay))?;
        let items = found
            .into_iter()
            .filter(|found| !found.label.starts_with("template2_") && found.label != "Rendering")
            .map(|found| lsp_types::CompletionItem {
                kind: Some(match found.kind {
                    ide::StdKind::Folder => lsp_types::CompletionItemKind::FOLDER,
                    ide::StdKind::Module => lsp_types::CompletionItemKind::MODULE,
                    ide::StdKind::Object => lsp_types::CompletionItemKind::CLASS,
                    ide::StdKind::Role => lsp_types::CompletionItemKind::INTERFACE,
                    ide::StdKind::Enum => lsp_types::CompletionItemKind::ENUM,
                    ide::StdKind::EnumCase => lsp_types::CompletionItemKind::ENUM_MEMBER,
                    ide::StdKind::Native => lsp_types::CompletionItemKind::FUNCTION,
                }),
                // Сначала текущий уровень, потом целые пути из глубины.
                sort_text: Some(format!("{}{}", u8::from(found.deep), found.label)),
                detail: (!found.detail.is_empty()).then_some(found.detail),
                // A std index can contain hundreds of modules. Resolve the
                // selected item's imports and links on demand, through doc.
                data: found.documentation_source.as_ref().map(|(module, declaration)| serde_json::json!({
                    "okkamaDocumentation": {"module": module, "declaration": declaration}
                })),
                documentation: (!found.documentation.is_empty()).then_some(
                    lsp_types::Documentation::MarkupContent(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value: found.documentation,
                    }),
                ),
                label: found.label,
                ..lsp_types::CompletionItem::default()
            })
            .collect();
        Some(lsp_types::CompletionResponse::Array(items))
    }

    fn resolve_completion(&self, params: &Value) -> Value {
        let mut item = params.clone();
        let Some(data) = params.pointer("/data/okkamaDocumentation") else { return item; };
        let Some(module) = data.get("module").and_then(Value::as_str) else { return item; };
        if !module.split('/').all(super::man::segment) { return item; }
        // A pending completion may have become hidden or been removed since
        // the list was requested. Do not retain its old documentation.
        if let Some(fields) = item.as_object_mut() { fields.remove("documentation"); }
        let mut loader = self.loader(false);
        let Ok(Some(loaded)) = loader.load_std(module, "<input>") else { return item; };
        let Ok(doc) = okkama_compiler::doc::document(&loaded.source, &mut loader) else { return item; };
        let markdown = if let Some(name) = data.get("declaration").and_then(Value::as_str) {
            doc.item(name).map(|decl| okkama_compiler::doc::render::hover(&doc, decl, None))
        } else {
            doc.overview.as_ref().map(|overview| overview.markdown())
        };
        if let Some(markdown) = markdown {
            item["documentation"] = serde_json::json!({"kind": "markdown", "value": markdown});
        }
        item
    }

    /// Путь `import "pkg/…"` у курсора: зависимости проекта и их модули с диска.
    fn pkg_completion(&self, params: &Value) -> Option<lsp_types::CompletionResponse> {
        let uri = params.pointer("/textDocument/uri")?.as_str()?;
        let line = params.pointer("/position/line")?.as_u64()? as u32;
        let character = params.pointer("/position/character")?.as_u64()? as u32;
        let document = self.documents.get(uri)?;
        if document.template.as_ref().is_some_and(|t| t.error.is_some()) { return None; }
        let offset = if let Some(template) = &document.template { template.offset(&document.text, ide::Position { line, character })? } else { LineIndex::new(&document.text).offset(ide::Position { line, character }) };
        let found = crate::import_paths::pkg_completions(&document.text, offset, &document.path)?;
        let items = found
            .into_iter()
            .map(|found| {
                let folder = found.insert.ends_with('/');
                lsp_types::CompletionItem {
                    kind: Some(match found.kind {
                        crate::import_paths::PathKind::Module => lsp_types::CompletionItemKind::MODULE,
                        _ => lsp_types::CompletionItemKind::FOLDER,
                    }),
                    detail: (!found.detail.is_empty()).then_some(found.detail),
                    insert_text: Some(found.insert),
                    // После папки — сразу её содержимое.
                    command: folder.then(|| lsp_types::Command {
                        title: String::new(),
                        command: "editor.action.triggerSuggest".to_string(),
                        arguments: None,
                    }),
                    label: found.label,
                    ..lsp_types::CompletionItem::default()
                }
            })
            .collect();
        Some(lsp_types::CompletionResponse::Array(items))
    }

    fn completion(&self, params: &Value) -> Option<lsp_types::CompletionResponse> {
        if let Some(document) = params.pointer("/textDocument/uri").and_then(Value::as_str).and_then(|uri| self.documents.get(uri)) {
            let position = ide::Position { line: params.pointer("/position/line")?.as_u64()? as u32, character: params.pointer("/position/character")?.as_u64()? as u32 };
            let offset = LineIndex::new(&document.text).offset(position);
            if let Some(call) = template::render_calls(&document.text).into_iter().find(|call| call.span.start < offset && offset <= call.span.end && Self::is_template_call(document, call)) {
                let end = call.span.end - u32::from(document.text.as_bytes().get(call.span.end.saturating_sub(1) as usize) == Some(&b'"'));
                let range = lsp_range(LineIndex::new(&document.text).range(okkama_compiler::Span::new(call.span.start + 1, end)));
                return Some(lsp_types::CompletionResponse::Array(template::catalog(&document.path).into_iter().map(|(name,_)| lsp_types::CompletionItem {
                    text_edit: Some(lsp_types::CompletionTextEdit::Edit(lsp_types::TextEdit { range, new_text: name.clone() })),
                    label: name, kind: Some(lsp_types::CompletionItemKind::FILE), ..Default::default() }).collect()));
            }
        }
        if let Some(found) = self.pkg_completion(params) {
            return Some(found);
        }
        // `"` и `/` открывают подсказку только для путей импорта, не для деления.
        if matches!(
            params.pointer("/context/triggerCharacter").and_then(Value::as_str),
            Some("\"" | "/")
        ) {
            return Some(lsp_types::CompletionResponse::Array(Vec::new()));
        }
        if let Some(found) = self.std_completion(params) {
            return Some(found);
        }
        let (document, offset, analyzed, inspection) = self.position(params).or_else(|| {
            let document = self.documents.get(params.pointer("/textDocument/uri")?.as_str()?)?;
            let template = document.template.as_ref()?;
            if template.error.is_some() { return None; }
            let (text, inspection) = document.completion_fallback.as_ref()?;
            let position = ide::Position {
                line: u32::try_from(params.pointer("/position/line")?.as_u64()?).ok()?,
                character: u32::try_from(params.pointer("/position/character")?.as_u64()?).ok()?,
            };
            Some((document, template.offset(&document.text, position)?, &**text, &**inspection))
        })?;
        // После `(` и `,` — только имена аргументов: остальное всплывёт при наборе.
        let argument = matches!(
            params
                .pointer("/context/triggerCharacter")
                .and_then(Value::as_str),
            Some("(" | ",")
        );
        let found = if argument {
            inspection.argument_names(analyzed, &document.text, offset)
        } else {
            inspection.complete(analyzed, &document.text, offset)
        };
        let items = found
            .into_iter()
            .filter(|found| !found.label.starts_with("template2_") && found.label != "Rendering")
            .map(|found| lsp_types::CompletionItem {
                // Имена аргументов — выше прочего.
                sort_text: (found.kind == ide::CompletionKind::Argument)
                    .then(|| format!("0{}", found.label)),
                label: found.label,
                kind: Some(match found.kind {
                    ide::CompletionKind::Method => lsp_types::CompletionItemKind::METHOD,
                    ide::CompletionKind::Field => lsp_types::CompletionItemKind::FIELD,
                    ide::CompletionKind::Variable => lsp_types::CompletionItemKind::VARIABLE,
                    ide::CompletionKind::Object => lsp_types::CompletionItemKind::CLASS,
                    ide::CompletionKind::Role => lsp_types::CompletionItemKind::INTERFACE,
                    ide::CompletionKind::Enum => lsp_types::CompletionItemKind::ENUM,
                    ide::CompletionKind::EnumMember => lsp_types::CompletionItemKind::ENUM_MEMBER,
                    ide::CompletionKind::Function => lsp_types::CompletionItemKind::FUNCTION,
                    ide::CompletionKind::Keyword => lsp_types::CompletionItemKind::KEYWORD,
                    ide::CompletionKind::Module => lsp_types::CompletionItemKind::MODULE,
                    ide::CompletionKind::Argument => lsp_types::CompletionItemKind::PROPERTY,
                }),
                detail: (!found.detail.is_empty()).then_some(found.detail),
                documentation: (!found.documentation.is_empty()).then_some(
                    lsp_types::Documentation::MarkupContent(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value: found.documentation,
                    }),
                ),
                insert_text: Some(found.insert),
                insert_text_format: Some(if found.snippet {
                    lsp_types::InsertTextFormat::SNIPPET
                } else {
                    lsp_types::InsertTextFormat::PLAIN_TEXT
                }),
                ..lsp_types::CompletionItem::default()
            })
            .collect();
        Some(lsp_types::CompletionResponse::Array(items))
    }

    fn signature_help(&self, params: &Value) -> Option<lsp_types::SignatureHelp> {
        let (document, offset, analyzed, inspection) = self.position(params).or_else(|| {
            let document = self.documents.get(params.pointer("/textDocument/uri")?.as_str()?)?;
            let template = document.template.as_ref()?;
            if template.error.is_some() { return None; }
            let (text, inspection) = document.completion_fallback.as_ref()?;
            let position = ide::Position {
                line: u32::try_from(params.pointer("/position/line")?.as_u64()?).ok()?,
                character: u32::try_from(params.pointer("/position/character")?.as_u64()?).ok()?,
            };
            Some((document, template.offset(&document.text, position)?, &**text, &**inspection))
        })?;
        let (label, parameters, active) = inspection.signature(analyzed, &document.text, offset)?;
        Some(lsp_types::SignatureHelp {
            signatures: vec![lsp_types::SignatureInformation {
                label,
                documentation: None,
                parameters: Some(
                    parameters
                        .into_iter()
                        .map(|parameter| lsp_types::ParameterInformation {
                            label: lsp_types::ParameterLabel::Simple(parameter),
                            documentation: None,
                        })
                        .collect(),
                ),
                active_parameter: Some(active as u32),
            }],
            active_signature: Some(0),
            active_parameter: Some(active as u32),
        })
    }

    /// Вхождения имени под курсором в текущем (разобранном) тексте.
    fn occurrences(&self, params: &Value) -> Option<(String, Vec<ide::Symbol>, LineIndex<'_>)> {
        let uri = params.pointer("/textDocument/uri")?.as_str()?;
        let document = self.documents.get(uri)?;
        if document.template.is_some() || !document.inspection.parsed {
            return None;
        }
        let line = params.pointer("/position/line")?.as_u64()? as u32;
        let character = params.pointer("/position/character")?.as_u64()? as u32;
        let lines = LineIndex::new(&document.text);
        let offset = lines.offset(ide::Position { line, character });
        let found: Vec<ide::Symbol> = document
            .inspection
            .occurrences(offset)
            .into_iter()
            .cloned()
            .collect();
        Some((uri.to_string(), found, lines))
    }

    fn references(&self, params: &Value) -> Option<Vec<lsp_types::Location>> {
        let (uri, found, lines) = self.occurrences(params)?;
        let uri = Uri::from_str(&uri).ok()?;
        let include = params
            .pointer("/context/includeDeclaration")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let mut out: Vec<lsp_types::Location> = found
            .iter()
            .map(|symbol| lsp_types::Location {
                uri: uri.clone(),
                range: lsp_range(lines.range(symbol.span)),
            })
            .collect();
        if let Some(definition) = found.first().and_then(|symbol| symbol.definition.clone()) {
            let location = lsp_types::Location {
                uri: path_uri(&definition.path)?,
                range: lsp_range(definition.range),
            };
            if !include {
                out.retain(|found| found.range != location.range);
            } else if !out.iter().any(|found| found.range == location.range) {
                out.push(location);
            }
        }
        Some(out)
    }

    fn highlights(&self, params: &Value) -> Option<Vec<lsp_types::DocumentHighlight>> {
        let (_, found, lines) = self.occurrences(params)?;
        Some(
            found
                .iter()
                .map(|symbol| lsp_types::DocumentHighlight {
                    range: lsp_range(lines.range(symbol.span)),
                    kind: Some(lsp_types::DocumentHighlightKind::TEXT),
                })
                .collect(),
        )
    }

    /// Переименовываются только локальные и параметры: все их вхождения в этом файле.
    fn renamable(&self, params: &Value) -> Result<lsp_types::Range, String> {
        let (_, found, lines) = self
            .occurrences(params)
            .ok_or("the file must parse before renaming")?;
        match found.first() {
            Some(symbol) if found.iter().all(|symbol| symbol.local) => {
                Ok(lsp_range(lines.range(symbol.span)))
            }
            Some(_) => Err("only local variables and parameters can be renamed".to_string()),
            None => Err("no name here".to_string()),
        }
    }

    // `WorkspaceEdit::changes` — `HashMap<Uri, _>` по определению lsp-types.
    #[allow(clippy::mutable_key_type)]
    fn rename(&self, params: &Value) -> Result<lsp_types::WorkspaceEdit, String> {
        self.renamable(params)?;
        let name = params
            .get("newName")
            .and_then(Value::as_str)
            .ok_or("missing new name")?;
        if !ide::renamable_to(name) {
            return Err(format!("`{name}` is not a valid local name"));
        }
        let (uri, found, lines) = self
            .occurrences(params)
            .ok_or("the file must parse before renaming")?;
        let text = params
            .pointer("/textDocument/uri")
            .and_then(Value::as_str)
            .and_then(|uri| self.documents.get(uri))
            .map(|document| document.text.to_string())
            .unwrap_or_default();
        let uri = Uri::from_str(&uri).map_err(|error| error.to_string())?;
        let edits = found
            .iter()
            .map(|symbol| {
                let (span, new_text) = ide::rename_edit(&text, symbol.span, name);
                lsp_types::TextEdit {
                    range: lsp_range(lines.range(span)),
                    new_text,
                }
            })
            .collect();
        let mut changes = HashMap::new();
        changes.insert(uri, edits);
        Ok(lsp_types::WorkspaceEdit {
            changes: Some(changes),
            ..lsp_types::WorkspaceEdit::default()
        })
    }

    fn hover(&self, params: &Value) -> Option<Hover> {
        let symbol = self.symbol(params)?;
        let (_, _, text, _) = self.position(params)?;
        Some(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::Markdown,
                value: symbol.hover,
            }),
            range: Some(lsp_range({
                let range = LineIndex::new(text).range(symbol.span);
                let document = self.position(params)?.0;
                document.template.as_ref().map_or(range, |t| t.range(text, range))
            })),
        })
    }

    fn definition(&self, params: &Value) -> Option<GotoDefinitionResponse> {
        if let Some(document) = params.pointer("/textDocument/uri").and_then(Value::as_str).and_then(|uri| self.documents.get(uri)) {
            let position = ide::Position { line: params.pointer("/position/line")?.as_u64()? as u32, character: params.pointer("/position/character")?.as_u64()? as u32 };
            let offset = LineIndex::new(&document.text).offset(position);
            if let Some(call) = template::render_calls(&document.text).into_iter().find(|call| call.span.start <= offset && offset <= call.span.end && Self::is_template_call(document, call)) {
                let (_, path) = template::catalog(&document.path).into_iter().find(|(name,_)| *name == call.name)?;
                return Some(GotoDefinitionResponse::Scalar(lsp_types::Location { uri: path_uri(path.to_str()?)?, range: lsp_types::Range::default() }));
            }
        }
        let location = self.symbol(params)?.definition?;
        let mut path = location.path.clone();
        let mut range = location.range;
        if let Some(document) = self.documents.values().find(|d| d.template.is_some() && d.path.to_str() == Some(&path)) && let Some(template) = &document.template {
            range = template.definition_range(&document.text, range);
            path = template.path.display().to_string();
        } else if let Ok(text) = std::fs::read_to_string(&path) && text.starts_with("// Generated by ") && let Some((file, _)) = template::source_map(&text)
            && let Some(tok) = Path::new(&path).parent()?.ancestors().map(|root| root.join(&file)).find(|candidate| candidate.is_file())
                && let Ok(source) = std::fs::read_to_string(&tok) {
                let template = template::Template::parse(tok.clone(), source, &text);
                if !template.map.is_empty() {
                    range = template.definition_range(&text, range);
                    path = tok.display().to_string();
                }
        }
        Some(GotoDefinitionResponse::Scalar(lsp_types::Location { uri: path_uri(&path)?, range: lsp_range(range) }))
    }

    /// Весь документ заменяется отформатированным текстом; файл с
    /// синтаксической ошибкой не форматируется (ошибка уже в диагностиках).
    fn format(&self, params: &Value) -> Result<Vec<lsp_types::TextEdit>, String> {
        let Some(document) = params
            .pointer("/textDocument/uri")
            .and_then(Value::as_str)
            .and_then(|uri| self.documents.get(uri))
        else {
            return Ok(Vec::new());
        };
        if document.template.is_some() { return Ok(Vec::new()); }
        let source = SourceFile::new(document.path.display().to_string(), document.text.to_string())
            .map_err(|error| error.to_string())?;
        let formatted = match okkama_compiler::syntax::format::format(&source) {
            Ok(formatted) => formatted,
            Err(okkama_compiler::syntax::format::FormatError::Syntax(_)) => return Ok(Vec::new()),
            Err(okkama_compiler::syntax::format::FormatError::Internal(message)) => {
                return Err(format!("okkama fmt: {message}"));
            }
        };
        if *formatted == *document.text {
            return Ok(Vec::new());
        }
        let lines = LineIndex::new(&document.text);
        let end = lines.position(document.text.len() as u32);
        Ok(vec![lsp_types::TextEdit {
            range: lsp_range(ide::Range {
                start: ide::Position::default(),
                end,
            }),
            new_text: formatted,
        }])
    }

    fn is_template_call(document: &Document, call: &template::RenderCall) -> bool {
        let Some(root) = blade::manifest::package_root(&document.path) else { return false; };
        let target = source_set::canonical(&root.join("target/generated/template2.ok"));
        // Resolve the called action, including unknown-key actions, through the IDE index.
        let method = call.receiver.end;
        document.inspection.symbols.iter().any(|symbol| {
            symbol.span.start >= method && symbol.span.end <= call.span.start
                && symbol.definition.as_ref().is_some_and(|location| source_set::canonical(Path::new(&location.path)) == target)
        }) || document.inspection.key_actions.iter().any(|action| {
            action.range == LineIndex::new(&document.text).range(call.span)
                && source_set::canonical(Path::new(&action.target.path)) == target
        })
    }

    fn template_stub(&self, document: &Document, call: &template::RenderCall) -> String {
        let mut params = Vec::new();
        for (name, value) in call.arguments.iter().zip(&call.values) {
            if name.starts_with('#') { return "% params ();\n% // Add parameter names and types.\n".into(); }
            let text = &document.text[value.start as usize..value.end as usize];
            use okkama_compiler::syntax::token::TokenValue;
            let lexed = okkama_compiler::syntax::lexer::lex(text);
            let ty = if lexed.tokens.len() != 2 { None } else {
                match lexed.tokens[0].value.as_ref() {
                    Some(TokenValue::Str(_)) => Some("string"),
                    Some(TokenValue::Int(_)) => Some("int"),
                    Some(TokenValue::Float(_)) => Some("float"),
                    Some(TokenValue::Char(_)) => Some("char"),
                    _ if matches!(text, "true" | "false") => Some("bool"),
                    _ => document.inspection.symbol_at(value.start).and_then(|s| s.ty.as_deref()).filter(|t| matches!(*t, "string" | "int" | "bool" | "char" | "float" | "rat" | "byte")),
                }
            };
            let Some(ty) = ty else { return "% params ();\n% // Add parameter names and types.\n".into(); };
            params.push(format!("{name} is {ty}"));
        }
        format!("% params ({});\n", params.join(", "))
    }

    /// The quick fixes of the diagnostics that touch the requested range, themselves or the text they change.
    // `WorkspaceEdit::changes` is a `HashMap<Uri, _>` by lsp-types' definition.
    #[allow(clippy::mutable_key_type)]
    fn quick_fixes(&self, params: &Value) -> Vec<lsp_types::CodeAction> {
        let Ok(params) = serde_json::from_value::<lsp_types::CodeActionParams>(params.clone()) else { return Vec::new() };
        let uri = params.text_document.uri;
        let Some(document) = self.documents.get(uri.as_str()) else { return Vec::new() };
        if document.template.is_some() { return Vec::new(); }
        let path = source_set::canonical(&document.path).display().to_string();
        let own = document.inspection.diagnostics.iter().filter(|found| found.path == path);
        let mut actions: Vec<_> = own.filter_map(|found| {
            let edit = found.fix.as_ref()?;
            let touches = |range: ide::Range| {
                let range = lsp_range(range);
                range.end >= params.range.start && params.range.end >= range.start
            };
            if !touches(found.range) && !touches(edit.range) {
                return None;
            }
            let change = lsp_types::TextEdit { range: lsp_range(edit.range), new_text: edit.text.clone() };
            Some(lsp_types::CodeAction {
                title: format!("Write {}", edit.text),
                kind: Some(lsp_types::CodeActionKind::QUICKFIX),
                diagnostics: Some(vec![lsp_diagnostic(found.range, found.severity, found.message.clone())]),
                edit: Some(lsp_types::WorkspaceEdit {
                    changes: Some(HashMap::from([(uri.clone(), vec![change])])),
                    ..lsp_types::WorkspaceEdit::default()
                }),
                is_preferred: Some(true),
                ..lsp_types::CodeAction::default()
            })
        })
        .collect();
        for action in &document.inspection.key_actions {
            let range = lsp_range(action.range);
            if range.end < params.range.start || params.range.end < range.start { continue; }
            if blade::manifest::package_root(&document.path).is_some_and(|root| source_set::canonical(Path::new(&action.target.path)) == source_set::canonical(&root.join("target/generated/template2.ok"))) {
                if let Some(call) = template::render_calls(&document.text).into_iter().find(|c| lsp_range(LineIndex::new(&document.text).range(c.span)) == range)
                    && template::new_template(&document.path, &call.name).is_ok() {
                    actions.push(lsp_types::CodeAction {
                        title: "Add key".into(), kind: Some(lsp_types::CodeActionKind::QUICKFIX),
                        command: Some(lsp_types::Command { title: "Create template and regenerate".into(), command: "okkama.template2.addKey".into(), arguments: Some(vec![serde_json::json!(uri), serde_json::json!(call.name), serde_json::json!(call.span.start), serde_json::json!(call.span.end)]) }),
                        ..Default::default()
                    });
                }
                continue;
            }
            if action.generated || Path::new(&action.target.path).components().collect::<Vec<_>>().windows(2).any(|parts| parts[0].as_os_str() == "target" && parts[1].as_os_str() == "generated") { continue; }
            if std::fs::read_to_string(&action.target.path).is_ok_and(|text| text.starts_with("// Generated by ")) { continue; }
            let Some(target) = path_uri(&action.target.path) else { continue; };
            actions.push(lsp_types::CodeAction {
                title: "Add key".into(), kind: Some(lsp_types::CodeActionKind::QUICKFIX),
                edit: Some(lsp_types::WorkspaceEdit {
                    changes: Some(HashMap::from([(target, vec![lsp_types::TextEdit { range: lsp_range(action.target.range), new_text: action.text.clone() }])])),
                    ..Default::default()
                }), ..Default::default()
            });
        }
        actions
    }

    fn outline(&self, params: &Value) -> Option<DocumentSymbolResponse> {
        let uri = params.pointer("/textDocument/uri")?.as_str()?;
        let document = self.documents.get(uri)?;
        if let Some(template) = &document.template {
            let mut symbols: Vec<DocumentSymbol> = document.inspection.outline.iter().filter(|item| item.kind == OutlineKind::Object).map(document_symbol).collect();
            for symbol in &mut symbols {
                symbol.range = lsp_types::Range { start: lsp_types::Position::default(), end: lsp_position(LineIndex::new(&template.source).position(template.source.len() as u32)) };
                let item = document.inspection.outline.iter().find(|item| item.name == symbol.name).unwrap();
                symbol.selection_range = lsp_range(template.range(&document.text, item.selection));
                symbol.children = symbol.children.take().map(|children| children.into_iter().filter(|c| c.kind == SymbolKind::FIELD).map(|mut c| {
                    let line = template.source.lines().nth(template.header.start.line as usize).unwrap_or("");
                    let start = line.find('(').and_then(|i| line[i..].find(&c.name).map(|j| i + j)).unwrap_or(0);
                    let prefix: usize = template.source.split_inclusive('\n').take(template.header.start.line as usize).map(str::len).sum();
                    c.range = lsp_range(LineIndex::new(&template.source).range(okkama_compiler::Span::new((prefix + start) as u32, (prefix + start + c.name.len()) as u32))); c.selection_range = c.range; c }).collect());
            }
            return Some(DocumentSymbolResponse::Nested(symbols));
        }
        // The outline is syntax: the current text's when it parses (#1128).
        let inspection = if document.inspection.parsed {
            &document.inspection
        } else {
            document.answers.answering()?.1
        };
        Some(DocumentSymbolResponse::Nested(
            inspection.outline.iter().map(document_symbol).collect(),
        ))
    }
}

/// Whether the editor shows a diagnostic (#1382): every one but a
/// `missing-docs` warning, which would flag each public declaration while it
/// is being written. `okkama lint` and the documentation gates still report
/// it, and a completed std wave's `missing-docs` error (a `check` failure)
/// still shows.
fn shown_in_editor(found: &ide::Diagnostic) -> bool {
    !(found.code.as_deref() == Some("missing-docs") && found.severity == ide::Severity::Warning)
}

/// Where copies of other files' errors go: the first import declaration, as
/// the syntax tree has it (#1017: the first letters `import` anywhere, in a
/// comment too, were taken); the first line when the file does not parse.
fn first_import_range(source: &SourceFile) -> ide::Range {
    let text = source.text();
    let lines = LineIndex::new(text);
    let options = okkama_compiler::syntax::ParseOptions::default();
    let span = okkama_compiler::syntax::parse(source, &options)
        .ok()
        .and_then(|program| program.imports.first().map(|import| import.span))
        .unwrap_or_else(|| okkama_compiler::Span::new(0, text.find('\n').unwrap_or(text.len()) as u32));
    lines.range(span)
}

fn lsp_position(position: ide::Position) -> lsp_types::Position {
    lsp_types::Position {
        line: position.line,
        character: position.character,
    }
}

fn lsp_range(range: ide::Range) -> lsp_types::Range {
    lsp_types::Range {
        start: lsp_position(range.start),
        end: lsp_position(range.end),
    }
}

fn lsp_diagnostic(
    range: ide::Range,
    severity: ide::Severity,
    message: String,
) -> lsp_types::Diagnostic {
    lsp_types::Diagnostic {
        range: lsp_range(range),
        severity: Some(match severity {
            ide::Severity::Error => DiagnosticSeverity::ERROR,
            ide::Severity::Warning => DiagnosticSeverity::WARNING,
            ide::Severity::Note => DiagnosticSeverity::INFORMATION,
        }),
        source: Some("okkama".to_string()),
        message,
        ..lsp_types::Diagnostic::default()
    }
}

#[allow(deprecated)] // `DocumentSymbol::deprecated` обязателен в 0.97.
fn document_symbol(item: &OutlineItem) -> DocumentSymbol {
    DocumentSymbol {
        name: item.name.clone(),
        detail: (!item.detail.is_empty()).then(|| item.detail.clone()),
        kind: match item.kind {
            OutlineKind::Object => SymbolKind::CLASS,
            OutlineKind::Role => SymbolKind::INTERFACE,
            OutlineKind::Enum => SymbolKind::ENUM,
            OutlineKind::EnumCase => SymbolKind::ENUM_MEMBER,
            OutlineKind::Field => SymbolKind::FIELD,
            OutlineKind::Constructor => SymbolKind::CONSTRUCTOR,
            OutlineKind::Action => SymbolKind::METHOD,
            OutlineKind::Cap => SymbolKind::STRUCT,
            OutlineKind::Native => SymbolKind::FUNCTION,
            OutlineKind::Constant => SymbolKind::CONSTANT,
            OutlineKind::Test => SymbolKind::EVENT,
            OutlineKind::Main => SymbolKind::FUNCTION,
        },
        tags: None,
        deprecated: None,
        range: lsp_range(item.range),
        selection_range: lsp_range(item.selection),
        children: (!item.children.is_empty())
            .then(|| item.children.iter().map(document_symbol).collect()),
    }
}

/// `file:///a/b%20c.ok` → `/a/b c.ok`.
fn uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?))
}

/// Путь → `file://` URI с процентным кодированием.
fn path_uri(path: &str) -> Option<Uri> {
    let mut text = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            text.push(byte as char);
        } else {
            text.push_str(&format!("%{byte:02X}"));
        }
    }
    Uri::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documentation_reads_unsaved_imports_and_the_selected_overload() {
        let dir = std::env::temp_dir().join(format!("okkama-lsp-doc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let library = "module money;\n// A public amount.\nobject Money {\n    Money() {}\n    // Integer amount.\n    plus(x is int) is int { x; }\n    // Text amount.\n    plus(x is string) is string { x; }\n    // A private secret.\n    hidden secret() is void {}\n}\n";
        let path = dir.join("money.ok");
        std::fs::write(&path, library).unwrap();
        let app = dir.join("app.ok");
        let text = "module app;\nimport \"money\" take Money;\nmain() is int { Money().plus(1); }\n";
        let uri = path_uri(app.to_str().unwrap()).unwrap().to_string();
        let library_uri = path_uri(path.to_str().unwrap()).unwrap().to_string();
        let (connection, _client) = Connection::memory();
        let (generation, generated) = template::worker();
    let mut server = Server { connection, documents: HashMap::new(), stdlib: None, import_dirs: Vec::new(), headers: source_set::Headers::default(), generation, generated, generated_overlays: Vec::new(), revision: 0, generating: false, pending: Vec::new(), deferred: Vec::new() };
        let mut dirty = Vec::new();
        for (uri, text) in [(&uri, text.to_string()), (&library_uri, library.replace("Integer amount", "Unsaved amount"))] {
            server.notification(Notification::new("textDocument/didOpen".into(), serde_json::json!({"textDocument": {"uri": uri, "text": text, "version": 1}})), &mut dirty);
        }
        server.check(&uri);
        let params = serde_json::json!({"textDocument": {"uri": uri}, "position": {"line": 2, "character": 25}});
        let hover = serde_json::to_value(server.hover(&params).unwrap()).unwrap();
        let value = hover.pointer("/contents/value").unwrap().as_str().unwrap();
        assert!(value.contains("Unsaved amount"), "{value}");
        assert!(!value.contains("Text amount"));
        let doc = &server.documents[&uri].inspection;
        let members = &doc.members["Money"];
        assert!(members.iter().any(|m| m.documentation.contains("Unsaved amount")));
        assert!(!members.iter().any(|m| m.label == "secret"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// #1382: only a `missing-docs` warning is left out of the editor; its
    /// error (a completed std wave), other rules and analysis errors stay.
    #[test]
    fn the_editor_leaves_out_only_missing_docs_warnings() {
        let found = |code: Option<&str>, severity| ide::Diagnostic {
            path: "a.ok".into(), range: ide::Range::default(), severity, message: String::new(),
            code: code.map(str::to_string), unnecessary: false, fix: None,
        };
        assert!(!shown_in_editor(&found(Some("missing-docs"), ide::Severity::Warning)));
        assert!(shown_in_editor(&found(Some("missing-docs"), ide::Severity::Error)));
        assert!(shown_in_editor(&found(Some("unresolved-doc-link"), ide::Severity::Warning)));
        assert!(shown_in_editor(&found(Some("doc-note"), ide::Severity::Warning)));
        assert!(shown_in_editor(&found(None, ide::Severity::Error)));
        assert!(shown_in_editor(&found(None, ide::Severity::Warning)));
    }

    #[test]
    fn file_uris_round_trip_with_escapes() {
        let path = "/Volumes/My Disk/проект/a+b.ok";
        let uri = path_uri(path).unwrap();
        assert_eq!(
            uri.as_str(),
            "file:///Volumes/My%20Disk/%D0%BF%D1%80%D0%BE%D0%B5%D0%BA%D1%82/a%2Bb.ok"
        );
        assert_eq!(uri_path(uri.as_str()).unwrap(), PathBuf::from(path));
        assert_eq!(
            uri_path("file:///a%3Ab.ok").unwrap(),
            PathBuf::from("/a:b.ok")
        );
    }
    #[test]
    fn the_position_encoding_is_negotiated() {
        let offer = |kinds: Value| serde_json::json!({ "capabilities": { "general": { "positionEncodings": kinds } } });
        assert_eq!(negotiate_encoding(&offer(serde_json::json!(["utf-16", "utf-8"]))), ide::Encoding::Utf8);
        assert_eq!(negotiate_encoding(&offer(serde_json::json!(["utf-32", "utf-16"]))), ide::Encoding::Utf32);
        assert_eq!(negotiate_encoding(&offer(serde_json::json!(["utf-16"]))), ide::Encoding::Utf16);
        assert_eq!(negotiate_encoding(&serde_json::json!({ "capabilities": {} })), ide::Encoding::Utf16);
    }
}
