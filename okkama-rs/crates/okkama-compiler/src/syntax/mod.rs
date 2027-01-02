//! The syntactic front end: tokens, lexer, AST, parser, pruning, printers.
//!
//! The usual entry point is [`parse`]:
//!
//! ```
//! use okkama_compiler::SourceFile;
//! use okkama_compiler::syntax::{self, ParseOptions};
//!
//! let source = SourceFile::new("main.ok", "module app v1.0.0;\nmain() is int { 0; }\n").unwrap();
//! let program = syntax::parse(&source, &ParseOptions::default()).expect("valid program");
//! assert_eq!(program.items.len(), 1);
//! ```
//!
//! Parsing never touches the file system: imports are AST nodes and the
//! imported modules do not need to exist.

pub mod ast;
pub mod format;
pub mod lexer;
pub mod limits;
pub mod parser;
pub mod print;
pub mod prune;
pub mod regex;
pub mod token;

use crate::diagnostics::Diagnostic;
use crate::source::SourceFile;

/// Compiler-only callee of a backtick literal (#1811). Its arguments are a
/// text segment followed by zero or more triples (expression, spec, text).
/// Literal segments and specs are strings, including empty ones. A missing
/// spec has an empty span at the closing brace.
pub const INTERPOLATE: &str = "$interpolate";

/// Is this call's callee the marker for an interpolated string?
pub fn is_interpolation(callee: &ast::Expr) -> bool {
    matches!(&callee.kind, ast::ExprKind::Name(name) if name.text == INTERPOLATE)
}

/// How `test` and `fake` bodies are treated.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum ParseMode {
    /// Parse everything, including the bodies of `test` blocks and role
    /// `fake` blocks. This is the grammar of `okkama -t` and the default,
    /// because it loses nothing.
    #[default]
    Full,
    /// Production parsing as specified in §14 of the language
    /// specification: `test` headers are parsed, their bodies are consumed as
    /// balanced braces without parsing the inner grammar (lexical errors still
    /// apply) and recorded as [`TestBody::Skipped`](ast::TestBody::Skipped).
    /// A role's `fake` is code of every build (#1494) and is parsed in full.
    /// Removing the tests altogether is a separate step:
    /// [`prune::strip_test_items`].
    Production,
}

impl ParseMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ParseMode::Full => "full",
            ParseMode::Production => "production",
        }
    }
}

/// Parser configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseOptions {
    pub mode: ParseMode,
    /// Maximum syntactic nesting depth (parentheses, blocks, prefix
    /// operators, types, `else if` links, ...). Deeper input is reported as
    /// a syntax error instead of exhausting the native stack.
    pub max_nesting: usize,
    /// Maximum depth of the syntax tree (expressions, statements and blocks
    /// on one path), checked after parsing: left-associative chains such as
    /// `a + a + … + a` are built by a loop, not by recursion, so the nesting
    /// limit alone does not bound the tree that later phases walk.
    pub max_tree_depth: usize,
    /// Maximum number of syntax nodes in one file.
    pub max_nodes: usize,
}

impl ParseOptions {
    /// The default nesting limit.
    ///
    /// The deepest nesting in `std/`, `examples/` and the conformance
    /// sources is 20 levels, so 64 leaves ample room. At this limit the
    /// recursive parser frames must still fit a 2 MiB thread stack in
    /// unoptimised builds (#1614). `parser_robustness` checks both accepted
    /// nesting and rejection, including collection tails and guards.
    pub const DEFAULT_MAX_NESTING: usize = 64;

    /// The default tree depth limit.
    ///
    /// The deepest tree in `std/`, `examples/`, `benchmarks/` and the
    /// conformance sources is 37 levels. Every recursive consumer (analysis,
    /// lowering, printers, the formatter) handles 128 levels on a 2 MiB thread
    /// stack in an unoptimised build (about 140 fit); optimised builds fit
    /// more than 800.
    pub const DEFAULT_MAX_TREE_DEPTH: usize = 128;

    /// The default node limit: the largest file in the repository has about
    /// 23 000 nodes.
    pub const DEFAULT_MAX_NODES: usize = 1 << 20;
}

impl Default for ParseOptions {
    fn default() -> Self {
        ParseOptions {
            mode: ParseMode::Full,
            max_nesting: Self::DEFAULT_MAX_NESTING,
            max_tree_depth: Self::DEFAULT_MAX_TREE_DEPTH,
            max_nodes: Self::DEFAULT_MAX_NODES,
        }
    }
}

/// Lexes and parses one source file.
///
/// Returns the program, or the diagnostics that prevent building it: every
/// lexical error of the file (no program is built from a lexically invalid
/// source), or otherwise the first syntax error.
pub fn parse(source: &SourceFile, options: &ParseOptions) -> Result<ast::Program, Vec<Diagnostic>> {
    let lexed = lexer::lex(source.text());
    if lexed.has_errors() {
        return Err(lexed.diagnostics);
    }
    parser::parse_tokens(source.text(), lexed.tokens, options.clone()).map_err(|error| vec![error])
}

/// Parses `text` as one expression and nothing else, for a debugger (#1873).
pub fn parse_expression(text: &str) -> Result<ast::Expr, Diagnostic> {
    let lexed = lexer::lex(text);
    match lexed.diagnostics.into_iter().next() {
        Some(error) => Err(error),
        None => parser::parse_expression_tokens(text, lexed.tokens, ParseOptions::default()),
    }
}

/// For editors (#47): every lexical and syntax error of `source` (syntax
/// errors up to [`parser::MAX_RECOVERED_ERRORS`]) and the declarations that
/// parsed without one. The CLI keeps [`parse`], which stops at the first.
pub fn parse_recovering(source: &SourceFile, options: &ParseOptions) -> parser::Recovered {
    let lexed = lexer::lex(source.text());
    let mut recovered = parser::parse_tokens_recovering(source.text(), lexed.tokens, options.clone());
    if !lexed.diagnostics.is_empty() {
        // A malformed token makes its declaration unreliable even if it parsed.
        recovered.program = None;
        let mut diagnostics = lexed.diagnostics;
        diagnostics.append(&mut recovered.diagnostics);
        recovered.diagnostics = diagnostics;
    }
    recovered
}
