//! #1233: `builder.range` checks the whole array before it builds a single element. Past the length limit of an
//! array (the builder's length and the range together) it fails as `builder.finish` would; under a memory budget
//! its bytes — the buffer's real growth and every big integer — are measured first, so a range past the budget
//! stops the run with nothing built. Both routes into the shared helper (machine code and `plain`) are covered
//! here; the interpreter's agreement with the JIT is in `interp_tests`.
//!
//! Every huge range is checked without running first (`RangeSize`, no allocation), and run only after the check
//! held: a regression fails an assertion, never builds billions of elements.
use super::*;
use crate::budget::{Limits, MemoryScope};
use crate::ops::RangeSize;
use crate::program::Loaded;
use crate::runtime::Runtime;
use crate::{heap, word};
use num_bigint::BigInt;

const LIMIT_TEXT: &str = "array: the result would pass the 4294967295 elements an array can hold";
const SMALL_MAX: i64 = word::SMALL_MAX;

fn runtime(source: &str, plain: bool) -> Box<Runtime> {
    let program = okkama_sparrow::assemble(source).unwrap();
    program.verify().unwrap();
    let mut runtime = Box::new(Runtime::new(Loaded::new(program)).unwrap());
    runtime.jit.plain = Chosen { all: plain, ..Chosen::default() };
    runtime
}

/// `main()`: a builder with `pushed` sevens, then the range `start..end` (`..=` when `inclusive`), finished; the
/// array's length.
fn range_program(pushed: usize, start: &str, end: &str, inclusive: bool) -> String {
    let mut code = vec!["builder.new r0".to_string(), "const r1, int 7".into()];
    code.extend(std::iter::repeat_n("builder.push r0, r0, r1".to_string(), pushed));
    code.extend([
        format!("const r2, int {start}"),
        format!("const r3, int {end}"),
        format!("builder.range r0, r0, r2, r3, {inclusive}"),
        "builder.finish r4, r0".into(),
        "arr.len r5, r4".into(),
        "ret r5".into(),
    ]);
    let body: String = code.iter().enumerate().map(|(pc, line)| format!(" {pc}: {line}\n")).collect();
    format!(
        "sparrow 20\nmodule \"range-1233\" \"1.0.0\"\ntype t0 int\ntype t1 builder t0\ntype t2 array t0\n\
         function f0 \"main\" {{\n registers [t1, t0, t0, t0, t2, t0]\n params []\n result t0\n{body}}}\n"
    )
}

fn size(runtime: &mut Runtime, start: &str, end: &str, inclusive: bool) -> Option<RangeSize> {
    let (start, end) = (runtime.heap.big(start.parse().unwrap()), runtime.heap.big(end.parse().unwrap()));
    RangeSize::of(runtime, start, end, inclusive)
}

#[test]
fn a_range_is_sized_before_it_is_built() {
    let mut rt = runtime(&range_program(0, "0", "1", false), false);
    let builder = rt.heap.allocate_builder(word::Repr::Int, 0);
    // Inline endpoints: every element inline, the count exact up to 2^63.
    let all = size(&mut rt, &word::SMALL_MIN.to_string(), &SMALL_MAX.to_string(), true).unwrap();
    assert_eq!((all.count, all.big, all.first.is_none()), (1 << 63, 0, true));
    assert_eq!(size(&mut rt, "5", "5", false).unwrap().count, 0);
    assert_eq!(size(&mut rt, "5", "5", true).unwrap().count, 1);
    assert!(size(&mut rt, "6", "5", true).is_none(), "the start past the end fails the range");
    // The fuzz input's range: the end past the inline integers; two big elements (2^62 and 2^62 + 1).
    let crossed = size(&mut rt, "0", "4611686018427387906", false).unwrap();
    assert_eq!((crossed.count, crossed.big), (4611686018427387906, 2));
    assert!(crossed.fits(&rt, builder).is_none(), "past the length limit");
    // Negative big integers into the inline ones, and big integers far from both.
    let negative = size(&mut rt, "-4611686018427387906", "-4611686018427387902", true).unwrap();
    assert_eq!((negative.count, negative.big), (5, 2));
    let far = size(&mut rt, "1000000000000000000000000000000", "1000000000000000000000000000005", false).unwrap();
    assert_eq!((far.count, far.big), (5, 5));
    assert!(far.big_bytes >= 16 + 100 / 8, "a cell and the digits of 10^30: {}", far.big_bytes);
    assert_eq!(far.fits(&rt, builder), Some(5));
    // Counts past a u64 saturate, and so do their bytes: no overflow, no fit.
    let wide = size(&mut rt, "-1000000000000000000000000000000", "1000000000000000000000000000000", true).unwrap();
    assert_eq!((wide.count, wide.big), (u64::MAX, u64::MAX));
    assert_eq!(wide.bytes(&rt, builder), u64::MAX);
    assert!(wide.fits(&rt, builder).is_none());
}

/// The length limit counts what the builder already holds: three pushed and seven more make ten.
#[test]
fn a_range_past_the_length_limit_fails_before_it_is_built() {
    crate::on_vm_thread(|| {
        let limit = |n: usize| heap::MAX_LENGTH.with(|max| max.set(n));
        let edge = |offset: i64| (BigInt::from(SMALL_MAX) + offset).to_string();
        for plain in [false, true] {
            limit(10);
            for (start, end, inclusive) in [("0", "7".to_string(), false), ("0", "6".to_string(), true)] {
                let mut rt = runtime(&range_program(3, start, &end, inclusive), plain);
                let length = rt.run_function_with(0, &[], 1 << 24).unwrap();
                assert_eq!(word::small_value(length), Some(10), "{start}..{end} plain={plain}");
            }
            // Across the inline integers into big ones: seven fit, eight do not.
            let (low, high) = (edge(-2), edge(4));
            let mut rt = runtime(&range_program(3, &low, &high, true), plain);
            assert_eq!(word::small_value(rt.run_function_with(0, &[], 1 << 24).unwrap()), Some(10));
            let mut rt = runtime(&range_program(3, &low, &edge(5), true), plain);
            let error = rt.run_function_with(0, &[], 1 << 24).unwrap_err();
            assert!(error.0.contains(LIMIT_TEXT) && !rt.poisoned, "plain={plain}: {}", error.0);
            let mut rt = runtime(&range_program(3, "0", "8", false), plain);
            let error = rt.run_function_with(0, &[], 1 << 24).unwrap_err();
            assert!(error.0.contains(LIMIT_TEXT) && !rt.poisoned, "plain={plain}: {}", error.0);
            // Far past the limit, nothing is built (8 MB if it were): before the huge range below, so that a range
            // built before its check fails here, bounded.
            let mut rt = runtime(&range_program(3, "0", "1000000", false), plain);
            let error = rt.run_function_with(0, &[], 1 << 24).unwrap_err();
            assert!(error.0.contains(LIMIT_TEXT) && !rt.poisoned, "plain={plain}: {}", error.0);
            assert!(rt.heap.held_bytes() < 1 << 20, "a million built: {} bytes", rt.heap.held_bytes());
            // At the real limit, the fuzz input's range — checked not to fit before it runs.
            limit(u32::MAX as usize);
            let mut rt = runtime(&range_program(0, "0", "4611686018427387906", false), plain);
            let builder = rt.heap.allocate_builder(word::Repr::Int, 0);
            assert!(size(&mut rt, "0", "4611686018427387906", false).unwrap().fits(&rt, builder).is_none());
            let error = rt.run_function_with(0, &[], 1 << 24).unwrap_err();
            assert!(error.0.contains(LIMIT_TEXT) && !rt.poisoned, "plain={plain}: {}", error.0);
            assert!(rt.heap.held_bytes() < 1 << 20, "nothing built: {} bytes", rt.heap.held_bytes());
        }
        Ok(())
    })
    .unwrap();
}

/// Under a memory budget a range that would cross it stops the run before it is built: what the heap holds
/// afterwards stays below the budget. One that fits runs as before.
#[test]
fn a_range_past_the_memory_budget_stops_before_it_is_built() {
    crate::on_vm_thread(|| {
        let budget = 1usize << 20;
        let big = (BigInt::from(SMALL_MAX) + 1i64).to_string();
        let big_end = (BigInt::from(SMALL_MAX) + 20_001i64).to_string();
        for plain in [false, true] {
            // 1000 inline integers and four big ones fit.
            for (start, end) in [("0", "1000".to_string()), (big.as_str(), (BigInt::from(SMALL_MAX) + 5i64).to_string())] {
                let mut rt = runtime(&range_program(0, start, &end, false), plain);
                rt.limits = Limits { memory: Some(budget as u64), memory_scope: MemoryScope::Runtime, ..Limits::default() };
                assert!(rt.run_function_with(0, &[], 1 << 24).is_ok(), "{start}..{end} plain={plain}");
            }
            // A million inline integers (8 MB of buffer); 20 000 big ones (a 160 KB buffer, but a cell and a box
            // each: over 1 MiB together).
            for (start, end) in [("0", "1000000".to_string()), (big.as_str(), big_end.clone())] {
                let mut rt = runtime(&range_program(0, start, &end, false), plain);
                rt.limits = Limits { memory: Some(budget as u64), memory_scope: MemoryScope::Runtime, ..Limits::default() };
                let error = rt.run_function_with(0, &[], 1 << 24).unwrap_err();
                assert!(error.0.contains("Execution budget exhausted: memory"), "{start}..{end} plain={plain}: {}", error.0);
                assert!(rt.heap.held_bytes() < budget, "{start}..{end} plain={plain}: built {} bytes", rt.heap.held_bytes());
            }
        }
        Ok(())
    })
    .unwrap();
}
