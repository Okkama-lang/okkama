//! A small extension on the packaged SDK: scalars, text, bytes, collections, big integers,
//! a failure, and a shared state used by a blocking job.
use okkama_ext::{BigInt, Failure, Shared, extension, native, state};
use std::collections::BTreeMap;

#[native]
fn add(a: i64, b: i64) -> i64 { a.wrapping_add(b) }

#[native]
fn greeting(name: &str) -> Result<String, Failure> {
    if name.is_empty() {
        return Err(Failure::new("empty_name", "a greeting needs a name"));
    }
    Ok(format!("Hello, {name}!"))
}

#[native]
fn square(value: BigInt) -> BigInt { &value * &value }

#[native]
fn reversed(bytes: &[u8]) -> Vec<u8> { bytes.iter().rev().copied().collect() }

#[native]
fn counts(words: Vec<String>) -> BTreeMap<String, i64> {
    let mut counts = BTreeMap::new();
    for word in words { *counts.entry(word).or_insert(0) += 1; }
    counts
}

#[native]
fn initial(text: &str) -> Option<char> { text.chars().next() }

#[state(shared)]
struct Text(String);

#[native]
fn text(value: &str) -> Text { Text(value.to_owned()) }

#[native(blocking)]
fn shout(text: Shared<Text>) -> String { text.0.to_uppercase() }

#[native(release)]
fn release(text: Shared<Text>) { drop(text); }

extension!("greet/native", [add, greeting, square, reversed, counts, initial, text, shout, release],
    states: [Text]);
