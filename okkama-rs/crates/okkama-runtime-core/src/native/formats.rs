//! Data format natives Sparrow routes here (`host/native_origin.rs`):
//! `runtime/io_decorators`, `runtime/pem`, `runtime/template`
//! (`runtime/csv_state` became Okkama in #13; `runtime/testing` is Sparrow's own)
//! (`runtime/ini` переписан на Okkama, #13). Смещения и длины — в символах (code points), тексты отказов
//! — как у Perl-provider. Строки Rust всегда скалярны, поэтому проверки
//! одиночных суррогатов здесь не срабатывают никогда.
use super::Error;
use super::support::{
    byte_array, bytes, failure, handle, int, int_value, new_handle, string, string_array, text,
};
use crate::{IntValue, Value, abi::Native, codec};
use std::cell::RefCell;

fn operation(native: Native) -> &'static str {
    native.name()
}

// ---- runtime/io_decorators ----

#[derive(Debug)]
struct Counter(RefCell<IntValue>);

// ---- runtime/pem ----

/// `[A-Z0-9]+([ -][A-Z0-9]+)*`; the offset is in characters.
fn kind_fault(kind: &str) -> i64 {
    let mut separated = true;
    for (offset, symbol) in kind.chars().enumerate() {
        let separator = symbol == ' ' || symbol == '-';
        if separator && separated || !separator && !(symbol.is_ascii_uppercase() || symbol.is_ascii_digit()) {
            return offset as i64;
        }
        separated = separator;
    }
    match (kind.is_empty(), separated) {
        (true, _) => 0,
        (false, true) => kind.len() as i64 - 1,
        (false, false) => -1,
    }
}

struct PemBlock<'a> {
    kind: &'a str,
    base64: String,
    source: &'a str,
}

/// The lines of `origin` with the byte each begins at; a lone CR is a fault.
fn pem_lines(origin: &str) -> Result<Vec<(usize, &str)>, usize> {
    let mut lines = Vec::new();
    let mut start = 0;
    for line in origin.split_inclusive('\n') {
        let text = line.strip_suffix('\n').map_or(line, |text| text.strip_suffix('\r').unwrap_or(text));
        if let Some(at) = text.find('\r') {
            return Err(start + at);
        }
        lines.push((start, text));
        start += line.len();
    }
    Ok(lines)
}

/// The blocks of `origin`, or the byte of the first fault.
fn pem_parsed(origin: &str) -> Result<Vec<PemBlock<'_>>, usize> {
    let lines = pem_lines(origin)?;
    let mut lines = lines.iter().copied().peekable();
    let mut blocks = Vec::new();
    while let Some((block, header)) = lines.next() {
        if header.is_empty() {
            continue;
        }
        let kind = header.strip_prefix("-----BEGIN ").and_then(|rest| rest.strip_suffix("-----"));
        let kind = kind.filter(|kind| kind_fault(kind) == -1).ok_or(block)?;
        let mut body = String::new();
        // Where each line of the body begins, in `body` and in `origin`.
        let mut starts = Vec::new();
        loop {
            let (start, line) = lines.next().ok_or(origin.len())?;
            if let Some(end) = line.strip_prefix("-----END ").and_then(|rest| rest.strip_suffix("-----")) {
                if end != kind {
                    return Err(start + 9);
                }
                break;
            }
            if line.is_empty() || line.starts_with("-----BEGIN ") {
                return Err(start);
            }
            if let Some((at, _)) = line.char_indices().nth(64) {
                return Err(start + at);
            }
            starts.push((body.len(), start));
            body.push_str(line);
        }
        // Only the last line may be short.
        let fault = codec::BASE64.fault(&body, true);
        for pair in starts.windows(2) {
            let length = pair[1].0 - pair[0].0;
            if body[pair[0].0..pair[1].0].chars().count() != 64 {
                return Err(pair[0].1 + length);
            }
        }
        if fault != -1 {
            // The fault counts characters; before it the body is ASCII, so they are bytes.
            let fault = fault as usize;
            let (at, start) = starts.iter().rev().find(|(at, _)| *at <= fault).expect("a fault is in a line");
            return Err(start + fault - at);
        }
        let end = lines.peek().map_or(origin.len(), |(next, _)| *next);
        blocks.push(PemBlock { kind, base64: body, source: &origin[block..end] });
    }
    Ok(blocks)
}

/// The label and Base64 of every block, or the offset of the first error; `x509` reads its texts with it.
#[cfg(feature = "host")]
pub(super) fn pem_blocks(origin: &str) -> Result<Vec<(String, String)>, i64> {
    let blocks = pem_parsed(origin).map_err(|byte| characters(origin, byte))?;
    Ok(blocks.into_iter().map(|block| (block.kind.to_owned(), block.base64)).collect())
}

fn characters(text: &str, bytes: usize) -> i64 {
    text[..bytes].chars().count() as i64
}

fn pem_block(native: Native, origin: &str) -> Result<PemBlock<'_>, Error> {
    match pem_parsed(origin).map(|mut blocks| (blocks.len(), blocks.pop())) {
        Ok((1, Some(block))) => Ok(block),
        _ => Err(failure("core.pem", "invalid_data", native, "the text is not one PEM block")),
    }
}

pub fn execute(native: Native, args: &[Value]) -> Result<Value, Error> {
    let name = operation(native);
    match name {
        // ---- io_decorators ----
        "limited_reading_state_create" => {
            let limit = int(&args[0])?;
            if limit.is_negative() {
                return Err(failure(
                    "core.io_decorators",
                    "invalid_state",
                    native,
                    "Limited reading state requires a non-negative limit",
                ));
            }
            Ok(new_handle(Counter(RefCell::new(limit.clone()))))
        }
        "limited_reading_state_remaining" | "chained_reading_state_position" => {
            Ok(Value::Int(handle::<Counter>(&args[0])?.0.borrow().clone()))
        }
        "limited_reading_state_consume" => {
            let counter = handle::<Counter>(&args[0])?;
            let amount = int(&args[1])?;
            let current = counter.0.borrow().clone();
            if amount.is_negative() || crate::integer::compare(amount, &current).is_gt() {
                return Err(failure(
                    "core.io_decorators",
                    "invalid_state",
                    native,
                    "Limited reading consumption exceeds remaining bytes",
                ));
            }
            let next = crate::integer::subtract(&current, amount);
            *counter.0.borrow_mut() = next.clone();
            Ok(Value::Int(next))
        }
        "chained_reading_state_create" => {
            Ok(new_handle(Counter(RefCell::new(IntValue::from_i64(0)))))
        }
        "chained_reading_state_advance" => {
            let counter = handle::<Counter>(&args[0])?;
            let next = crate::integer::add(&counter.0.borrow(), &IntValue::from_i64(1));
            *counter.0.borrow_mut() = next.clone();
            Ok(Value::Int(next))
        }
        // ---- pem ----
        "pem_kind_invalid_offset" => Ok(int_value(kind_fault(string(&args[0])?))),
        "pem_text" => {
            let kind = string(&args[0])?;
            if kind_fault(kind) != -1 {
                return Err(failure("core.pem", "invalid_data", native, "the text is not a PEM label"));
            }
            let base64 = codec::BASE64.text(&bytes(&args[1])?, true);
            let mut out = String::with_capacity(base64.len() + base64.len() / 64 + 2 * kind.len() + 40);
            out.extend(["-----BEGIN ", kind, "-----\n"]);
            for line in base64.as_bytes().chunks(64) {
                out.push_str(std::str::from_utf8(line).expect("Base64 is ASCII"));
                out.push('\n');
            }
            out.extend(["-----END ", kind, "-----\n"]);
            Ok(text(out))
        }
        "pem_block_sources" => match pem_parsed(string(&args[0])?) {
            Ok(blocks) => Ok(string_array(blocks.into_iter().map(|block| block.source.to_owned()))),
            Err(_) => Err(failure("core.pem", "invalid_data", native, "invalid PEM input")),
        },
        "pem_invalid_offset" => {
            let origin = string(&args[0])?;
            Ok(int_value(pem_parsed(origin).err().map_or(-1, |byte| characters(origin, byte))))
        }
        "pem_kind" => Ok(text(pem_block(native, string(&args[0])?)?.kind)),
        "pem_data" => {
            let block = pem_block(native, string(&args[0])?)?;
            Ok(byte_array(codec::BASE64.bytes(&block.base64, true).expect("a read block is Base64")))
        }
        // ---- template ----
        "template_output_size" => {
            let maximum = int(&args[1])?;
            if maximum.is_negative() {
                return Err(failure(
                    "core.template",
                    "invalid_input",
                    native,
                    "negative template byte budget",
                ));
            }
            let value = string(&args[0])?;
            let limit = maximum.to_i64().unwrap_or(i64::MAX);
            if value.chars().count() as i64 > limit {
                return Ok(int_value(-1));
            }
            let size = value.len() as i64;
            Ok(int_value(if size > limit { -1 } else { size }))
        }
        _ => Err(Error::Unsupported(format!(
            "native provider is not implemented: {}",
            native.symbol()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::{characters, kind_fault, pem_parsed};

    #[test]
    fn a_label_is_words_with_one_separator_between() {
        for (kind, offset) in
            [("A", -1), ("RSA PRIVATE-KEY 2", -1), ("", 0), (" A", 0), ("A ", 1), ("A--B", 2), ("Ab", 1), ("AÉ", 1), ("A-", 1)]
        {
            assert_eq!(kind_fault(kind), offset, "{kind:?}");
        }
    }

    #[test]
    fn blocks_keep_their_text_and_body() {
        let line = "QUJD".repeat(16);
        let text = format!("\n-----BEGIN A-----\r\n{line}\r\nQQ==\r\n-----END A-----\r\n\n-----BEGIN B C-----\n-----END B C-----");
        let blocks = pem_parsed(&text).unwrap();
        let seen: Vec<_> = blocks.iter().map(|block| (block.kind, block.base64.clone())).collect();
        assert_eq!(seen, [("A", format!("{line}QQ==")), ("B C", String::new())]);
        assert!(blocks[0].source.starts_with("-----BEGIN A") && blocks[0].source.ends_with("END A-----\r\n"));
        assert_eq!(blocks[1].source, "-----BEGIN B C-----\n-----END B C-----");
        assert_eq!(pem_parsed("\n\n").unwrap().len(), 0);
    }

    #[test]
    fn the_first_fault_is_named_in_characters() {
        let line = "QUJD".repeat(16);
        let block = |body: &str| format!("-----BEGIN A-----\n{body}\n-----END A-----\n");
        for (text, offset) in [
            ("é".to_owned(), 0),
            ("-----BEGIN a-----\n".into(), 0),
            ("-----BEGIN A-----\n".into(), 18),
            ("-----BEGIN A-----\nQQ==\n".into(), 23),
            ("-----BEGIN A-----\n-----END B-----\n".into(), 27),
            ("-----BEGIN A-----\rQQ==".into(), 17),
            (block("QQ=\r="), 21),
            (block("QQ==\n"), 23),
            (block("Q-=="), 19),
            (block("QUÉD"), 20),
            (block("QUJ"), 21),
            (block("QR=="), 19),
            (block(&format!("{line}Q")), 82),
            (block(&format!("{line}\nQUJ")), 86),
            (block(&format!("{line}\nQ*JD")), 84),
            (block("QUJD\nQUJD"), 22),
            (block("QQ==") + "é", 39),
        ] {
            let fault = pem_parsed(&text).map(|blocks| blocks.len()).map_err(|byte| characters(&text, byte));
            assert_eq!(fault, Err(offset), "{text:?}");
        }
    }
}
