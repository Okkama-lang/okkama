//! Messages of the Debug Adapter Protocol: `Content-Length: N`, an empty line and N bytes of JSON.

use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};

/// No client sends this much: a length above it, or headers above theirs, are not the protocol.
const LARGEST: u64 = 16 << 20;
const HEADERS: u64 = 4 << 10;

/// The next message, `None` when the client has closed its end between two. After an error nobody knows where the next begins.
pub fn read(input: &mut impl BufRead) -> Result<Option<Value>, String> {
    let mut length = None;
    let mut headers = input.by_ref().take(HEADERS);
    for first in std::iter::once(true).chain(std::iter::repeat(false)) {
        let mut line = Vec::new();
        headers.read_until(b'\n', &mut line).map_err(|error| error.to_string())?;
        if first && line.is_empty() {
            return Ok(None);
        }
        let line = line.strip_suffix(b"\n").ok_or("a message without the end of its headers")?;
        let line = String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned();
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').ok_or_else(|| format!("{line:?} is not a header"))?;
        if name.trim().eq_ignore_ascii_case("content-length") {
            length = Some(value.trim().parse().map_err(|_| format!("{value:?} is not a length"))?);
        }
    }
    let length: u64 = length.ok_or("a message without Content-Length")?;
    if length > LARGEST {
        return Err(format!("a message of {length} bytes, and {LARGEST} is the most"));
    }
    let mut body = Vec::new();
    input.take(length).read_to_end(&mut body).map_err(|error| error.to_string())?;
    if body.len() as u64 != length {
        return Err("the input ended inside a message".to_string());
    }
    serde_json::from_slice(&body).map(Some).map_err(|error| format!("a message that is not JSON: {error}"))
}

/// What a client asks for.
#[derive(Debug)]
pub struct Request {
    seq: i64,
    pub command: String,
    pub arguments: Value,
}

impl Request {
    /// `None`: the message is no request.
    pub fn of(mut message: Value) -> Option<Self> {
        if message["type"] != "request" {
            return None;
        }
        Some(Self { seq: message["seq"].as_i64()?, command: message["command"].as_str()?.to_string(), arguments: message["arguments"].take() })
    }

    /// The request again, for another adapter.
    pub fn message(&self) -> Value {
        json!({ "seq": self.seq, "type": "request", "command": self.command, "arguments": self.arguments })
    }
}

/// `body` with its header.
pub fn framed(body: &Value) -> Vec<u8> {
    let body = body.to_string();
    format!("Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
}

/// The client's end. What it does not take is lost: a client that is gone closes its requests too.
pub struct Client {
    output: Option<Box<dyn Write + Send>>,
    sent: i64,
}

impl Client {
    pub fn new(output: impl Write + Send + 'static) -> Self {
        Self { output: Some(Box::new(output)), sent: 0 }
    }

    /// What a program that runs without a debugger says goes nowhere.
    pub fn nobody() -> Self {
        Self { output: None, sent: 0 }
    }

    pub fn is_there(&self) -> bool {
        self.output.is_some()
    }

    pub fn event(&mut self, name: &str, body: Value) {
        self.send(json!({ "type": "event", "event": name, "body": body }));
    }

    pub fn answer(&mut self, request: &Request, body: Value) {
        self.send(json!({ "type": "response", "request_seq": request.seq, "success": true, "command": request.command, "body": body }));
    }

    pub fn refuse(&mut self, request: &Request, why: &str) {
        self.send(json!({
            "type": "response", "request_seq": request.seq, "success": false, "command": request.command, "message": why,
            "body": { "error": { "id": 1, "format": why, "showUser": true } },
        }));
    }

    /// A message, as the next of this connection.
    pub fn send(&mut self, mut message: Value) {
        self.sent += 1;
        message["seq"] = self.sent.into();
        if let Some(output) = &mut self.output {
            let _ = output.write_all(&framed(&message));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(mut input: &[u8]) -> Result<Vec<Value>, String> {
        let mut found = Vec::new();
        while let Some(message) = read(&mut input)? {
            found.push(message);
        }
        Ok(found)
    }

    #[test]
    fn messages_follow_one_another() {
        let input = b"Content-Length: 2\r\n\r\n{}content-length:3\r\nContent-Type: x\r\n\r\n[1]";
        assert_eq!(all(input), Ok(vec![json!({}), json!([1])]));
        assert_eq!(all(b""), Ok(vec![]));
    }

    #[test]
    fn what_is_not_a_message_is_an_error() {
        let long = [b"X: ".to_vec(), vec![b'a'; 1 << 20]].concat();
        let inputs: [&[u8]; 9] = [
            b"Content-Length: 5\r\n\r\n{}", b"Content-Length: 2\r\n", b"Content-Length: -1\r\n\r\n", b"Content-Length: 99999999999\r\n\r\n",
            b"\r\n{}", b"hello\r\n\r\n", b"Content-Length: 2\r\n\r\n{]", b"Content-Length: 1e3\r\n\r\n{}", &long,
        ];
        for input in inputs {
            assert!(all(input).is_err(), "{:?}", String::from_utf8_lossy(&input[..input.len().min(40)]));
        }
    }
}
