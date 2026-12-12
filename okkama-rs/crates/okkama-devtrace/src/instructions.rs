//! #1404: native process counters, never estimates from elapsed time. The process includes all threads;
//! attribution requires SPARROW_CORE_COMPILE_THREADS=0 and no application workers.

use std::sync::OnceLock;

static READER: OnceLock<fn() -> Option<u64>> = OnceLock::new();

/// A platform host may install its safe counter reader before instrumented work starts.
pub fn set_reader(reader: fn() -> Option<u64>) {
    let _ = READER.set(reader);
}

/// None means unsupported, denied or unavailable. Never report an unavailable counter as zero work.
pub fn retired() -> Option<u64> {
    READER.get().and_then(|read| read())
}

/// A boundary's absolute process count (the first includes devtrace gate initialization).
pub fn mark(name: &str) {
    static GATE: crate::Gate = crate::Gate::new("jit");
    if GATE.on() {
        let count = retired();
        crate::event("jit", "instruction boundary", &[
            ("phase", name.to_string()),
            ("instructions", count.map_or_else(|| "unavailable".into(), |n| n.to_string())),
        ]);
    }
}

/// One inclusive interval. Nested intervals must not be added twice by the report.
#[derive(Debug)]
pub struct Span {
    name: String,
    start: Option<u64>,
}

impl Span {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), start: retired() }
    }
}

fn delta(start: Option<u64>, end: Option<u64>) -> Option<u64> {
    end?.checked_sub(start?)
}

impl Drop for Span {
    fn drop(&mut self) {
        let end = retired();
        if let Some(instructions) = delta(self.start, end) {
            crate::count("jit", &format!("instructions: {}", self.name), instructions);
            crate::event("jit", "instruction interval", &[
                ("phase", self.name.clone()), ("instructions", instructions.to_string()),
            ]);
        } else {
            crate::event("jit", "instruction counter unavailable", &[("phase", self.name.clone())]);
        }
    }
}

/// Reads the counter only with the jit devtrace gate enabled; compiled out of packaged builds.
#[macro_export]
macro_rules! instruction_span {
    ($name:expr) => {{
        static GATE: $crate::Gate = $crate::Gate::new("jit");
        GATE.on().then(|| $crate::instructions::Span::new($name))
    }};
}

#[cfg(test)]
mod tests {
    #[test]
    fn unavailable_or_reversed_counters_are_not_zero_cost() {
        assert_eq!(super::delta(Some(13), Some(42)), Some(29));
        assert_eq!(super::delta(None, Some(42)), None);
        assert_eq!(super::delta(Some(13), None), None);
        assert_eq!(super::delta(Some(42), Some(13)), None);
    }

}
