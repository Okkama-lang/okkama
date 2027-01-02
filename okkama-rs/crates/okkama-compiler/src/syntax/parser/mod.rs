//! The Okkama parser.
//!
//! A hand-written recursive-descent parser. Declarations and statements are
//! parsed by one function per grammar production; expressions use the same
//! precedence ladder as the grammar (`expr` → `logic_or` → ... → `unary` →
//! `postfix` → `primary`), so every Rust function can be read side by side
//! with `docs/okkama-grammar-1.0.md` and the reference parser
//! `okkama-pl/lib/Okkama/Parser.pm`.
//!
//! Design rules:
//!
//! * The parser stops at the first syntax error and returns one structured
//!   [`Diagnostic`]. Error messages deliberately match the reference parser
//!   word for word so the two implementations can be compared mechanically.
//! * For editors, [`parse_tokens_recovering`] keeps going (#47): after an
//!   error in a statement it skips to the end of that statement, after an
//!   error in a declaration to the next declaration, and reports every error
//!   up to [`MAX_RECOVERED_ERRORS`]. A declaration with an error is left out
//!   of the tree, so a damaged tree never reaches analysis or codegen.
//! * The whole input must be consumed: the top-level loop runs until `EOF`,
//!   so a valid prefix followed by garbage is an error.
//! * Recursion is bounded by [`ParseOptions::max_nesting`]; extremely deep
//!   input produces a diagnostic instead of a stack overflow.
//! * Some context-sensitive restrictions that the reference parser enforces
//!   (only `main` at module scope, variadic placement, duplicate generic
//!   parameters, ...) are enforced here too so that accept/reject decisions
//!   agree. Everything that needs name resolution or types is left to the
//!   future semantic analysis.

mod decl;
mod expr;
mod stmt;
mod types;

use crate::diagnostics::{Diagnostic, Found};
use crate::source::Span;
use crate::syntax::ast::{ImportDecl, ModuleDecl, Name, Program, StringLit, Version};
use crate::syntax::token::{Token, TokenKind, TokenValue, is_lower_word, is_type_word, is_word};
use crate::syntax::{ParseMode, ParseOptions};

pub(crate) type PResult<T> = Result<T, Diagnostic>;

/// Syntax errors reported by one recovering parse at most.
pub const MAX_RECOVERED_ERRORS: usize = 50;

/// The last diagnostic of a recovering parse that reached the cap.
const TOO_MANY_ERRORS: &str = "Too many syntax errors.";

/// A recovering parse: the declarations that parsed cleanly (`None` when
/// even the module declaration is broken) and every error found.
#[derive(Debug)]
pub struct Recovered {
    pub program: Option<Program>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Like [`parse_tokens`], but reports every syntax error (up to
/// [`MAX_RECOVERED_ERRORS`]) and keeps the declarations without errors.
pub fn parse_tokens_recovering(text: &str, tokens: Vec<Token>, options: ParseOptions) -> Recovered {
    let (max_depth, max_nodes) = (options.max_tree_depth, options.max_nodes);
    if tokens.len() / 4 > max_nodes {
        let span = tokens.last().map_or(Span::empty(0), |token| token.span);
        let error = Diagnostic::syntax_limit(format!("Program is too large (the limit is {max_nodes} syntax nodes)."), span);
        return Recovered { program: None, diagnostics: vec![error] };
    }
    let mut parser = Parser::new(text, tokens, options);
    parser.recovering = true;
    let program = parser.parse_program_recovering();
    let mut diagnostics = parser.errors;
    let program = program.and_then(|program| match crate::syntax::limits::check(&program, max_depth, max_nodes) {
        Ok(()) => Some(program),
        Err(error) => {
            diagnostics.push(error);
            None
        }
    });
    Recovered { program, diagnostics }
}

/// Parses a token stream produced by [`lex`](crate::syntax::lexer::lex)
/// from the same `text`. The stream must end with an `EOF` token.
pub fn parse_tokens(text: &str, tokens: Vec<Token>, options: ParseOptions) -> PResult<Program> {
    let (max_depth, max_nodes) = (options.max_tree_depth, options.max_nodes);
    // Узел дерева занимает хотя бы один токен (кроме немногих синтетических),
    // поэтому заведомо слишком большой файл отвергается до построения дерева.
    if tokens.len() / 4 > max_nodes {
        let span = tokens.last().map_or(Span::empty(0), |token| token.span);
        return Err(Diagnostic::syntax_limit(
            format!("Program is too large (the limit is {max_nodes} syntax nodes)."),
            span,
        ));
    }
    let program = Parser::new(text, tokens, options).parse_program()?;
    crate::syntax::limits::check(&program, max_depth, max_nodes)?;
    Ok(program)
}

/// The tree of `a + a + …` is as deep as it is long: who walks it counts the levels.
pub fn parse_expression_tokens(text: &str, tokens: Vec<Token>, options: ParseOptions) -> PResult<crate::syntax::ast::Expr> {
    let mut parser = Parser::new(text, tokens, options);
    let expression = parser.expression()?;
    if parser.is_at_end() { Ok(expression) } else { Err(parser.error_here("Expect the end of the expression.")) }
}

pub(crate) struct Parser<'s> {
    text: &'s str,
    tokens: Vec<Token>,
    pos: usize,
    mode: ParseMode,
    depth: usize,
    selector_depth: Option<usize>, // #1599
    subscript_depth: usize, // #1599
    max_depth: usize,
    /// While parsing the body of an external `shows Owner::Name { }`, the owner
    /// name: `Owner::field` then means a private field read.
    external_cap_owner: Option<String>,
    /// While parsing the top level of a `for` source: an arrow there belongs
    /// to the `for`, not to a functional call. Every nested expression
    /// (parentheses, arguments, indices, blocks) clears it.
    for_source: bool,
    /// While parsing the top level of a `confirm` condition: an `else` there
    /// belongs to the `confirm`, not to an index fallback, so
    /// `confirm size >= pair[1] else panic "short";` keeps its handler (#521).
    /// Also set at a metaoperator operand: its trailing `else` belongs to the reduction.
    /// Every nested expression clears it: `(xs[i] else 0)` is a fallback.
    confirm_condition: bool,
    /// While parsing the patterns of a `match` case: `.name` is a case of the
    /// enum the pattern's position expects (#1607). Elsewhere it is an error.
    case_patterns: bool,
    /// The nesting depth of a `let` initializer's top level (#1605): there an
    /// `else return|next|last` is left to the `let` as its exit.
    let_exit: Option<usize>,
    /// Recovering mode (editors): errors go to `errors` and parsing goes on.
    recovering: bool,
    errors: Vec<Diagnostic>,
    /// The declaration being parsed had a statement error: leave it out.
    damaged: bool,
    /// `return if …` / `throw if …` positions already decided to be an `if` expression value, not
    /// the bare form with a condition (#978). The decision re-parses the condition; remembering it
    /// keeps a value that is re-parsed by an enclosing decision from deciding again, which made
    /// nested anonymous actions exponential.
    if_values: std::collections::HashSet<usize>,
    /// Positions of the `>` that `split_greater` cut off a compound token, in order: a trial parse
    /// that backtracks puts the tokens back together (`unsplit_since`).
    splits: Vec<usize>,
    /// The tokens of the test bodies a production parse skipped, in order.
    skipped: Vec<std::ops::Range<usize>>,
}

/// Modules a program may need without writing a name of theirs: `ordering()`, `order()` and `cursor()` of a builtin
/// value exist once these are loaded.
const UNNAMED_USE: [&str; 2] = ["compare", "collections/iteration"];

impl<'s> Parser<'s> {
    fn new(text: &'s str, mut tokens: Vec<Token>, options: ParseOptions) -> Self {
        if tokens.last().map(|token| token.kind) != Some(TokenKind::Eof) {
            let end = u32::try_from(text.len()).unwrap_or(u32::MAX);
            tokens.push(Token::new(TokenKind::Eof, Span::empty(end)));
        }
        Parser {
            text,
            tokens,
            pos: 0,
            mode: options.mode,
            depth: 0,
            selector_depth: None,
            subscript_depth: 0,
            max_depth: options.max_nesting,
            external_cap_owner: None,
            for_source: false,
            confirm_condition: false,
            case_patterns: false,
            let_exit: None,
            recovering: false,
            errors: Vec::new(),
            damaged: false,
            if_values: std::collections::HashSet::new(),
            splits: Vec::new(),
            skipped: Vec::new(),
        }
    }

    /// Record an error of a recovering parse; `false` once the cap is reached.
    /// The last place under the cap says that the parse stopped there (#987).
    fn recover(&mut self, error: Diagnostic) -> bool {
        if self.errors.len() + 1 < MAX_RECOVERED_ERRORS {
            self.errors.push(error);
        } else if self.errors.len() + 1 == MAX_RECOVERED_ERRORS {
            self.errors.push(Diagnostic { message: TOO_MANY_ERRORS.to_string(), ..error });
        }
        self.errors.len() < MAX_RECOVERED_ERRORS
    }

    /// Does the current token start a line without indentation? Declarations
    /// do; statements are indented. A recovering parse takes such a line in a
    /// block for the next declaration, so a missing `}` costs one declaration.
    fn at_line_start(&self) -> bool {
        let start = self.peek().span.start as usize;
        start == 0 || self.text.as_bytes().get(start - 1) == Some(&b'\n')
    }

    /// After an error in a declaration: skip to the next one — past the `}`
    /// that closes the braces opened since the error, or to the next token at
    /// the start of a line.
    fn synchronize_declaration(&mut self, from: usize) {
        let mut depth: isize = 0;
        if self.pos == from && !self.is_at_end() {
            self.advance();
        }
        while !self.is_at_end() {
            if self.at_line_start() && self.peek_kind() != TokenKind::RightBrace {
                return;
            }
            match self.advance().kind {
                TokenKind::LeftBrace => depth += 1,
                TokenKind::RightBrace => {
                    depth -= 1;
                    if depth <= 0 && (self.at_line_start() || self.is_at_end()) {
                        return;
                    }
                }
                TokenKind::Semicolon if depth <= 0 && self.at_line_start() => return,
                _ => {}
            }
        }
    }

    /// After an error in a statement: skip past its `;`, or to the `}` that
    /// closes the enclosing block (left for the block), or to the next token
    /// at the start of a line (a declaration: the block was never closed).
    fn synchronize_statement(&mut self, from: usize) {
        let mut depth = 0usize;
        while !self.is_at_end() {
            if self.pos != from && self.at_line_start() {
                return;
            }
            match self.peek_kind() {
                TokenKind::RightBrace if depth == 0 => return,
                TokenKind::RightBrace => depth -= 1,
                TokenKind::LeftBrace => depth += 1,
                TokenKind::Semicolon if depth == 0 => {
                    self.advance();
                    return;
                }
                _ => {}
            }
            self.advance();
        }
    }

    /// `program` of a recovering parse: the declarations without errors.
    fn parse_program_recovering(&mut self) -> Option<Program> {
        let module = match self.module_declaration() {
            Ok(module) => Some(module),
            Err(error) => {
                self.recover(error);
                let from = self.pos;
                self.synchronize_statement(from);
                None
            }
        };
        let mut imports = Vec::new();
        while self.eat(TokenKind::Import) {
            let from = self.pos;
            match self.import_declaration() {
                Ok(import) => imports.push(import),
                Err(error) => {
                    if !self.recover(error) {
                        return None;
                    }
                    self.synchronize_statement(from);
                }
            }
        }
        let mut items = Vec::new();
        while !self.is_at_end() {
            let from = self.pos;
            self.damaged = false;
            self.external_cap_owner = None;
            self.for_source = false;
            self.confirm_condition = false;
            self.case_patterns = false;
            self.let_exit = None;
            match self.module_item() {
                Ok(item) if !self.damaged => items.push(item),
                Ok(_) => {}
                Err(error) => {
                    if !self.recover(error) {
                        break;
                    }
                    self.synchronize_declaration(from);
                }
            }
            if self.errors.len() >= MAX_RECOVERED_ERRORS {
                break;
            }
        }
        let module = module?;
        let end = self.peek().span.end;
        Some(Program {
            span: Span::new(module.span.start, end),
            module,
            imports,
            items,
        })
    }

    // ===== program shape ===================================================

    /// `program = module_decl import_decl* declaration* EOF`
    fn parse_program(mut self) -> PResult<Program> {
        let module = self.module_declaration()?;
        let mut imports = Vec::new();
        while self.eat(TokenKind::Import) {
            imports.push(self.import_declaration()?);
        }
        let mut items = Vec::new();
        while !self.is_at_end() {
            items.push(self.module_item()?);
        }
        self.leave_to_tests(&mut imports);
        let end = self.peek().span.end;
        Ok(Program {
            span: Span::new(module.span.start, end),
            module,
            imports,
            items,
        })
    }

    /// `module_decl = "module" module_name version? ";"`
    fn module_declaration(&mut self) -> PResult<ModuleDecl> {
        let keyword = self.consume(
            TokenKind::Module,
            "Program must start with module declaration.",
        )?;
        let mut path = vec![self.consume_module_name_part("Expect module name.")?];
        while self.eat(TokenKind::Slash) {
            path.push(self.consume_module_name_part("Expect module name part after \"/\".")?);
        }
        let version = if self.check(TokenKind::Semicolon) {
            None
        } else {
            Some(self.version()?)
        };
        let semicolon = self.consume(
            TokenKind::Semicolon,
            "Expect \";\" after module declaration.",
        )?;
        Ok(ModuleDecl {
            path,
            version,
            span: keyword.span.to(semicolon.span),
        })
    }

    /// `version = "v" INT "." INT "." INT`.
    ///
    /// There is no version token: `v1.2.3` lexes as the identifier `v1`, a
    /// dot and the float `2.3`, while `v1.2 .3` lexes as `v1 . 2 . 3`. Both
    /// spellings are accepted, exactly like the reference parser does.
    fn version(&mut self) -> PResult<Version> {
        let major_token = self.consume_identifier("Expect module version.")?;
        let major = match major_token.text.strip_prefix('v') {
            Some(digits) if is_digits(digits) => digits.to_string(),
            _ => {
                return Err(
                    self.error_at_span(major_token.span, "Expect module version like v1.0.0.")
                );
            }
        };
        self.consume(TokenKind::Dot, "Expect \".\" in module version.")?;
        let minor_token = self.consume_number("Expect minor version number.")?;
        let minor_text = self.lexeme(&minor_token).to_string();
        if let Some((minor, patch)) = minor_text.split_once('.')
            && is_digits(minor) && is_digits(patch) {
                return Ok(Version {
                    major,
                    minor: minor.to_string(),
                    patch: patch.to_string(),
                    span: major_token.span.to(minor_token.span),
                });
            }
        self.consume(TokenKind::Dot, "Expect \".\" in module version.")?;
        let patch_token = self.consume_number("Expect patch version number.")?;
        Ok(Version {
            major,
            minor: minor_text,
            patch: self.lexeme(&patch_token).to_string(),
            span: major_token.span.to(patch_token.span),
        })
    }

    /// `import_decl = "import" STRING ("as" IDENT)? ("take" name ("," name)*)? ";"`
    fn import_declaration(&mut self) -> PResult<ImportDecl> {
        let keyword = self.previous().span;
        let path_token = self.consume(TokenKind::String, "Expect import path after \"import\".")?;
        let path = self.string_lit(&path_token);
        self.folder_path(&path.literal.value, &path_token)?;
        let alias = if self.eat(TokenKind::As) {
            Some(self.consume_identifier("Expect import alias after \"as\".")?)
        } else {
            None
        };
        let mut take = Vec::new();
        if self.eat(TokenKind::Take) {
            take.push(self.consume_name("Expect imported name after \"take\".")?);
            while self.eat(TokenKind::Comma) {
                take.push(self.consume_name("Expect imported name after \",\".")?);
            }
        }
        let semicolon = self.consume(
            TokenKind::Semicolon,
            "Expect \";\" after import declaration.",
        )?;
        let mut import = ImportDecl {
            path,
            alias,
            take,
            uses: Vec::new(),
            tests_only: false,
            span: keyword.to(semicolon.span),
        };
        if import.folder().is_some() && import.take.is_empty() {
            if import.alias.is_none() && matches!(import.namespace(), "." | "..") {
                let path = &import.path.literal.value;
                return Err(self.error_at(&path_token, format!("Import \"{path}\" has no folder name for a namespace: add `as NAME` or `take`.")));
            }
            import.uses = self.qualified_names(&self.tokens, import.namespace());
        }
        Ok(import)
    }

    /// `*` is the whole last part of an import path, after a folder (#1534).
    fn folder_path(&self, path: &str, token: &Token) -> PResult<()> {
        if !path.contains('*') {
            return Ok(());
        }
        let message = match path.strip_suffix('*') {
            Some("" | "/") => format!("Import \"{path}\" names no folder; `*` follows one: \"io/*\"."),
            Some(folder) if folder.ends_with('/') && !folder.contains('*') => return Ok(()),
            _ => format!("Import \"{path}\" has `*` inside a name; it stands only for all files of a folder: \"io/*\"."),
        };
        Err(self.error_at(token, message))
    }

    /// After a production parse: an import whose names only the skipped tests write is theirs alone (#1934), and a
    /// folder's import takes the names the rest of the file writes. An import that nothing writes stays as it is.
    fn leave_to_tests(&self, imports: &mut [ImportDecl]) {
        let (Some(last), false) = (imports.last(), self.skipped.is_empty()) else { return };
        // The items: the imports name what they take.
        let mut from = self.tokens.partition_point(|token| token.span.start < last.span.end);
        let mut kept = Vec::new();
        let mut tests = Vec::new();
        for skipped in &self.skipped {
            kept.push(&self.tokens[from..skipped.start]);
            tests.push(&self.tokens[skipped.clone()]);
            from = skipped.end;
        }
        kept.push(&self.tokens[from..]);
        let writes = |parts: &[&[Token]], name: &str| parts.iter().any(|part| part.iter().any(|token| self.lexeme(token) == name));
        for import in imports.iter_mut().filter(|import| !UNNAMED_USE.contains(&import.path.literal.value.as_str())) {
            let named = |parts: &[&[Token]]| {
                writes(parts, import.namespace()) || import.take.iter().any(|name| writes(parts, &name.text))
            };
            import.tests_only = named(&tests) && !named(&kept);
            if !import.uses.is_empty() {
                let mut uses: Vec<String> = Vec::new();
                for name in kept.iter().flat_map(|part| self.qualified_names(part, import.namespace())) {
                    if !uses.contains(&name) {
                        uses.push(name);
                    }
                }
                import.uses = uses;
            }
        }
    }

    /// Every `NAME` that `tokens` write as `namespace.NAME`, once, in order.
    fn qualified_names(&self, tokens: &[Token], namespace: &str) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for (at, three) in tokens.windows(3).enumerate() {
            if three[1].kind == TokenKind::Dot
                && self.lexeme(&three[0]) == namespace
                && (at == 0 || tokens[at - 1].kind != TokenKind::Dot)
            {
                let name = self.lexeme(&three[2]);
                if !names.iter().any(|known| known == name) {
                    names.push(name.to_string());
                }
            }
        }
        names
    }

    // ===== token cursor ======================================================

    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn peek_kind(&self) -> TokenKind {
        self.peek().kind
    }

    /// The token `offset` positions ahead, clamped to the final `EOF`.
    fn nth(&self, offset: usize) -> &Token {
        let index = (self.pos + offset).min(self.tokens.len() - 1);
        &self.tokens[index]
    }

    fn previous(&self) -> &Token {
        &self.tokens[self.pos.saturating_sub(1)]
    }

    fn is_at_end(&self) -> bool {
        self.peek_kind() == TokenKind::Eof
    }

    fn check(&self, kind: TokenKind) -> bool {
        !self.is_at_end() && self.peek_kind() == kind
    }

    fn check_next(&self, kind: TokenKind) -> bool {
        self.pos + 1 < self.tokens.len() && self.tokens[self.pos + 1].kind == kind
    }

    fn advance(&mut self) -> Token {
        if !self.is_at_end() {
            self.pos += 1;
        }
        self.previous().clone()
    }

    fn eat(&mut self, kind: TokenKind) -> bool {
        if self.check(kind) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    /// The source text of `span` (spans come from this source).
    fn text_of(&self, span: Span) -> &str {
        &self.text[span.range()]
    }

    fn lexeme(&self, token: &Token) -> &'s str {
        self.text.get(token.span.range()).unwrap_or("")
    }

    /// Consumes a token of `kind` or fails with `message`.
    ///
    /// When a type parser asks for the generic closer `>`, a compound token
    /// that starts with `>` (`>>`, `>>>`, `>=`) is split in place: the first
    /// `>` closes one generic level and the rest stays in the stream. This is
    /// how `Box<Box<int>>` and `let x is Box<int>= ...` parse while
    /// expressions keep `>>` as one shift operator.
    fn consume(&mut self, kind: TokenKind, message: &str) -> PResult<Token> {
        if kind == TokenKind::Greater {
            self.split_greater();
        }
        if self.check(kind) {
            return Ok(self.advance());
        }
        let token = self.peek().clone();
        self.reject_reserved(&token)?;
        Err(self.error_at(&token, message))
    }

    fn split_greater(&mut self) {
        let token = self.peek().clone();
        let rest_kind = match token.kind {
            TokenKind::ShiftRight => TokenKind::Greater,
            TokenKind::ShiftUnsigned => TokenKind::ShiftRight,
            TokenKind::GreaterEqual => TokenKind::Equal,
            _ => return,
        };
        let middle = token.span.start + 1;
        self.tokens[self.pos] = Token::new(TokenKind::Greater, Span::new(token.span.start, middle));
        self.tokens.insert(
            self.pos + 1,
            Token::new(rest_kind, Span::new(middle, token.span.end)),
        );
        self.splits.push(self.pos);
    }

    /// Undo the splits made since the journal had `mark` entries, newest first, so a backtracking
    /// trial leaves `>>`, `>>>` and `>=` as the expression parser lexed them.
    fn unsplit_since(&mut self, mark: usize) {
        while self.splits.len() > mark {
            let at = self.splits.pop().expect("a split past the mark");
            let rest = self.tokens.remove(at + 1);
            let kind = match rest.kind {
                TokenKind::Greater => TokenKind::ShiftRight,
                TokenKind::ShiftRight => TokenKind::ShiftUnsigned,
                TokenKind::Equal => TokenKind::GreaterEqual,
                kind => unreachable!("a split never leaves {kind:?}"),
            };
            let start = self.tokens[at].span.start;
            self.tokens[at] = Token::new(kind, Span::new(start, rest.span.end));
        }
    }

    /// Is the current token what is left of a shift operator after its first `>` closed a type
    /// argument list (`a >> 2` read as `a>` and `> 2`)?
    fn at_split_shift(&self, mark: usize) -> bool {
        self.splits[mark..].last().is_some_and(|&at| at + 1 == self.pos)
            && matches!(self.peek().kind, TokenKind::Greater | TokenKind::ShiftRight)
    }

    fn consume_number(&mut self, message: &str) -> PResult<Token> {
        if self.check(TokenKind::Int) || self.check(TokenKind::Float) {
            return Ok(self.advance());
        }
        let token = self.peek().clone();
        self.reject_reserved(&token)?;
        Err(self.error_at(&token, message))
    }

    // ===== errors ==========================================================

    fn error_at(&self, token: &Token, message: impl Into<String>) -> Diagnostic {
        let found = if token.kind == TokenKind::Eof {
            Found::EndOfInput
        } else {
            Found::Token(self.lexeme(token).to_string())
        };
        Diagnostic::syntax(message, token.span, found)
    }

    fn error_here(&self, message: impl Into<String>) -> Diagnostic {
        self.error_at(self.peek(), message)
    }

    /// A syntax error located at an already consumed token or name.
    fn error_at_span(&self, span: Span, message: &str) -> Diagnostic {
        let lexeme = self.text.get(span.range()).unwrap_or("").to_string();
        Diagnostic::syntax(message, span, Found::Token(lexeme))
    }

    /// Removed and deferred syntax gets a dedicated explanation wherever the
    /// parser meets it, instead of a generic "unexpected token".
    fn reject_reserved(&self, token: &Token) -> PResult<()> {
        if token.kind == TokenKind::Eof || !token.kind.is_reserved() {
            return Ok(());
        }
        let message = match token.kind {
            TokenKind::Question => "Single ? is not supported; use Maybe<T> or Presence<T> for optional types.".to_string(),
            TokenKind::Choice => "?? / !! selection was removed; use a match with compact cases: match value { case Maybe.some(v): v; case _: 0; }".to_string(),
            TokenKind::QuestionDot => {
                "Optional chaining is not part of Okkama v1.0 syntax.".to_string()
            }
            TokenKind::StarStar => {
                "Exponent operator is not part of Okkama v1.0 syntax.".to_string()
            }
            TokenKind::Isa | TokenKind::Super => {
                "Inheritance is not part of Okkama v1.0 syntax.".to_string()
            }
            TokenKind::None | TokenKind::Null | TokenKind::Nil => {
                "Null/none/nil values are not part of Okkama v1.0 syntax.".to_string()
            }
            _ => format!(
                "\"{}\" is reserved and not part of Okkama v1.0 syntax.",
                self.lexeme(token)
            ),
        };
        Err(self.error_at(token, message))
    }

    /// Forbids `with` and `with_*` in action-name positions (old copy-setter
    /// APIs); `withdrawal` stays legal.
    fn reject_wither(&self, token: &Token) -> PResult<()> {
        let lexeme = self.lexeme(token);
        if lexeme == "with" || lexeme.starts_with("with_") {
            return Err(self.error_at(
                token,
                "Action names \"with\" and \"with_*\" are forbidden; use domain composition or an explicitly named result.",
            ));
        }
        Ok(())
    }

    // ===== names =============================================================

    /// Whether a token can stand in a contextual name position: any
    /// word-shaped token that is not removed syntax. This deliberately
    /// includes active keywords, so member names such as `test.ok()`,
    /// `value.last()` or the action label `is(...)` work. Declarations that
    /// need a real identifier use the stricter `consume_*` helpers below.
    fn is_name_token(&self, token: &Token) -> bool {
        token.kind != TokenKind::Eof && !token.kind.is_reserved() && is_word(self.lexeme(token))
    }

    fn check_name(&self) -> bool {
        !self.is_at_end() && self.is_name_token(self.peek())
    }

    fn check_type_name(&self) -> bool {
        self.check_name()
            && self
                .lexeme(self.peek())
                .starts_with(|c: char| c.is_ascii_uppercase())
    }

    fn name_of(&self, token: &Token) -> Name {
        Name {
            text: self.lexeme(token).to_string(),
            span: token.span,
        }
    }

    /// Any name token (keyword-shaped words included).
    fn consume_name(&mut self, message: &str) -> PResult<Name> {
        if self.check_name() || self.check(TokenKind::None) {
            let token = self.advance();
            return Ok(self.name_of(&token));
        }
        let token = self.peek().clone();
        self.reject_reserved(&token)?;
        Err(self.error_at(&token, message))
    }

    /// A real identifier of any case (`let`, `for`, `catch` and cap fields).
    fn consume_binding_name(&mut self, message: &str) -> PResult<Name> {
        if !self.check(TokenKind::Identifier) {
            let token = self.peek().clone();
            self.reject_reserved(&token)?;
            return Err(self.error_at(&token, message));
        }
        let name = self.consume_name(message)?;
        // #1570: `_` discards in patterns; bindings must have names.
        if name.text == "_" {
            return Err(self.error_at(&self.previous().clone(), "Standalone `_` cannot be a binding name; give the binding a name."));
        }
        Ok(name)
    }

    /// A real lower-case identifier that names a local (parameters, closure
    /// bindings, import aliases, ...). `none` is refused here as in every
    /// binding position, with the reserved-word message (#1471).
    fn consume_identifier(&mut self, message: &str) -> PResult<Name> {
        let name = self.consume_binding_name(message)?;
        if !is_lower_word(&name.text) {
            return Err(self.error_at(&self.previous().clone(), message));
        }
        Ok(name)
    }

    /// A lower-case member name in a declaration: a field (`has`, `self.`,
    /// `^`, constructor shorthand) or an enum case. `none` stays a member
    /// name, so `Maybe.none` and `enum E = (none)` keep working (#1471).
    fn consume_member_identifier(&mut self, message: &str) -> PResult<Name> {
        if self.check(TokenKind::None) {
            let token = self.advance();
            return Ok(self.name_of(&token));
        }
        self.consume_identifier(message)
    }

    /// A real identifier starting with an upper-case letter.
    fn consume_type_name(&mut self, message: &str) -> PResult<Name> {
        let name = self.consume_binding_name(message)?;
        if !is_type_word(&name.text) {
            return Err(self.error_at(&self.previous().clone(), message));
        }
        Ok(name)
    }

    /// Module path segments are namespace data: keyword-shaped lower-case
    /// words (`module test/more`) are allowed.
    fn consume_module_name_part(&mut self, message: &str) -> PResult<Name> {
        let name = self.consume_name(message)?;
        if !is_lower_word(&name.text) {
            return Err(self.error_at(&self.previous().clone(), message));
        }
        Ok(name)
    }

    /// Action labels share the contextual member namespace, so `is(...)` or
    /// `has(...)` can be declared, but they must be lower-case and must not
    /// be `with`/`with_*`.
    fn consume_action_name(&mut self, message: &str) -> PResult<Name> {
        let token = self.peek().clone();
        self.reject_wither(&token)?;
        let name = self.consume_name(message)?;
        if !is_lower_word(&name.text) {
            return Err(self.error_at(&self.previous().clone(), message));
        }
        Ok(name)
    }

    /// A member name after `.`.
    fn consume_member_name(&mut self, message: &str) -> PResult<Name> {
        let token = self.peek().clone();
        self.reject_wither(&token)?;
        self.consume_name(message)
    }

    /// `async` modifies a declaration only when it is followed by a name and
    /// `(`; elsewhere it is left for a precise error message.
    fn check_async_modifier(&self) -> bool {
        self.check(TokenKind::Async)
            && self.pos + 2 < self.tokens.len()
            && self.is_name_token(&self.tokens[self.pos + 1])
            && self.tokens[self.pos + 2].kind == TokenKind::LeftParen
    }

    fn string_lit(&self, token: &Token) -> StringLit {
        let literal = match &token.value {
            Some(TokenValue::Str(literal)) => literal.clone(),
            // Every STRING token carries a decoded value; stay total anyway.
            _ => crate::syntax::token::StrLiteral {
                value: self.lexeme(token).to_string(),
                form: crate::syntax::token::StringForm::Quoted,
            },
        };
        StringLit {
            literal,
            span: token.span,
        }
    }

    // ===== nesting guard =====================================================

    /// Runs `f` one nesting level deeper. Every recursive production
    /// (expressions, prefix operators, types, blocks, `else if` chains) goes
    /// through here, which bounds the native stack depth.
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        if self.depth >= self.max_depth {
            return Err(self.error_here(format!(
                "Nesting is too deep (the limit is {} levels).",
                self.max_depth
            )));
        }
        self.depth += 1;
        let result = f(self);
        self.depth -= 1;
        result
    }
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}
