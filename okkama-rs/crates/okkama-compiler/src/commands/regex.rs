//! `okkama check` validates the Regex patterns it can know before the run (#1221): a string literal passed
//! straight to the standard one-argument constructor `Regex(expression)` of `regex/pattern`, positional or named.
//! The validator is the runtime's own (`okkama_runtime_core::regex_dialect`, the front half of Sparrow's compile),
//! so check and run agree on Dialect 1 and its four limits; nothing of the program runs.
//!
//! A pattern that does not compile is a warning, never an error: construction is lazy, the failure is thrown at
//! the first use and can be caught (std/regex/pattern.ok builds `Regex("a(b")` on purpose to test the throw), and
//! check must not refuse what build and run accept. A dynamic pattern, a constant, a concatenation, the flags
//! overload `Regex(expression, flags)` and any other object named `Regex` are not checked: they fail, if they do,
//! at run time as before.
//!
//! The walk reads the analysed tree (THIR) of the checked files only, never the lowered IR, where a `defer` body
//! is lowered twice. A literal is checked only in a checked file: a default value belongs
//! to the file that declares the parameter, so it is checked there, once, and never from a call. The warning points at the scalar the runtime's offset names, mapped back to the source by the
//! lexer's own decoding (`lexer::string_scalars`); an offset at the end points at the closing quote, and a limit at
//! the whole literal.

use std::collections::{HashMap, HashSet};

use okkama_runtime_core::regex_dialect::{self, CompileFailure};

use crate::analysis::registry::CtorShape;
use crate::analysis::thir::{self, Callee, Constant, ExprKind};
use crate::analysis::ty::{ObjectId, Ty};
use crate::analysis::{Analysis, SemanticError};
use crate::lowering::ModuleLoader;
use crate::source::{SourceFile, Span};
use crate::syntax::lexer::{self, StringScalars};

/// The import path of the standard `Regex`.
const MODULE: &str = "regex/pattern";

/// `refuse()`'s message for a syntax error (std/regex/pattern.ok).
pub const INVALID: &str = "invalid regex expression";
/// How `refuse()`'s message for an unknown Unicode property begins (#1220); the name as written and a closing
/// quote follow.
pub const UNKNOWN_PROPERTY: &str = "unknown Unicode property \"";
/// The cases of `RegexLimit`, by the limit kind the runtime reports.
pub const LIMITS: [&str; 4] = ["expression_size", "nesting", "groups", "states"];

/// The warnings of the literal patterns in the bodies of the checked files (modules from `first_root`).
/// `source_of` gives a module's source; `loader` says which file is the standard `regex/pattern`.
pub(crate) fn literal_patterns(
    analysis: &Analysis<'_>,
    first_root: usize,
    source_of: &dyn Fn(usize) -> Option<SourceFile>,
    loader: &mut dyn ModuleLoader,
) -> Vec<SemanticError> {
    let mut scan = Scan {
        analysis,
        first_root,
        source_of,
        loader,
        sources: HashMap::new(),
        standard: HashMap::new(),
        seen: HashSet::new(),
        found: Vec::new(),
    };
    for body in analysis.bodies.iter().chain(&analysis.registry.param_defaults).filter(|body| body.module >= first_root) {
        scan.block(&body.block, body.module);
    }
    scan.found
}

struct Scan<'s, 'a> {
    analysis: &'s Analysis<'a>,
    /// Modules from here on are the checked files.
    first_root: usize,
    source_of: &'s dyn Fn(usize) -> Option<SourceFile>,
    loader: &'s mut dyn ModuleLoader,
    sources: HashMap<usize, Option<SourceFile>>,
    /// Per module of an object named `Regex`: is it the standard `regex/pattern` file?
    standard: HashMap<usize, bool>,
    /// A literal reached twice warns once.
    seen: HashSet<(usize, Span)>,
    found: Vec<SemanticError>,
}

impl Scan<'_, '_> {
    /// Every expression of `block`, the bodies of its closures included.
    fn block(&mut self, block: &thir::Block, module: usize) {
        crate::ide::lint::walk_block(block, &mut |expr| self.visit(expr, module));
    }

    /// One expression written in `module`'s file.
    fn visit(&mut self, expr: &thir::Expr, module: usize) {
        match &expr.kind {
            ExprKind::Closure { body, .. } => self.block(&body.block, body.module),
            ExprKind::Call { callee: Callee::Ctor { object, ctor, .. }, args, .. } => {
                self.constructed(module, *object, *ctor, args);
            }
            _ => {}
        }
    }

    fn source(&mut self, module: usize) -> Option<&SourceFile> {
        let source_of = self.source_of;
        self.sources.entry(module).or_insert_with(|| source_of(module)).as_ref()
    }

    /// `object`'s constructor `ctor` is the standard `Regex(expression is string)`: an object `Regex` of a module
    /// `regex/pattern` whose file is the one the loader finds in the standard library.
    fn standard_constructor(&mut self, object: ObjectId, ctor: usize) -> bool {
        let registry = &self.analysis.registry;
        let info = &registry.objects[object.0];
        if info.name != "Regex" || registry.modules[info.module].name != MODULE {
            return false;
        }
        let Some(CtorShape::Full { params, variadic: false, .. }) = info.ctors.get(ctor).map(|found| &found.shape)
        else {
            return false;
        };
        if !matches!(params.as_slice(), [(name, Ty::Str)] if name == "expression") {
            return false;
        }
        let module = info.module;
        if let Some(standard) = self.standard.get(&module) {
            return *standard;
        }
        let standard = match self.source(module).map(|source| source.name().to_string()) {
            Some(file) => match self.loader.resolve_std(MODULE, &file) {
                Ok(Some(found)) => self.loader.identity(&found) == self.loader.identity(&file),
                _ => false,
            },
            None => false,
        };
        self.standard.insert(module, standard);
        standard
    }

    fn constructed(&mut self, module: usize, object: ObjectId, ctor: usize, args: &[thir::Expr]) {
        // Only a literal written in a checked file.
        if module < self.first_root {
            return;
        }
        let [argument] = args else { return };
        let ExprKind::Constant(Constant::Str(pattern)) = &argument.kind else { return };
        if !self.standard_constructor(object, ctor) {
            return;
        }
        // A direct literal: the argument's text is one string literal that decodes to the pattern (a constant,
        // a concatenation or parentheses fold to a string too, but their text is not one literal).
        let Some(source) = self.source(module) else { return };
        let Some(scalars) = lexer::string_scalars(source.slice(argument.span)) else { return };
        if scalars.value != *pattern {
            return;
        }
        let Err(failure) = regex_dialect::compile_pattern(pattern, false) else { return };
        let (span, message) = warning(argument.span, &scalars, pattern, failure);
        if self.seen.insert((module, span)) {
            self.found.push(SemanticError::warning(module, span, message));
        }
    }
}

/// Where a failure of the literal at `literal` (whose value is `pattern`) points, and what it says: the words of
/// `prepare()`.
fn warning(literal: Span, scalars: &StringScalars, pattern: &str, failure: CompileFailure) -> (Span, String) {
    match failure {
        CompileFailure::Syntax(offset) => {
            (scalar_span(literal, scalars, offset), format!("Regex throws InvalidRegex at offset {offset}: {INVALID}"))
        }
        // The name, from its first scalar to its last.
        CompileFailure::UnknownProperty(offset, length) => {
            let name: String = pattern.chars().skip(offset as usize).take(length as usize).collect();
            let first = scalar_span(literal, scalars, offset);
            let last = scalar_span(literal, scalars, offset + length - 1);
            let span = if first == literal || last == literal { literal } else { first.to(last) };
            (span, format!("Regex throws InvalidRegex at offset {offset}: {UNKNOWN_PROPERTY}{name}\""))
        }
        CompileFailure::Limit(kind, limit) => {
            let name = usize::try_from(kind).ok().and_then(|kind| LIMITS.get(kind)).copied().unwrap_or("states");
            (literal, format!("Regex throws RegexLimitExceeded: the {name} limit is {limit}"))
        }
    }
}

/// The source spelling of the decoded scalar at `offset` (an escape is spelled by all of it); at the end, the
/// closing quote; the whole literal when it has no map (`endl`) or the offset is outside.
fn scalar_span(literal: Span, scalars: &StringScalars, offset: i64) -> Span {
    let count = scalars.value.chars().count();
    let Ok(offset) = usize::try_from(offset) else { return literal };
    if scalars.starts.len() != count || offset > count {
        return literal;
    }
    let at = |relative: Span| Span::new(literal.start + relative.start, literal.start + relative.end);
    match scalars.starts.get(offset) {
        Some(&start) => {
            let end = scalars.starts.get(offset + 1).copied().unwrap_or(scalars.close.start);
            at(Span::new(start, end))
        }
        None => at(scalars.close),
    }
}

#[cfg(test)]
mod tests;
