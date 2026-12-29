//! Сведения о программе для редактора (сервер языка, `okkama lsp`).
//!
//! [`Inspection`] — результат одного прохода по открытому файлу: диагностики
//! (синтаксис, анализ, предупреждения), символы для наведения и перехода к
//! определению и структура файла. Позиции — в единицах протокола LSP:
//! строки с нуля, столбец в кодовых единицах UTF-16; внутри компилятора
//! по-прежнему байтовые смещения ([`Span`]).
//!
//! Анализ мягкий ([`crate::analysis::analyze_lenient`]): тела проверяются и
//! при ошибках, поэтому наведение работает в файле, где ещё есть ошибки
//! типов. Разбор восстанавливается после синтаксических ошибок (#47): есть
//! все ошибки и структура уцелевших объявлений.

mod complete;
mod index;
pub(crate) mod lint;
mod module_files;
pub(crate) mod outline;
mod std_paths;
pub use std_paths::{Stamp, StdCompletion, StdKind, StdTree, std_completions};
#[cfg(not(target_arch = "wasm32"))]
mod std_disk;
#[cfg(not(target_arch = "wasm32"))]
pub use std_disk::{DiskStd, Overlay};

pub use complete::{Context, builtin_members, keywords, renamable_to};
pub use index::build;
pub use lint::{RuleDoc, is_generated, lint, lint_intact, rule_doc};
pub use module_files::{FileHeader, file_header, needed_siblings};
pub use outline::outline;

use crate::source::{SourceFile, Span};
use crate::syntax::ast;

/// Есть ли в разобранном файле тесты или fakes — код тестового режима (§14).
pub fn program_has_tests(program: &ast::Program) -> bool {
    program.items.iter().any(|item| match item {
        ast::Item::Test(_) => true,
        ast::Item::Object(decl) => decl
            .members
            .iter()
            .any(|member| matches!(member, ast::ObjectMember::Test(_))),
        ast::Item::Role(decl) => decl
            .members
            .iter()
            .any(|member| matches!(member, ast::RoleMember::Test(_) | ast::RoleMember::Fake(_))),
        _ => false,
    })
}

/// Позиция LSP: строка и столбец (UTF-16) с нуля.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

/// Место в файле `path` (имя [`SourceFile`]: путь файла).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub path: String,
    pub range: Range,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    /// A review aid (#1195, owner's ruling on M1: `accessor`): printed by `okkama lint`, Information in the editor,
    /// and never a reason for a non-zero exit status, so a deliberate exception (style guide 11.4) can stay.
    Note,
}

impl Severity {
    /// The word `okkama lint` prints (`warning[unused-let]`) and the playground's `severity`.
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Note => "note",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub path: String,
    pub range: Range,
    pub severity: Severity,
    pub message: String,
    /// Правило линтера (`unused-let`, ...); у ошибок анализа — нет.
    pub code: Option<String>,
    /// Лишний код (неиспользуемое, недостижимое): редактор показывает его бледным.
    pub unnecessary: bool,
    /// The text that mends it, when there is one right text (#1546): the editor's quick fix.
    pub fix: Option<Edit>,
}

/// A range of the diagnostic's file and the text to put there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range,
    pub text: String,
}

impl Edit {
    pub fn of(fix: Option<&crate::diagnostics::Fix>, lines: &LineIndex<'_>) -> Option<Self> {
        fix.map(|fix| Edit { range: lines.range(fix.span), text: fix.text.clone() })
    }
}

/// Имя или конструкция корневого файла: что показать при наведении и куда
/// ведёт переход к определению.
#[derive(Clone, Debug)]
pub struct Symbol {
    pub span: Span,
    /// Markdown: блок кода с сигнатурой, затем документирующий комментарий.
    pub hover: String,
    pub definition: Option<Location>,
    /// Ключ типа значения (`Inspection::members`) для дополнения после `.`.
    pub ty: Option<String>,
    /// Локальная или параметр: все вхождения в этом файле, можно переименовать.
    pub local: bool,
    cap_shorthand: bool,
}

impl Symbol {
    /// Renaming the local in `let (:name) = card;` introduces an alias.
    /// The cap field keeps its name, including in a commented selection.
    pub fn rename_edit(&self, text: &str, new: &str) -> (Span, String) {
        if self.cap_shorthand {
            return (Span::empty(self.span.end), format!(" as {new}"));
        }
        rename_edit(text, self.span, new)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CompletionKind {
    Method,
    Field,
    Variable,
    Object,
    Role,
    Enum,
    EnumMember,
    Function,
    Keyword,
    Module,
    /// Имя аргумента именованного вызова: `zip:`.
    Argument,
}

/// Вариант дополнения.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub label: String,
    pub kind: CompletionKind,
    /// Сигнатура или тип.
    pub detail: String,
    pub documentation: String,
    /// Вставляемый текст: snippet LSP (`name(${1:x})`), если `snippet`.
    pub insert: String,
    pub snippet: bool,
}

/// Тело корня: его локальные и объект `self`.
#[derive(Clone, Debug, Default)]
pub struct Scope {
    pub span: Span,
    /// Имя, тип, смещение объявления.
    pub locals: Vec<(String, String, u32)>,
    pub selectors: std::collections::HashMap<String, String>,
    /// Ключ членов `self` (`self:Name`), если тело принадлежит объекту.
    pub object: Option<String>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum OutlineKind {
    Object,
    Role,
    Enum,
    EnumCase,
    Field,
    Constructor,
    Action,
    Cap,
    Native,
    Test,
    Main,
    /// `const` модуля (#153).
    Constant,
}

/// Элемент структуры файла (`textDocument/documentSymbol`).
#[derive(Clone, Debug)]
pub struct OutlineItem {
    pub name: String,
    pub detail: String,
    pub kind: OutlineKind,
    pub range: Range,
    pub selection: Range,
    pub children: Vec<OutlineItem>,
}

/// A source edit offered for an unknown static key; parameters remain editable.
#[derive(Clone, Debug)]
pub struct KeyAction {
    pub generated: bool,
    pub range: Range,
    pub target: Location,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Inspection {
    pub selector_aliases: std::collections::HashMap<String, String>,
    pub key_actions: Vec<KeyAction>,
    pub diagnostics: Vec<Diagnostic>,
    pub symbols: Vec<Symbol>,
    pub outline: Vec<OutlineItem>,
    /// Члены по ключу типа (`Money`, `@int`), `self:Name` (с приватными и
    /// полями), `static:Enum` (варианты), `namespace:alias`, `module:path`.
    pub members: std::collections::HashMap<String, Vec<Completion>>,
    pub scopes: Vec<Scope>,
    /// Имена области модуля: типы, natives, пространства имён.
    pub globals: Vec<Completion>,
    /// Корневой файл разобран: символы и структура соответствуют тексту.
    pub parsed: bool,
    /// The file parsed, its std paths and imports resolved and analysis ran: its symbols, members and scopes
    /// describe the text (#1128). A file whose import or std path does not resolve parsed but has none.
    pub analysed: bool,
}

/// The inspection an editor's answer about a file uses (#1128), one rule for the language server and the
/// playground: the last one that was analysed ([`Inspection::analysed`]). A text that does not parse, or whose
/// std path or import does not resolve (`std.coll` while it is being typed), keeps the earlier answers instead of
/// costing every symbol; its diagnostics are still shown. The outline needs only a parse.
#[derive(Clone, Debug, Default)]
pub struct Answering {
    last: Option<(std::rc::Rc<str>, std::rc::Rc<Inspection>)>,
}

impl Answering {
    /// `inspection` of `text` was made: it answers from now on if it was analysed.
    pub fn record(&mut self, text: &std::rc::Rc<str>, inspection: &std::rc::Rc<Inspection>) {
        if inspection.analysed {
            self.last = Some((std::rc::Rc::clone(text), std::rc::Rc::clone(inspection)));
        }
    }

    /// The text and inspection that answer: the last analysed one, if any.
    pub fn answering(&self) -> Option<(&std::rc::Rc<str>, &std::rc::Rc<Inspection>)> {
        self.last.as_ref().map(|(text, inspection)| (text, inspection))
    }
}

impl Inspection {
    /// Вхождения имени под курсором: все символы с тем же определением
    /// (и само определение, если оно в этом файле), по порядку.
    pub fn occurrences(&self, offset: u32) -> Vec<&Symbol> {
        let Some(found) = self.symbol_at(offset) else {
            return Vec::new();
        };
        let Some(definition) = &found.definition else {
            return vec![found];
        };
        let mut all: Vec<&Symbol> = self
            .symbols
            .iter()
            .filter(|symbol| symbol.definition.as_ref() == Some(definition))
            .collect();
        all.sort_by_key(|symbol| symbol.span.start);
        all.dedup_by_key(|symbol| symbol.span);
        all
    }

    /// Символ под курсором: самый узкий span, содержащий `offset` (конец
    /// включительно — курсор сразу после имени тоже на нём).
    pub fn symbol_at(&self, offset: u32) -> Option<&Symbol> {
        self.symbols
            .iter()
            .filter(|symbol| symbol.span.start <= offset && offset <= symbol.span.end)
            .min_by_key(|symbol| symbol.span.len())
    }
}

/// The edit that renames the occurrence of a local at `span` to `new` (#1567). An occurrence written as the
/// shorthand argument `:name` is both the label and the value, so renaming the local keeps the label and writes
/// the named argument out: `Customer(:name)` becomes `Customer(name: new)`. For cap binding declarations
/// use [`Symbol::rename_edit`] to preserve the selection.
pub fn rename_edit(text: &str, span: Span, new: &str) -> (Span, String) {
    let start = span.start as usize;
    let before = text.get(..start).unwrap_or_default();
    if let Some(head) = before.strip_suffix(':')
        && head.trim_end().ends_with(['(', ','])
    {
        let label = text.get(start..span.end as usize).unwrap_or_default();
        return (Span::new(span.start - 1, span.end), format!("{label}: {new}"));
    }
    (span, new.to_string())
}

/// Единица столбца позиции LSP (`positionEncoding`, #48): UTF-16 — значение
/// по умолчанию протокола, UTF-8 и UTF-32 — по согласию клиента.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    #[default]
    Utf16,
    Utf32,
}

impl Encoding {
    fn units(self, ch: char) -> u32 {
        match self {
            Encoding::Utf8 => ch.len_utf8() as u32,
            Encoding::Utf16 => ch.len_utf16() as u32,
            Encoding::Utf32 => 1,
        }
    }
}

/// Кодировка позиций процесса: сервер языка согласует её один раз при
/// `initialize` ([`set_encoding`]); остальные — UTF-16.
static ENCODING: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);

pub fn set_encoding(encoding: Encoding) {
    ENCODING.store(encoding as u8, std::sync::atomic::Ordering::Relaxed);
}

pub fn encoding() -> Encoding {
    match ENCODING.load(std::sync::atomic::Ordering::Relaxed) {
        0 => Encoding::Utf8,
        2 => Encoding::Utf32,
        _ => Encoding::Utf16,
    }
}

/// Перевод байтовых смещений текста в позиции LSP и обратно.
#[derive(Debug)]
pub struct LineIndex<'a> {
    text: &'a str,
    starts: Vec<usize>,
    encoding: Encoding,
}

impl<'a> LineIndex<'a> {
    /// В кодировке процесса ([`encoding`]).
    pub fn new(text: &'a str) -> Self {
        Self::with_encoding(text, encoding())
    }

    pub fn with_encoding(text: &'a str, encoding: Encoding) -> Self {
        let mut starts = vec![0];
        for (offset, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                starts.push(offset + 1);
            }
        }
        Self { text, starts, encoding }
    }

    /// Конец строки `line` без `\n` и без `\r` перед ним.
    fn line_end(&self, line: usize) -> usize {
        let end = self.starts.get(line + 1).map_or(self.text.len(), |next| next - 1);
        if end > self.starts[line] && self.text.as_bytes()[end - 1] == b'\r' {
            end - 1
        } else {
            end
        }
    }

    pub fn position(&self, offset: u32) -> Position {
        let mut offset = (offset as usize).min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        let line = self.starts.partition_point(|start| *start <= offset) - 1;
        let start = self.starts[line];
        // `\r` of CRLF belongs to the line break, not to the line.
        let offset = offset.min(self.line_end(line).max(start));
        let character = self.text[start..offset].chars().map(|ch| self.encoding.units(ch)).sum();
        Position { line: line as u32, character }
    }

    pub fn range(&self, span: Span) -> Range {
        Range {
            start: self.position(span.start),
            end: self.position(span.end),
        }
    }

    /// Смещение позиции LSP; столбец за концом строки — конец строки,
    /// столбец внутри символа — начало следующего символа.
    pub fn offset(&self, position: Position) -> u32 {
        let line = position.line as usize;
        if line >= self.starts.len() {
            return self.text.len() as u32;
        }
        let (start, end) = (self.starts[line], self.line_end(line));
        let mut units = 0u32;
        for (index, ch) in self.text[start..end].char_indices() {
            if units >= position.character {
                return (start + index) as u32;
            }
            units += self.encoding.units(ch);
        }
        end as u32
    }
}

/// Комментарий `//` непосредственно над объявлением, начинающимся в `offset`
/// (строки без `//`, пустая строка между — конец комментария): правило единой
/// модели документации (`crate::doc`, #512).
pub fn doc_comment(source: &SourceFile, offset: u32) -> String {
    crate::doc::comment_above(source, offset)
}

/// Markdown наведения: сигнатура в блоке `okkama`, затем документация.
pub(crate) fn hover_text(signature: &str, doc: &str) -> String {
    if doc.trim().is_empty() {
        format!("```okkama\n{signature}\n```")
    } else {
        format!("```okkama\n{signature}\n```\n\n{}", doc)
    }
}

#[cfg(test)]
mod tests;
