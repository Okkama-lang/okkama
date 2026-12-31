//! Дополнение и подсказка сигнатуры.
//!
//! Во время набора текст обычно не разбирается (`receiver.` без имени),
//! поэтому типы берутся из последней успешной проверки, а контекст — из
//! текущего текста: позиция в нём переносится в проверенный текст по
//! общему началу или общему концу двух текстов (правка обычно одна и рядом
//! с курсором).

use super::{Completion, CompletionKind, Inspection};

/// End a selector at a delimiter token, including quoted commas and parentheses.
fn selector_text(text: &str) -> &str {
    use crate::syntax::{lexer, token::TokenKind};
    let end = lexer::lex(text).tokens.into_iter().find(|token| matches!(token.kind, TokenKind::Comma | TokenKind::RightParen | TokenKind::Eof)).map_or(text.len(), |token| token.span.start as usize);
    text[..end].trim()
}

/// Locate the first significant token; comments before the arrow are legal.
fn keyed_tail(text: &str) -> Option<&str> {
    let lexed = crate::syntax::lexer::lex(text);
    let token = lexed.tokens.first()?;
    (text.get(token.span.start as usize..token.span.end as usize)? == "=>")
        .then(|| &text[token.span.end as usize..])
}

fn selector_path(text: &str) -> String {
    let text = selector_text(text);
    crate::syntax::lexer::lex(text).tokens.into_iter()
        .filter(|token| token.kind != crate::syntax::token::TokenKind::Eof)
        .map(|token| &text[token.span.start as usize..token.span.end as usize]).collect()
}
fn canonical_selector(text: &str) -> String {
    use crate::syntax::{lexer, token::{TokenKind, TokenValue}};
    let text = selector_text(text);
    let tokens: Vec<_> = lexer::lex(text).tokens.into_iter().filter(|token| token.kind != TokenKind::Eof).collect();
    let mut values: Vec<_> = tokens.iter().map(|token| match &token.value {
        Some(TokenValue::Int(value)) => value.value().map_or_else(|| value.digits.clone(), |value| value.to_string()),
        Some(TokenValue::Str(value)) => format!("string:{:?}", value.value),
        Some(value) => format!("{value:?}"),
        None => format!("{:?}:{}", token.kind, &text[token.span.start as usize..token.span.end as usize]),
    }).collect();
    if tokens.len() == 2 && text[tokens[0].span.start as usize..tokens[0].span.end as usize] == *"-" && values[1] == "0" {
        values.remove(0);
    }
    values.join(" ")
}

/// Что дополнять в позиции.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Context {
    /// После `receiver.`: начало и конец «якоря» получателя (имя, имя вызова
    /// перед `(`, строковый литерал).
    Member { anchor: (u32, u32), literal: bool },
    /// Имена из `take` импорта `path`.
    Take { path: String },
    /// `case .` or `case a, .` (#1607): the cases of the match subject's enum; `brace` is the `{` of the match.
    ImpliedCase { brace: usize },
    /// `case .received(.` (#1611): the cases of the enum a payload field expects; `path` is each case written on the
    /// way down from the subject with the index of the field the cursor is in.
    NestedCase { brace: usize, path: Vec<(String, usize)> },
    /// Имя в выражении или объявлении.
    Plain,
}

/// The `{` of the `match` whose case pattern list ends at `end`, just before a `.` (#1607): after `case` or after a
/// `,` on a line that starts with `case`.
fn implied_case_match(text: &str, end: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let line_start = text[..end].rfind('\n').map_or(0, |at| at + 1);
    let line = text[line_start..end].trim_start();
    let after_case = text[..end].ends_with("case") && (end == 4 || !is_ident(bytes[end - 5]));
    if !(after_case || (bytes[end - 1] == b',' && line.starts_with("case "))) {
        return None;
    }
    // The innermost `{` still open before the case: the match's.
    let mut depth = 0usize;
    for at in (0..line_start).rev() {
        match bytes[at] {
            b'}' => depth += 1,
            // A match head: `match subject {`, the subject free of braces and statements.
            b'{' if depth == 0 => {
                return text[..at].rfind("match ").filter(|head| !text[*head..at].contains(['{', '}', ';'])).map(|_| at);
            }
            b'{' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The match `{` and the path of `(case, field)` from the subject down to the payload field that ends at `end`,
/// just before a `.` (#1611): `end` follows the `(` or a `,` of a case's payload, and each enclosing payload is a
/// `.case(` or `Enum.case(` that starts at the case's pattern list.
fn nested_case_path(text: &str, end: usize) -> Option<(usize, Vec<(String, usize)>)> {
    let bytes = text.as_bytes();
    if !matches!(bytes[end - 1], b'(' | b',') {
        return None;
    }
    let mut path = Vec::new();
    let mut pos = end;
    loop {
        // The `(` that holds `pos`, counting the commas before it at its depth.
        let (mut depth, mut commas, mut at) = (0usize, 0usize, pos);
        let open = loop {
            if at == 0 {
                return None;
            }
            at -= 1;
            match bytes[at] {
                b')' | b']' => depth += 1,
                b'(' | b'[' if depth == 0 => break at,
                b'(' | b'[' => depth -= 1,
                b',' if depth == 0 => commas += 1,
                b'\n' | b';' | b'{' | b'}' => return None,
                _ => {}
            }
        };
        if bytes[open] != b'(' {
            return None;
        }
        let mut name = open;
        while name > 0 && is_ident(bytes[name - 1]) {
            name -= 1;
        }
        if name == open || name == 0 || bytes[name - 1] != b'.' {
            return None;
        }
        path.push((text[name..open].to_string(), commas));
        // An optional `Enum` before the `.`, then what the pattern follows.
        let mut start = name - 1;
        while start > 0 && is_ident(bytes[start - 1]) {
            start -= 1;
        }
        let mut before = start;
        while before > 0 && bytes[before - 1] == b' ' {
            before -= 1;
        }
        if before == 0 {
            return None;
        }
        let line_start = text[..before].rfind('\n').map_or(0, |at| at + 1);
        let unclosed = text[line_start..before].bytes().fold(0i32, |depth, byte| match byte {
            b'(' => depth + 1,
            b')' => depth - 1,
            _ => depth,
        });
        if unclosed == 0
            && let Some(brace) = implied_case_match(text, before)
        {
            path.reverse();
            return Some((brace, path));
        }
        if !matches!(bytes[before - 1], b'(' | b',') {
            return None;
        }
        pos = before;
    }
}

/// `text` with each whole name of `names` replaced by its type in `args` (a payload type of a generic enum).
fn substitute(text: &str, names: &[String], args: &[String]) -> String {
    let mut out = String::new();
    let mut word = String::new();
    for ch in text.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            word.push(ch);
            continue;
        }
        match names.iter().position(|name| *name == word) {
            Some(index) if index < args.len() => out.push_str(&args[index]),
            _ => out.push_str(&word),
        }
        word.clear();
        out.push(ch);
    }
    out.pop();
    out
}

/// The type arguments of `Name<A, B<C>>`, split at the top level.
fn type_args(key: &str) -> Vec<String> {
    let Some(inner) = key.split_once('<').and_then(|(_, rest)| rest.strip_suffix('>')) else {
        return Vec::new();
    };
    let (mut out, mut depth, mut current) = (Vec::new(), 0usize, String::new());
    for ch in inner.chars() {
        match ch {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(current.trim().to_string());
                current.clear();
                continue;
            }
            _ => {}
        }
        current.push(ch);
    }
    out.push(current.trim().to_string());
    out
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Начало имени, которое дописывается в `offset`.
pub fn prefix_start(text: &str, offset: u32) -> u32 {
    let bytes = text.as_bytes();
    let mut start = (offset as usize).min(bytes.len());
    while start > 0 && is_ident(bytes[start - 1]) {
        start -= 1;
    }
    start as u32
}

impl Context {
    pub fn at(text: &str, offset: u32) -> Context {
        let bytes = text.as_bytes();
        let start = prefix_start(text, offset) as usize;
        let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
        let line = text[line_start..start].trim_start();
        if let Some(rest) = line.strip_prefix("import \"")
            && let Some((path, tail)) = rest.split_once('"')
                && (tail.contains(" take ") || tail.trim_end().ends_with("take")) {
                    return Context::Take {
                        path: path.to_string(),
                    };
                }
        let mut dot = start;
        while dot > 0 && bytes[dot - 1] == b' ' {
            dot -= 1;
        }
        let separator = if text[..dot].ends_with("::") { 2 } else if dot > 0 && bytes[dot - 1] == b'.' && !(dot >= 2 && bytes[dot - 2] == b'.') { 1 } else { return Context::Plain; };
        let mut end = dot - separator;
        while end > 0 && bytes[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
        if end == 0 {
            return Context::Plain;
        }
        if let Some((brace, path)) = nested_case_path(text, end) {
            return Context::NestedCase { brace, path };
        }
        if let Some(brace) = implied_case_match(text, end) {
            return Context::ImpliedCase { brace };
        }
        match bytes[end - 1] {
            b')' => match matching_open(bytes, end - 1, b'(', b')') {
                Some(open) => {
                    let name_end = open;
                    let mut name_start = name_end;
                    while name_start > 0 && is_ident(bytes[name_start - 1]) {
                        name_start -= 1;
                    }
                    if name_start == name_end {
                        Context::Plain
                    } else {
                        Context::Member {
                            anchor: (name_start as u32, name_end as u32),
                            literal: false,
                        }
                    }
                }
                None => Context::Plain,
            },
            b'"' | b'`' => Context::Member {
                anchor: ((end - 1) as u32, end as u32),
                literal: true,
            },
            // `all[0].`: an element (#225).
            b']' => match matching_open(bytes, end - 1, b'[', b']') {
                Some(open) => Context::Member {
                    anchor: (open as u32, end as u32),
                    literal: false,
                },
                None => Context::Plain,
            },
            byte if is_ident(byte) => {
                let mut name_start = end;
                while name_start > 0 && is_ident(bytes[name_start - 1]) {
                    name_start -= 1;
                }
                if bytes[name_start].is_ascii_digit() {
                    return Context::Plain;
                }
                Context::Member {
                    anchor: (name_start as u32, end as u32),
                    literal: false,
                }
            }
            _ => Context::Plain,
        }
    }
}

/// Позиция открывающей скобки для закрывающей в `close` (строки не учитываются).
fn matching_open(bytes: &[u8], close: usize, open: u8, shut: u8) -> Option<usize> {
    let mut depth = 0usize;
    let mut index = close + 1;
    while index > 0 {
        index -= 1;
        if bytes[index] == shut {
            depth += 1;
        } else if bytes[index] == open {
            depth -= 1;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

/// Имя, которое начинается в `at`.
fn name_at(text: &str, at: usize) -> &str {
    let rest = text.get(at..).unwrap_or("");
    &rest[..rest.bytes().take_while(|byte| is_ident(*byte)).count()]
}

/// Смещение `offset` текущего текста в проверенном (`analyzed`).
pub fn map_offset(analyzed: &str, text: &str, offset: u32) -> Option<u32> {
    if analyzed == text {
        return Some(offset);
    }
    let (a, b) = (analyzed.as_bytes(), text.as_bytes());
    // Общие начало и конец не режут имя: `obj` и `out` не совпадают в `o`.
    let mut prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let split = |at: usize| {
        a.get(at).is_some_and(|byte| is_ident(*byte))
            || b.get(at).is_some_and(|byte| is_ident(*byte))
    };
    while prefix > 0 && is_ident(b[prefix - 1]) && split(prefix) {
        prefix -= 1;
    }
    if (offset as usize) <= prefix {
        return Some(offset);
    }
    let limit = a.len().min(b.len()) - prefix;
    let mut suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(limit)
        .take_while(|(x, y)| x == y)
        .count();
    let joined =
        |text: &[u8], suffix: usize| text.len() > suffix && is_ident(text[text.len() - suffix - 1]);
    while suffix > 0 && is_ident(b[b.len() - suffix]) && (joined(a, suffix) || joined(b, suffix)) {
        suffix -= 1;
    }
    if offset as usize >= b.len() - suffix {
        return Some((offset as usize + a.len() - b.len()) as u32);
    }
    None
}

/// Позиция для поиска областей видимости: перенесённая или начало правки.
fn scope_offset(analyzed: &str, text: &str, offset: u32) -> u32 {
    map_offset(analyzed, text, offset).unwrap_or_else(|| {
        analyzed
            .bytes()
            .zip(text.bytes())
            .take_while(|(a, b)| a == b)
            .count() as u32
    })
}

/// Тип результата из подписи `(a is int) is R` (без `^` successor).
/// A builtin's generic result for a concrete receiver (#225): `T` of `@T`,
/// `K` and `V` of `%K:V`.
fn instantiate(receiver: &str, result: String) -> String {
    let (element, key, value) = if let Some(element) = receiver.strip_prefix('@') {
        (Some(element), None, None)
    } else if let Some((key, value)) = receiver.strip_prefix('%').and_then(|map| map.split_once(':')) {
        (None, Some(key), Some(value))
    } else {
        return result;
    };
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        let replaced = match word.as_str() {
            "T" => element,
            "K" => key,
            "V" => value,
            _ => None,
        };
        out.push_str(replaced.unwrap_or(word));
        word.clear();
    };
    for ch in result.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            word.push(ch);
        } else {
            flush(&mut word, &mut out);
            out.push(ch);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn result_type(detail: &str) -> Option<String> {
    let (_, result) = detail.rsplit_once(" is ")?;
    let result = result.trim().trim_start_matches('^');
    (result != "void").then(|| result.to_string())
}

impl Inspection {
    fn selector_shadowed(&self, analyzed: &str, text: &str, offset: u32, key: &str) -> bool {
        let path = selector_path(key);
        let root = path.split('.').next().unwrap_or("");
        let at = scope_offset(analyzed, text, offset);
        self.scopes.iter().filter(|scope| scope.span.start <= at && at <= scope.span.end)
            .any(|scope| scope.locals.iter().any(|(name, _, declared)| name == root && *declared < at))
    }

    /// Члены типа по ключу (кэш индекса или встроенные).
    fn members_for(&self, key: &str) -> Vec<Completion> {
        self.members
            .get(key)
            .cloned()
            .unwrap_or_else(|| builtin_members(key))
    }

    /// What `::` after the expression that ends at `end` selects (#1814): the views of an object, the computed fields
    /// of a view, and in a view declared outside its object the object's own fields (`Customer::name`).
    fn selected(&self, analyzed: &str, text: &str, end: usize, depth: usize) -> Vec<Completion> {
        let written = text[..end].trim_end();
        let name = &written[written.trim_end_matches(|ch: char| ch.is_ascii_alphanumeric() || ch == '_').len()..];
        if let Some(key) = self.infer(analyzed, text, end, depth) {
            if let Some(views) = self.members.get(&format!("views:{key}")) {
                return views.clone();
            }
            if key.contains("::") {
                return self.members_for(&key);
            }
        }
        let mut found = self.members.get(&format!("views:{name}")).cloned().unwrap_or_default();
        let owner = format!("self:{name}");
        if self.scope_object(scope_offset(analyzed, text, end as u32)).as_ref() == Some(&owner) {
            found.extend(self.members_for(&owner).into_iter().filter(|member| member.kind == CompletionKind::Field));
        }
        found
    }

    /// The cases of the enum `key` names, for an implied case (#1607, #1611).
    fn cases_of(&self, key: &str) -> Vec<Completion> {
        let name = key.split('<').next().unwrap_or(key);
        if name == "Maybe" {
            return ["some", "none"]
                .map(|case| Completion {
                    label: case.to_string(),
                    kind: CompletionKind::EnumMember,
                    detail: format!("Maybe.{case}"),
                    documentation: String::new(),
                    insert: case.to_string(),
                    snippet: false,
                })
                .to_vec();
        }
        self.members.get(&format!("static:{name}")).cloned().unwrap_or_default()
    }

    /// The type of field `field` of `case` in the enum `key` names, its parameters replaced by `key`'s arguments
    /// (#1611): `Maybe<Maybe<int>>`, `some`, 0 is `Maybe<int>`.
    fn payload_type(&self, key: &str, case: &str, field: usize) -> Option<String> {
        let name = key.split('<').next().unwrap_or(key);
        let args = type_args(key);
        if name == "Maybe" {
            return (case == "some" && field == 0).then(|| args.first().cloned()).flatten();
        }
        let fields = self.members.get(&format!("payload:{name}.{case}"))?;
        let written = &fields.get(field)?.detail;
        let params: Vec<String> = self
            .members
            .get(&format!("params:{name}"))
            .map(|params| params.iter().map(|param| param.label.clone()).collect())
            .unwrap_or_default();
        Some(substitute(written, &params, &args))
    }

    /// Тип выражения, кончающегося перед `end` текущего текста: имя, вызов,
    /// цепочка через точку, строка, индекс. Сначала — символ проверки в этом
    /// месте, затем вывод по тексту (для только что набранного).
    fn infer(&self, analyzed: &str, text: &str, end: usize, depth: usize) -> Option<String> {
        if depth > 16 {
            return None;
        }
        let bytes = text.as_bytes();
        let mut end = end;
        while end > 0 && bytes[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
        if end == 0 {
            return None;
        }
        let scope = scope_offset(analyzed, text, end as u32);
        match bytes[end - 1] {
            b'"' | b'`' => Some("string".to_string()),
            b']' => {
                let open = matching_open(bytes, end - 1, b'[', b']')?;
                let collection = self.infer(analyzed, text, open, depth + 1)?;
                if let Some(element) = collection.strip_prefix('@') {
                    Some(element.to_string())
                } else if collection.starts_with('%') {
                    collection
                        .split_once(':')
                        .map(|(_, value)| value.to_string())
                } else {
                    None
                }
            }
            b')' => {
                let open = matching_open(bytes, end - 1, b'(', b')')?;
                let mut start = open;
                while start > 0 && is_ident(bytes[start - 1]) {
                    start -= 1;
                }
                if start == open {
                    return None;
                }
                let name = &text[start..open];
                if let Some(found) = self.symbol_type(analyzed, text, start as u32) {
                    return Some(found);
                }
                if start > 0 && bytes[start - 1] == b'.' {
                    let receiver = self.infer(analyzed, text, start - 1, depth + 1)?;
                    return self
                        .members_for(&receiver)
                        .into_iter()
                        .find(|member| {
                            member.label == name && member.kind == CompletionKind::Method
                        })
                        .and_then(|member| result_type(&member.detail))
                        .map(|result| instantiate(&receiver, result));
                }
                if name.starts_with(|ch: char| ch.is_ascii_uppercase()) {
                    return Some(name.to_string());
                }
                self.globals
                    .iter()
                    .find(|global| global.label == name && global.kind == CompletionKind::Function)
                    .and_then(|global| result_type(&global.detail))
            }
            byte if is_ident(byte) => {
                let mut start = end;
                while start > 0 && is_ident(bytes[start - 1]) {
                    start -= 1;
                }
                let name = &text[start..end];
                if text[..start].ends_with("::") {
                    return self
                        .selected(analyzed, text, start - 2, depth + 1)
                        .into_iter()
                        .find(|found| found.label == name)
                        .map(|found| found.detail);
                }
                if start > 0 && bytes[start - 1] == b'.' {
                    // `self.total.`: a field of the receiver's type (#225).
                    let receiver = self.infer(analyzed, text, start - 1, depth + 1)?;
                    return self
                        .members_for(&receiver)
                        .into_iter()
                        .find(|member| member.kind == CompletionKind::Field && member.label == name)
                        .map(|member| member.detail);
                }
                if name == "self" {
                    return self.scope_object(scope);
                }
                if let Some(found) = self.symbol_type(analyzed, text, start as u32) {
                    return Some(found);
                }
                let mut scopes: Vec<_> = self
                    .scopes
                    .iter()
                    .filter(|candidate| {
                        candidate.span.start <= scope && scope <= candidate.span.end
                    })
                    .collect();
                scopes.sort_by_key(|candidate| candidate.span.len());
                for candidate in &scopes {
                    if let Some((_, ty, _)) = candidate
                        .locals
                        .iter()
                        .rev()
                        .find(|(local, _, _)| local == name)
                    {
                        return Some(ty.clone());
                    }
                }
                // Names the last successful check did not see (#225): a
                // functional-block binding, a `let` typed since.
                if let Some(found) = self.binding_type(analyzed, text, start, name, depth) {
                    return Some(found);
                }
                if let Some(found) = self.declared_type(analyzed, text, start, name, depth) {
                    return Some(found);
                }
                let object = self.scope_object(scope)?;
                self.members
                    .get(&object)?
                    .iter()
                    .find(|member| member.kind == CompletionKind::Field && member.label == name)
                    .map(|member| member.detail.clone())
            }
            _ => None,
        }
    }

    /// The type of `name` bound by the nearest functional block before
    /// `before` — `xs.map() -> x {`, `m.filter() -> k, v {`,
    /// `xs.reduce(0) -> sum, x {` — from its receiver's type.
    fn binding_type(&self, analyzed: &str, text: &str, before: usize, name: &str, depth: usize) -> Option<String> {
        let head = &text[..before];
        let mut search = head.len();
        while let Some(arrow) = head[..search].rfind("->") {
            search = arrow;
            let Some(open) = head[arrow..].find('{').map(|at| arrow + at) else { continue };
            let bindings: Vec<&str> = head[arrow + 2..open].split(',').map(str::trim).collect();
            let Some(position) = bindings.iter().position(|binding| *binding == name) else { continue };
            let bytes = head.as_bytes();
            let mut close = arrow;
            while close > 0 && bytes[close - 1].is_ascii_whitespace() {
                close -= 1;
            }
            if close == 0 || bytes[close - 1] != b')' {
                return None;
            }
            let paren = matching_open(bytes, close - 1, b'(', b')')?;
            let mut call = paren;
            while call > 0 && is_ident(bytes[call - 1]) {
                call -= 1;
            }
            let operation = &head[call..paren];
            if call == 0 || bytes[call - 1] != b'.' {
                return None;
            }
            let receiver = self.infer(analyzed, text, call - 1, depth + 1)?;
            let mut types: Vec<String> = if let Some(element) = receiver.strip_prefix('@') {
                vec![element.to_string()]
            } else if let Some((key, value)) = receiver.strip_prefix('%').and_then(|map| map.split_once(':')) {
                vec![key.to_string(), value.to_string()]
            } else if receiver == "range" {
                vec!["int".to_string()]
            } else {
                return None;
            };
            if operation == "reduce" {
                let initial = self.infer(analyzed, text, close - 1, depth + 1)?;
                types.insert(0, initial);
            }
            return types.get(position).cloned();
        }
        None
    }

    /// The type of a `let name` declared before `before` in the current
    /// text: its written type, or the type of its value.
    fn declared_type(&self, analyzed: &str, text: &str, before: usize, name: &str, depth: usize) -> Option<String> {
        let head = &text[..before];
        let pattern = format!("let {name}");
        let mut search = head.len();
        while let Some(at) = head[..search].rfind(&pattern) {
            search = at;
            let rest = &head[at + pattern.len()..];
            if rest.starts_with(|ch: char| is_ident(ch as u8)) || (at > 0 && is_ident(head.as_bytes()[at - 1])) {
                continue;
            }
            let rest_start = at + pattern.len();
            let trimmed = rest.trim_start();
            if let Some(typed) = trimmed.strip_prefix("is ") {
                let ty = typed.split(" = ").next()?.trim();
                return (!ty.is_empty()).then(|| ty.to_string());
            }
            if trimmed.starts_with('=') {
                let semicolon = head[rest_start..].find(';')? + rest_start;
                return self.infer(analyzed, text, semicolon, depth + 1);
            }
        }
        None
    }

    /// Тип символа проверки в месте `offset` текущего текста (если оно перенеслось).
    fn symbol_type(&self, analyzed: &str, text: &str, offset: u32) -> Option<String> {
        self.edited_symbol(analyzed, text, offset)?.ty.clone()
    }

    /// Символ проверки в месте `offset` текущего текста. Перенос позиции
    /// неточен у самой правки (`out` вместо `obj` начинается там же), поэтому
    /// имя в этом месте должно совпасть в обоих текстах.
    fn edited_symbol(&self, analyzed: &str, text: &str, offset: u32) -> Option<&super::Symbol> {
        let at = map_offset(analyzed, text, offset)?;
        if name_at(analyzed, at as usize) != name_at(text, offset as usize) {
            return None;
        }
        self.symbols
            .iter()
            .filter(|symbol| symbol.span.start <= at && at < symbol.span.end)
            .min_by_key(|symbol| symbol.span.len())
    }

    /// Дополнения в `offset` текущего текста `text`; инспекция построена по `analyzed`.
    pub fn complete(&self, analyzed: &str, text: &str, offset: u32) -> Vec<Completion> {
        let prefix = &text[..(offset as usize).min(text.len())];
        let tokens = crate::syntax::lexer::lex(prefix).tokens;
        if let Some(open) = tokens.iter().rev().find(|token| token.kind == crate::syntax::token::TokenKind::LeftParen).map(|token| token.span.start as usize) {
            let tail = prefix[open + 1..].trim_start();
            if let Some(key_text) = keyed_tail(tail)
                && !crate::syntax::lexer::lex(key_text).tokens.iter().any(|token| token.kind == crate::syntax::token::TokenKind::Comma) {
                let name_token = tokens.iter().rev().find(|token| token.span.end as usize <= open);
                if let Some(name_token) = name_token
                    && name_token.kind == crate::syntax::token::TokenKind::Identifier {
                    let start = name_token.span.start as usize;
                    if start > 0 && text.as_bytes()[start - 1] == b'.'
                        && let Some(receiver) = self.infer(analyzed, text, start - 1, 0) {
                    let name = &text[start..name_token.span.end as usize];
                    return self.members_for(&receiver).into_iter().filter(|member| member.label == name)
                        .filter_map(|member| {
                            let detail = member.detail.strip_prefix("async ").unwrap_or(&member.detail).strip_prefix("(=> ")?;
                            let quoted = selector_text(detail).to_string();
                            if self.selector_shadowed(analyzed, text, offset, &quoted) { return None; }
                            Some(Completion { label: quoted.clone(), insert: quoted, detail: member.detail,
                                kind: CompletionKind::EnumMember, documentation: member.documentation, snippet: false })
                        }).collect();
                }
                }
            }
        }
        match Context::at(text, offset) {
            Context::Member { anchor, literal } => {
                if literal {
                    return builtin_members("string");
                }
                let name = &text[anchor.0 as usize..anchor.1 as usize];
                // Конец выражения получателя: после `)` вызова или после имени.
                let bytes = text.as_bytes();
                let mut dot = prefix_start(text, offset) as usize;
                while dot > 0 && bytes[dot - 1] == b' ' {
                    dot -= 1;
                }
                let separator = if text[..dot].ends_with("::") { 2 } else { 1 };
                let receiver_end = dot.saturating_sub(separator);
                if separator == 2 {
                    return self.selected(analyzed, text, receiver_end, 0);
                }
                if let Some(key) = self.infer(analyzed, text, receiver_end, 0) {
                    let found: Vec<_> = self.members_for(&key).into_iter().filter(|member| {
                        member.detail.split_once("(=> ").is_none_or(|(_, tail)| !self.selector_shadowed(analyzed, text, offset, selector_text(tail)))
                    }).collect();
                    if !found.is_empty() {
                        return found;
                    }
                }
                self.members
                    .get(&format!("namespace:{name}"))
                    .or_else(|| self.members.get(&format!("static:{name}")))
                    .cloned()
                    .unwrap_or_default()
            }
            Context::ImpliedCase { brace } => {
                let Some(key) = self.infer(analyzed, text, brace, 0) else { return Vec::new() };
                self.cases_of(&key)
            }
            Context::NestedCase { brace, path } => {
                let Some(mut key) = self.infer(analyzed, text, brace, 0) else { return Vec::new() };
                for (case, field) in &path {
                    let Some(next) = self.payload_type(&key, case, *field) else { return Vec::new() };
                    key = next;
                }
                self.cases_of(&key)
            }
            Context::Take { path } => self
                .members
                .get(&format!("module:{path}"))
                .cloned()
                .unwrap_or_default(),
            Context::Plain => {
                let at = scope_offset(analyzed, text, prefix_start(text, offset));
                // В начале аргумента вызова — сначала имена его параметров.
                let mut out = self.argument_names(analyzed, text, offset);
                let mut seen = std::collections::HashSet::new();
                // Ближайшая (самая узкая) область — первой: её имена перекрывают внешние.
                let mut scopes: Vec<_> = self
                    .scopes
                    .iter()
                    .filter(|scope| scope.span.start <= at && at <= scope.span.end)
                    .collect();
                scopes.sort_by_key(|scope| scope.span.len());
                for scope in &scopes {
                    for (name, ty, declared) in &scope.locals {
                        if *declared < at && seen.insert(name.clone()) {
                            out.push(Completion {
                                label: name.clone(),
                                kind: CompletionKind::Variable,
                                detail: ty.clone(),
                                documentation: String::new(),
                                insert: name.clone(),
                                snippet: false,
                            });
                        }
                    }
                }
                if let Some(key) = scopes.iter().find_map(|scope| scope.object.clone()) {
                    for member in self.members.get(&key).into_iter().flatten() {
                        if member.kind == CompletionKind::Field && seen.insert(member.label.clone())
                        {
                            out.push(member.clone());
                        }
                    }
                    out.push(keyword("self"));
                }
                for global in &self.globals {
                    if seen.insert(global.label.clone()) {
                        out.push(global.clone());
                    }
                }
                out.extend(keywords().into_iter().filter(|item| item.label != "self"));
                out
            }
        }
    }

    fn scope_object(&self, at: u32) -> Option<String> {
        self.scopes
            .iter()
            .filter(|scope| {
                scope.span.start <= at && at <= scope.span.end && scope.object.is_some()
            })
            .min_by_key(|scope| scope.span.len())
            .and_then(|scope| scope.object.clone())
    }

    /// Подсказка сигнатуры внутри `name(...)`: подпись, параметры и номер
    /// текущего параметра (в именованном вызове — по имени аргумента).
    pub fn signature(
        &self,
        analyzed: &str,
        text: &str,
        offset: u32,
    ) -> Option<(String, Vec<String>, usize)> {
        let site = self.call_site(analyzed, text, offset)?;
        let active = site.active();
        Some((site.label, site.params, active))
    }

    /// Имена ещё не названных параметров (`zip:`) в начале аргумента вызова,
    /// если вызов может быть именованным.
    pub fn argument_names(&self, analyzed: &str, text: &str, offset: u32) -> Vec<Completion> {
        self.call_site(analyzed, text, offset)
            .map(|site| site.argument_names())
            .unwrap_or_default()
    }

    /// Вызов `name(...)`, внутри которого стоит курсор: аргументы до курсора
    /// и подпись — первая из кандидатов, где есть все уже названные имена.
    fn call_site(&self, analyzed: &str, text: &str, offset: u32) -> Option<CallSite> {
        let bytes = text.as_bytes();
        let offset = (offset as usize).min(bytes.len());
        let mut depth = 0usize;
        let mut commas = Vec::new();
        use crate::syntax::{lexer, token::TokenKind};
        let tokens = lexer::lex(text.get(..offset)?).tokens;
        let mut open = None;
        // #1811: a completed backtick literal is one argument. Inside a substitution
        // the closing backtick is still ahead, so a nested call is visible normally.
        let mut literals = 0usize;
        for token in tokens.iter().rev() {
            match token.kind {
                TokenKind::InterpolationEnd => literals += 1,
                TokenKind::InterpolationStart if literals > 0 => literals -= 1,
                _ if literals > 0 => continue,
                TokenKind::InterpolationStart => return None,
                TokenKind::RightParen | TokenKind::RightBracket => depth += 1,
                TokenKind::LeftParen | TokenKind::LeftBracket if depth > 0 => depth -= 1,
                TokenKind::LeftParen => { open = Some(token.span.start as usize); break; }
                TokenKind::LeftBracket | TokenKind::LeftBrace | TokenKind::RightBrace | TokenKind::Semicolon => return None,
                TokenKind::Comma if depth == 0 => commas.push(token.span.start as usize),
                _ => {}
            }
        }
        let open = open?;
        let name_token = tokens.iter().rev().find(|token| token.span.end as usize <= open)?;
        if name_token.kind != TokenKind::Identifier { return None; }
        let start = name_token.span.start as usize;
        let name = &text[start..name_token.span.end as usize];
        let mut bounds = vec![open + 1];
        bounds.extend(commas.iter().rev().map(|comma| comma + 1));
        let before: Vec<Option<String>> = bounds
            .windows(2)
            .map(|pair| arg_name(&text[pair[0]..pair[1] - 1]).map(str::to_string))
            .collect();
        let current = text[*bounds.last().unwrap_or(&(open + 1))..offset].to_string();
        let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
        let declaration = matches!(
            text[line_start..start].trim(),
            "" | "async" | "hidden" | "hidden async" | "native" | "native async"
        );
        // Встроенные действия (строк, массивов, …) — только позиционные.
        let mut named = !declaration;
        let selected = self.signature_by_symbol(analyzed, text, start as u32);
        let mut candidates: Vec<String> = selected.clone().into_iter().collect();
        if start > 0 && bytes[start - 1] == b'.' {
            if let Some(receiver) = self.infer(analyzed, text, start - 1, 0) {
                named &= builtin_members(&receiver).is_empty();
                candidates.extend(
                    self.members_for(&receiver)
                        .into_iter()
                        .filter(|member| member.label == name)
                        .map(|member| match member.detail.strip_prefix("async ") {
                            Some(rest) => format!("async {name}{rest}"),
                            None => format!("{name}{}", member.detail),
                        }),
                );
            }
        } else if name.starts_with(|ch: char| ch.is_ascii_uppercase()) {
            if let Some(ctors) = self.members.get(&format!("ctor:{name}")) {
                let mut ctors: Vec<&Completion> = ctors.iter().collect();
                // Без имён — по числу аргументов: первая форма, где их хватает.
                ctors.sort_by_key(|ctor| parameters(&ctor.detail).len() <= before.len());
                candidates.extend(ctors.into_iter().map(|ctor| ctor.detail.clone()));
            }
        } else {
            candidates.extend(
                self.globals
                    .iter()
                    .filter(|global| {
                        global.label == name && global.kind == CompletionKind::Function
                    })
                    .map(|global| format!("{name}{}", global.detail)),
            );
        }
        if let Some(written) = keyed_tail(&text[open + 1..offset]) {
            let written_key = selector_text(written);
            let canonical = |key: &str| {
                let path = selector_path(key);
                let at = scope_offset(analyzed, text, offset as u32);
                let mut scopes: Vec<_> = self.scopes.iter().filter(|scope| scope.span.start <= at && at <= scope.span.end).collect();
                scopes.sort_by_key(|scope| scope.span.len());
                for scope in scopes {
                    if let Some(binding) = scope.selectors.get(&path) {
                        return canonical_selector(binding);
                    }
                    if scope.locals.iter().any(|(name, _, declared)| path.split('.').next() == Some(name.as_str()) && *declared < at) {
                        return "invalid local selector".to_string();
                    }
                }
                canonical_selector(self.selector_aliases.get(&path).map_or(key, String::as_str))
            };
            let key = canonical(written_key);
            if key == "invalid local selector" { return None; }
            let unchanged = map_offset(analyzed, text, (open + 1) as u32)
                .and_then(|at| analyzed.get(at as usize..))
                .and_then(keyed_tail)
                .is_some_and(|tail| canonical(selector_text(tail)) == key);
            if unchanged && selected.as_ref().is_some_and(|signature| signature.contains("(=> ")) {
                candidates.truncate(1);
            } else if !key.is_empty() {
                candidates.retain(|candidate| candidate.split_once("(=> ").is_some_and(|(_, tail)| canonical(selector_text(tail)) == key));
            } else { candidates.truncate(1); }
        } else { candidates.retain(|candidate| !candidate.contains("(=> ")); }
        let mut wanted: Vec<&str> = before.iter().flatten().map(String::as_str).collect();
        wanted.extend(arg_name(&current));
        let prefix = before.iter().take_while(|arg| arg.is_none()).count();
        let label = candidates
            .iter()
            .find(|label| {
                let params = parameters(label);
                (prefix == 0 || (prefix < params.len() && !params[0].starts_with(':')))
                    && wanted.iter().all(|name| params.iter().skip(prefix).any(|param| param_name(param) == Some(*name)))
            })
            .or_else(|| candidates.first())?
            .clone();
        let params = parameters(&label);
        Some(CallSite {
            label,
            params,
            before,
            current,
            named,
        })
    }

    fn signature_by_symbol(&self, analyzed: &str, text: &str, offset: u32) -> Option<String> {
        let symbol = self.edited_symbol(analyzed, text, offset)?;
        Some(
            symbol
                .hover
                .strip_prefix("```okkama\n")?
                .lines()
                .next()?
                .to_string(),
        )
    }
}

/// Параметры подписи `name(a is int, b is @int) is R`.
fn parameters(label: &str) -> Vec<String> {
    let Some(open) = label.find('(') else {
        return Vec::new();
    };
    use crate::syntax::{lexer, token::TokenKind};
    let tail = &label[open + 1..];
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut out = Vec::new();
    for token in lexer::lex(tail).tokens {
        match token.kind {
            TokenKind::LeftParen | TokenKind::Less => depth += 1,
            TokenKind::RightParen if depth == 0 => {
                let last = tail[start..token.span.start as usize].trim();
                if !last.is_empty() { out.push(last.to_string()); }
                break;
            }
            TokenKind::RightParen | TokenKind::Greater => depth = depth.saturating_sub(1),
            TokenKind::Comma if depth == 0 => {
                out.push(tail[start..token.span.start as usize].trim().to_string());
                start = token.span.end as usize;
            }
            _ => {}
        }
    }
    out
}

/// Вызов вокруг курсора: подпись и аргументы, набранные до него.
struct CallSite {
    label: String,
    params: Vec<String>,
    /// Имена аргументов перед текущим (`None` — позиционный).
    before: Vec<Option<String>>,
    /// Текущий аргумент от его начала до курсора.
    current: String,
    /// Вызов может быть именованным: не объявление и не встроенное действие.
    named: bool,
}

impl CallSite {
    /// Имена параметров, если подпись допускает именованный вызов (у
    /// action-значений имён нет, variadic-хвост принимает только позиционные).
    fn names(&self) -> Option<Vec<&str>> {
        if !self.named {
            return None;
        }
        self.params
            .iter()
            .filter(|param| !param.starts_with("=>"))
            .map(|param| {
                let (_, ty) = param.split_once(" is ")?;
                if ty.starts_with("...") {
                    return None;
                }
                param_name(param)
            })
            .collect()
    }

    /// Номер текущего параметра: по имени аргумента, а в именованном вызове
    /// без имени — первый ещё не названный (с набранным началом имени).
    fn active(&self) -> usize {
        let key = usize::from(self.params.first().is_some_and(|param| param.starts_with("=>")));
        if key != 0 && self.before.is_empty() { return 0; }
        key + self.active_argument()
    }

    fn active_argument(&self) -> usize {
        let key = usize::from(self.params.first().is_some_and(|param| param.starts_with("=>")));
        let before = &self.before[key.min(self.before.len())..];
        let position = before.len();
        let Some(names) = self.names() else {
            return position;
        };
        if let Some(name) = arg_name(&self.current) {
            return names
                .iter()
                .position(|param| *param == name)
                .unwrap_or(position);
        }
        if before.is_empty() {
            return position;
        }
        let prefix = before.iter().take_while(|arg| arg.is_none()).count();
        let typed = self.current.trim();
        let free = |param: &&str| !before.iter().flatten().any(|name| name == param);
        let remaining = names.iter().skip(prefix);
        remaining.clone().position(|param| free(param) && param.starts_with(typed))
            .or_else(|| remaining.clone().position(free))
            .map_or(position, |index| prefix + index)
    }

    /// Offer only parameters left unbound by both forms of argument.
    fn argument_names(&self) -> Vec<Completion> {
        let Some(names) = self.names() else {
            return Vec::new();
        };
        let key = usize::from(self.params.first().is_some_and(|param| param.starts_with("=>")));
        let before = &self.before[key.min(self.before.len())..];
        let prefix = before.iter().take_while(|arg| arg.is_none()).count();
        if !self.current.trim().bytes().all(is_ident)
            || before[prefix..].iter().any(Option::is_none)
            || (prefix > 0 && self.params.first().is_some_and(|p| p.starts_with(':')))
        {
            return Vec::new();
        }
        names
            .iter()
            .zip(self.params.iter().filter(|param| !param.starts_with("=>")))
            .skip(prefix)
            .filter(|(name, _)| !before.iter().flatten().any(|used| used == *name))
            .map(|(name, param)| Completion {
                label: format!("{name}:"),
                kind: CompletionKind::Argument,
                detail: param
                    .split_once(" is ")
                    .map_or(String::new(), |(_, ty)| ty.to_string()),
                documentation: String::new(),
                insert: format!("{name}: "),
                snippet: false,
            })
            .collect()
    }
}

/// Имя параметра в подписи: `zip is int` → `zip`, `:zip is int` → `zip`.
fn param_name(param: &str) -> Option<&str> {
    let (name, _) = param.split_once(" is ")?;
    let name = name.trim().trim_start_matches(':');
    (!name.is_empty() && name.bytes().all(is_ident)).then_some(name)
}

/// Имя именованного аргумента `zip: 12345` (без значения — тоже).
fn arg_name(arg: &str) -> Option<&str> {
    let arg = arg.trim_start();
    if let Some(short) = arg.strip_prefix(':') {
        let name = short.trim();
        return (!name.is_empty() && name.bytes().all(is_ident)).then_some(name);
    }
    let end = arg.bytes().take_while(|byte| is_ident(*byte)).count();
    let (name, rest) = arg.split_at(end);
    let first = name.bytes().next()?;
    let rest = rest.trim_start();
    (!first.is_ascii_digit() && rest.starts_with(':') && !rest.starts_with("::")).then_some(name)
}

fn keyword(word: &str) -> Completion {
    Completion {
        label: word.to_string(),
        kind: CompletionKind::Keyword,
        detail: String::new(),
        documentation: String::new(),
        insert: word.to_string(),
        snippet: false,
    }
}

/// Can a local be renamed to `name`: a lower-case identifier that is none of
/// the words the lexer reserves (the removed ones too: `with`, `isa`, …) nor a
/// keyword completion offers (#1008).
pub fn renamable_to(name: &str) -> bool {
    name.starts_with(|ch: char| ch.is_ascii_lowercase() || ch == '_')
        && name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        && crate::syntax::token::TokenKind::keyword(name).is_none()
        && !keywords().iter().any(|keyword| keyword.label == name)
}

pub fn keywords() -> Vec<Completion> {
    [
        "let", "if", "else", "match", "case", "for", "loop", "return", "confirm", "throw", "try",
        "catch", "defer", "await", "async", "spawn", "panic", "next", "last", "true", "false",
        "is", "object", "role", "enum", "has", "does", "import", "take", "module", "test",
        "native", "hidden", "destroy", "shows", "void", "as", "fake", "const", "self", "once",
    ]
    .iter()
    .map(|word| keyword(word))
    .collect()
}

fn method(label: &str, params: &[&str], result: &str, doc: &str) -> Completion {
    let snippet = if params.is_empty() {
        format!("{label}()")
    } else {
        let parts: Vec<String> = params
            .iter()
            .enumerate()
            .map(|(index, param)| {
                let name = param.split(" is ").next().unwrap_or(param);
                format!("${{{}:{name}}}", index + 1)
            })
            .collect();
        format!("{label}({})", parts.join(", "))
    };
    Completion {
        label: label.to_string(),
        kind: CompletionKind::Method,
        detail: format!("({}) is {result}", params.join(", ")),
        documentation: doc.to_string(),
        insert: snippet,
        snippet: true,
    }
}

fn functional(name: &str, bindings: &str, initial: bool, doc: &str) -> Completion {
    let insert = if initial {
        format!("{name}(${{1:initial}}) -> {bindings} {{\n\t$0\n}}")
    } else {
        format!("{name}() -> {bindings} {{\n\t$0\n}}")
    };
    // The detail shows the bindings' names, not their snippet placeholders (`${2:item}`).
    let names: Vec<&str> = bindings
        .split(", ")
        .map(|binding| binding.trim_start_matches("${").trim_end_matches('}').split(':').next_back().unwrap_or(binding))
        .collect();
    Completion {
        label: name.to_string(),
        kind: CompletionKind::Method,
        detail: format!(
            "{name}({}) -> {} {{ … }}",
            if initial { "initial" } else { "" },
            names.join(", ")
        ),
        documentation: doc.to_string(),
        insert,
        snippet: true,
    }
}

/// Встроенные действия значений (§6.6) по ключу типа (`string`, `@T`, `%K:V`, …).
pub fn builtin_members(key: &str) -> Vec<Completion> {
    let conversions = |out: &mut Vec<Completion>, targets: &[&str]| {
        for target in targets {
            out.push(method(target, &[], target, "explicit conversion"));
        }
    };
    let compare = |out: &mut Vec<Completion>| {
        for name in ["less", "less_or_equal", "greater", "greater_or_equal"] {
            out.push(method(name, &["other is Self"], "bool", ""));
        }
        out.push(method(
            "order",
            &["other is Self"],
            "Order",
            "three-way comparison",
        ));
    };
    let mut out = Vec::new();
    if key.starts_with('@') || key == "[]" {
        out.push(method("size", &[], "int", "number of elements"));
        out.push(method(
            "slice",
            &["from is int", "to is int"],
            key,
            "elements from..to (exclusive)",
        ));
        out.push(method("join", &["separator is string"], "string", ""));
        out.push(method("item", &["index is int"], "T", ""));
        out.push(method("first", &[], "T", ""));
        out.push(method("last", &[], "T", ""));
        out.push(method("cursor", &[], "Cursor<T>", ""));
        out.push(method(
            "ordering",
            &[],
            key,
            "elements sorted by compare.Comparing",
        ));
        out.push(method("contains", &["value is T"], "bool", "an element equal to value"));
        out.push(method("index_of", &["value is T"], "Maybe<int>", "the first equal element"));
        out.push(method("reversed", &[], key, "last element first"));
        out.push(method("take", &["count is int"], key, "at most count from the start"));
        out.push(method("drop", &["count is int"], key, "all but the first count"));
        out.push(method("replaced", &["index is int", "value is T"], key, "a copy with the element at index replaced"));
        out.push(method("removed_at", &["index is int"], key, "a copy without the element at index"));
        out.push(functional(
            "map",
            "${2:item}",
            false,
            "new array of the block's values",
        ));
        out.push(functional(
            "filter",
            "${2:item}",
            false,
            "elements for which the block is true",
        ));
        out.push(functional(
            "reduce",
            "${2:sum}, ${3:item}",
            true,
            "fold from initial",
        ));
        out.push(functional("any", "${2:item}", false, "true at the first item the block accepts"));
        out.push(functional("all", "${2:item}", false, "false at the first item the block rejects"));
        out.push(functional("find", "${2:item}", false, "Maybe of the first item the block accepts"));
    } else if key.starts_with('%') || key == "[:]" {
        out.push(method("size", &[], "int", ""));
        out.push(method("has", &["key is K"], "bool", ""));
        out.push(method("keys", &[], "@K", "keys in key order"));
        out.push(method("values", &[], "@V", "values in key order"));
        out.push(functional("map", "${2:key}, ${3:value}", false, ""));
        out.push(functional("filter", "${2:key}, ${3:value}", false, ""));
        out.push(functional(
            "reduce",
            "${2:sum}, ${3:key}, ${4:value}",
            true,
            "",
        ));
        out.push(functional("any", "${2:key}, ${3:value}", false, ""));
        out.push(functional("all", "${2:key}, ${3:value}", false, ""));
    } else if key == "string" {
        out.push(method("length", &[], "int", "characters"));
        out.push(method("empty", &[], "bool", ""));
        out.push(method("slice", &["from is int", "to is int"], "string", ""));
        out.push(method("split", &["separator is string"], "@string", ""));
        out.push(method(
            "replace",
            &["from is string", "to is string"],
            "string",
            "every occurrence",
        ));
        out.push(method(
            "replace_first",
            &["from is string", "to is string"],
            "string",
            "",
        ));
        out.push(method("trim", &[], "string", ""));
        out.push(method("trim_start", &[], "string", ""));
        out.push(method("trim_end", &[], "string", ""));
        out.push(method("contains", &["part is string"], "bool", ""));
        out.push(method("starts_with", &["part is string"], "bool", ""));
        out.push(method("ends_with", &["part is string"], "bool", ""));
        out.push(method("find", &["part is string"], "Maybe<int>", "code point index of the first occurrence"));
        out.push(method("find_last", &["part is string"], "Maybe<int>", "code point index of the last occurrence"));
        out.push(method("lower", &[], "string", "Unicode lower case"));
        out.push(method("upper", &[], "string", "Unicode upper case"));
        out.push(method("repeat", &["count is int"], "string", ""));
        out.push(method("characters", &[], "@char", "code points"));
        out.push(method(
            "chomp",
            &[],
            "string",
            "without one trailing LF or CRLF",
        ));
        out.push(method("less", &["other is string"], "bool", ""));
        out.push(method("less_or_equal", &["other is string"], "bool", ""));
        out.push(method("order", &["other is string"], "Order", ""));
        out.push(method("string", &[], "string", ""));
    } else if matches!(key, "int" | "byte") {
        compare(&mut out);
        conversions(&mut out, &["int", "byte", "float", "rat", "string"]);
        if key == "int" {
            out.push(method("abs", &[], "int", ""));
            out.push(method("sign", &[], "int", ""));
            out.push(method("pow", &["exponent is int"], "int", "exact; a negative exponent is an error"));
            out.push(method("char", &[], "char", "the code point as a char"));
            out.push(method("sqrt", &[], "float", ""));
            out.push(method("min", &["other is int"], "int", "the receiver when they are equal"));
            out.push(method("max", &["other is int"], "int", "the receiver when they are equal"));
            out.push(method("clamp", &["low is int", "high is int"], "int", "low above high is an error"));
        }
        for bits in ["bit_count", "leading_zeros", "trailing_zeros"] {
            out.push(method(bits, &[], "int", ""));
        }
        for bits in ["rotate_left", "rotate_right"] {
            out.push(method(bits, &["count is int"], key, ""));
        }
        out.push(method("reverse_bits", &[], key, "the bits in reverse order"));
        out.push(method("swap_bytes", &[], key, "the bytes in reverse order"));
    } else if key == "float" {
        compare(&mut out);
        conversions(&mut out, &["int", "byte", "float", "rat", "string"]);
        out.push(method("abs", &[], "float", ""));
        out.push(method("sign", &[], "int", ""));
        out.push(method("pow", &["exponent is float"], "float", ""));
        out.push(method("sqrt", &[], "float", ""));
        for name in ["floor", "ceil", "round", "trunc", "exp", "ln", "log2", "log10", "sin", "cos", "tan"] {
            out.push(method(name, &[], "float", "a result that is not finite is an error"));
        }
        out.push(method("atan2", &["y is float"], "float", "the angle of the point (x, y)"));
        out.push(method("finite", &[], "bool", ""));
        out.push(method("nan", &[], "bool", ""));
        out.push(method("min", &["other is float"], "float", "the receiver when they are equal"));
        out.push(method("max", &["other is float"], "float", "the receiver when they are equal"));
        out.push(method("clamp", &["low is float", "high is float"], "float", "low above high is an error"));
    } else if key == "rat" {
        compare(&mut out);
        conversions(&mut out, &["int", "byte", "float", "rat", "string"]);
        out.push(method("abs", &[], "rat", ""));
        out.push(method("sign", &[], "int", ""));
        out.push(method("numerator", &[], "int", ""));
        out.push(method("denominator", &[], "int", ""));
        out.push(method("pow", &["exponent is int"], "rat", ""));
    } else if key == "bool" {
        out.push(method("string", &[], "string", "\"true\" or \"false\""));
    } else if key == "char" {
        out.push(method("order", &["other is char"], "Order", ""));
        out.push(method("code", &[], "int", "the code point"));
        out.push(method("string", &[], "string", ""));
    } else if key.starts_with("Future<") {
        out.push(method("cancel", &[], key, "cooperative cancellation"));
        out.push(method("done", &[], "bool", ""));
        out.push(method("cancelled", &[], "bool", ""));
    } else if key == "range" {
        out.push(functional("map", "${2:item}", false, ""));
        out.push(functional("filter", "${2:item}", false, ""));
        out.push(functional("reduce", "${2:sum}, ${3:item}", true, ""));
        out.push(functional("any", "${2:item}", false, ""));
        out.push(functional("all", "${2:item}", false, ""));
        out.push(functional("find", "${2:item}", false, ""));
    }
    out
}
