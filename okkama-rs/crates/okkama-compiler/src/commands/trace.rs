//! Место и стек вызовов неперехваченного отказа — для диагностики запуска.
//!
//! Стек собирает рантайм при раскрутке отказа (`Failure::trace`): пары
//! «функция, номер инструкции» в нумерации, сохранённой при генерации Sparrow. Здесь они
//! превращаются в файлы, строки и колонки по отладочным сведениям OIR.
//!
//! Since #1125 it lives with the commands: the CLI and the playground (okkama-wasm, which has the module but no
//! Sparrow) draw one stack. Nothing here reads the environment: the caller passes its current directory.
use crate::diagnostics::display_width;
use crate::{ir, source::{LineColumn, SourceFile, Span}};
use okkama_runtime_core::failure::{Site, frame_name, stack_text_by};
use std::collections::HashMap;
use std::fmt::Write;

/// Место отказа (строка исходника с подчёркиванием) и стек вызовов.
/// Пустая строка — стек пуст. Paths inside `cwd` are shown relative to it.
pub fn render_trace(module: &ir::Module, trace: &[Site], cwd: Option<&str>) -> String {
    let name = |site: Site| {
        module.functions.get(site.function as usize).map_or_else(|| "?".to_string(), |function| frame_name(&function.symbol).into_owned())
    };
    render_places_or(trace, &name, &|site| {
        let (source, span) = place(module, site)?;
        Some(Place {
            file: display_path(source, cwd),
            at: source.location(span.start),
            root: module.in_root(ir::FuncId(site.function as usize)),
            snippet: Some((source, span)),
        })
    }, &|site| format!("{} (pc {})", name(site), site.pc))
}

/// Where a frame is: the file as shown, the line and column, whether the file is the program's own (not an import),
/// and the source with the span when its line can be shown (#1403: a map without the file still places the frame).
pub(crate) struct Place<'a> {
    pub file: String,
    pub at: LineColumn,
    pub root: bool,
    pub snippet: Option<(&'a SourceFile, Span)>,
}

/// The place and the stack from any source of places (#1403): a frame without a place is shown by its name.
pub(crate) fn render_places<'a>(trace: &[Site], name: &dyn Fn(Site) -> String, place: &dyn Fn(Site) -> Option<Place<'a>>) -> String {
    render_places_or(trace, name, place, &name)
}

fn render_places_or<'a>(
    trace: &[Site],
    name: &dyn Fn(Site) -> String,
    place: &dyn Fn(Site) -> Option<Place<'a>>,
    unplaced: &dyn Fn(Site) -> String,
) -> String {
    if trace.is_empty() {
        return String::new();
    }
    // Строка кадра — одна на место, а не на кадр: глубокая рекурсия даёт
    // миллионы кадров из нескольких мест (#241). Кадры — номера строк.
    let mut texts: Vec<String> = Vec::new();
    let mut by_text: HashMap<String, usize> = HashMap::new();
    let mut by_site: HashMap<Site, usize> = HashMap::new();
    let frames: Vec<usize> = trace
        .iter()
        .map(|site| {
            *by_site.entry(*site).or_insert_with(|| {
                let text = match place(*site) {
                    Some(place) => format!("{} ({}:{}:{})", name(*site), place.file, place.at.line, place.at.column),
                    None => unplaced(*site),
                };
                *by_text.entry(text.clone()).or_insert_with(|| {
                    texts.push(text);
                    texts.len() - 1
                })
            })
        })
        .collect();
    // Подчёркивается ближайший к отказу кадр кода программы, а не импорта:
    // отказ внутри std чаще всего вызван строкой программы.
    let shown = trace
        .iter()
        .filter_map(|site| place(*site).filter(|place| place.snippet.is_some()))
        .find(|place| place.root)
        .or_else(|| trace.iter().filter_map(|site| place(*site)).find(|place| place.snippet.is_some()));
    let mut out = String::new();
    if let Some(Place { file, at, snippet: Some((source, span)), .. }) = shown {
        out.push_str(&snippet(source, span, &file, at));
    }
    out.push_str(&stack_text_by("Stack trace (most recent call first):", &frames, |text| texts[*text].clone()));
    out
}

/// Исходник и место инструкции кадра.
fn place(module: &ir::Module, site: Site) -> Option<(&SourceFile, crate::source::Span)> {
    let func = ir::FuncId(site.function as usize);
    let source = module.source_of(func)?;
    let span = module.functions.get(func.0)?.span_at(site.pc)?;
    Some((source, span))
}

/// ` --> файл:строка:колонка`, строка исходника и подчёркивание места.
fn snippet(source: &SourceFile, span: Span, file: &str, start: LineColumn) -> String {
    let end = source.location(span.end);
    let text = source.line_text(start.line);
    let gutter = start.line.to_string();
    let pad = " ".repeat(gutter.len());
    // Columns are characters, the terminal shows cells: the carets follow
    // display width, as the compiler's diagnostics do (#1017; a wide
    // character before the place shifted them left).
    let chars: Vec<char> = text.chars().collect();
    let first = (start.column.saturating_sub(1) as usize).min(chars.len());
    let last = if end.line == start.line {
        (end.column.saturating_sub(1) as usize).clamp(first, chars.len())
    } else {
        chars.len()
    };
    let cells = |part: &[char]| part.iter().map(|&ch| display_width(ch)).sum::<usize>();
    let shown: String = chars.iter().map(|&ch| if ch.is_control() { ' ' } else { ch }).collect();
    let mut out = String::new();
    let _ = writeln!(out, "{pad}--> {file}:{}:{}", start.line, start.column);
    let _ = writeln!(out, "{pad} |");
    let _ = writeln!(out, "{gutter} | {shown}");
    let _ = writeln!(out, "{pad} | {}{}", " ".repeat(cells(&chars[..first])), "^".repeat(cells(&chars[first..last]).max(1)));
    out
}

/// Путь файла: относительно текущего каталога, если файл внутри него (the diagnostics' rule, #1119).
fn display_path(source: &SourceFile, cwd: Option<&str>) -> String {
    cwd.map_or_else(|| source.name().to_string(), |dir| crate::source::display_name(source.name(), dir))
}
