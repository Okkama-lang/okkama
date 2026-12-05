//! The two `@byte` copies an async export makes on the VM thread (#1300, #1334), with no other work: `take` copies
//! its argument into the job in `prepare` and returns its length; `give` fills a vector on the blocking pool, which
//! `complete` copies into an Okkama array. tools/sdk/copy-cost/run.py times the two callbacks.
use okkama_ext::{extension, native};

#[native(blocking)]
fn take(value: &[u8]) -> i64 { value.len() as i64 }

#[native(blocking)]
fn give(size: i64) -> Vec<u8> { vec![7; usize::try_from(size).unwrap_or(0)] }

extension!("copy_cost", [take, give], states: []);
