//! Expressions.
//!
//! Precedence, lowest first. All binary levels are left-associative except
//! ranges, which do not chain. A comparison with an ungrouped comparison on its
//! left is a chain, `0 < x < 10` (#1536); the checker gives it its meaning. The binary levels are parsed by precedence
//! climbing over the table [`LEVELS`]; the other levels are
//! one function each, mirroring `docs/okkama-grammar-1.0.md`.
//!
//! | level          | operators                       |
//! |----------------|---------------------------------|
//! | fallback        | `else`                         |
//! | logic_or       | `\|\|`                          |
//! | logic_and      | `&&`                            |
//! | stream_write   | `<-`                            |
//! | equality       | `==` `!=`                       |
//! | range          | `..` `..=` (at most one)        |
//! | comparison     | `<` `<=` `>` `>=`               |
//! | bitwise_or     | `\|`                            |
//! | bitwise_xor    | `^`                             |
//! | bitwise_and    | `&`                             |
//! | shift          | `<<` `>>` `>>>`                 |
//! | term           | `+` `-`                         |
//! | factor         | `*` `/` `%`                     |
//! | regex          | `=~` `!~` (#1546)               |
//! | unary          | `[+]` … `[>=]` `!` `-` `~` `await` `spawn` `panic` |
//! | postfix        | functional `->`, call, `.name`, `::name`, `[i] else f`, `...` |

use super::{PResult, Parser};
use crate::diagnostics::{Diagnostic, Fix};
use crate::source::Span;
use crate::syntax::ast::{
    ActionResult, Argument, BinaryOp, Block, CatchClause, Expr, ExprKind, FunctionalOp, Literal, MapEntry,
    Name, ResultSpec, Stmt, StmtKind, TryBody, TypeExpr, TypeKind, UnaryOp,
};
use crate::syntax::regex::RegexCommand;
use crate::syntax::token::{StrLiteral, StringForm, Token, TokenKind, TokenValue, is_lower_word, is_type_word};

impl Parser<'_> {
    /// `expr = logic_or optional_else?`.
    ///
    /// The functional suffix `-> bindings { }` is a postfix form of a member
    /// call (`receiver.map(args)`, see [`Self::finish_postfix`]), so it binds
    /// tighter than every operator: `total + xs.reduce(0) -> a, x { a + x; }`.
    /// A nested expression is never the top level of a `for` source.
    pub(super) fn expression(&mut self) -> PResult<Expr> {
        self.expression_with_fallback(true)
    }

    pub(super) fn expression_with_fallback(&mut self, optional: bool) -> PResult<Expr> {
        let enclosing = std::mem::replace(&mut self.for_source, false);
        // `optional == false` is the top level of a `confirm` condition (#521).
        let enclosing_confirm = std::mem::replace(&mut self.confirm_condition, !optional);
        let result = self.nested(|parser| {
            let mut expr = parser.logic_or()?;
            // `else {` belongs to a statement and `else:` to a compact `if` (#921): neither starts a fallback.
            if optional
                && parser.check(TokenKind::Else)
                && !matches!(parser.nth(1).kind, TokenKind::LeftBrace | TokenKind::Colon)
                && !parser.let_exit_follows()
            {
                parser.advance();
                let fallback = parser.fallback()?;
                expr = Expr {
                    span: expr.span.to(fallback.span),
                    kind: ExprKind::Coalesce {
                        value: Box::new(expr),
                        fallback: Box::new(fallback),
                    },
                };
            }
            Ok(expr)
        });
        self.for_source = enclosing;
        self.confirm_condition = enclosing_confirm;
        result
    }

    /// `else return|next|last` at the top level of a `let` initializer (#1605): the `let`'s exit, which the
    /// expression leaves unread.
    pub(super) fn let_exit_follows(&self) -> bool {
        self.let_exit == Some(self.depth) && self.check(TokenKind::Else) && self.exit_at(1)
    }

    /// `return`, `next` or `last` as a statement at token `offset` from here, not a call or a member of a name
    /// spelled so (`next()`).
    pub(super) fn exit_at(&self, offset: usize) -> bool {
        matches!(self.nth(offset).kind, TokenKind::Next | TokenKind::Last | TokenKind::Return)
            && !matches!(self.nth(offset + 1).kind, TokenKind::LeftParen | TokenKind::Dot | TokenKind::DoubleColon)
    }

    /// A fallback supplies a value; statement exits belong in a match or if (#1458), or end a `let` (#1605).
    fn fallback(&mut self) -> PResult<Expr> {
        if self.exit_at(0) {
            let construct = self.lexeme(self.peek());
            return Err(self.error_here(format!(
                "After \"else\", a fallback must be a value expression, \"throw\" or \"panic\"; \"{construct}\" is a statement. An exit ends only a whole let: `let x = source else {construct}…;`; elsewhere use \"match\" or \"if\"."
            )));
        }
        self.value_or_throw()
    }

    /// The right side of a fallback (`maybe else …`, `xs[i] else …`, `m[k] else …`) or of a compact match case:
    /// a value, `panic "…"` (a unary form), or `throw value`, which diverges (#1267: the index's fallback used to
    /// take a plain expression and refused `throw`).
    pub(super) fn value_or_throw(&mut self) -> PResult<Expr> {
        if !self.eat(TokenKind::Throw) {
            return self.expression();
        }
        let start = self.previous().span;
        let value = self.expression()?;
        Ok(Expr {
            span: start.to(value.span),
            kind: ExprKind::Throw(Box::new(value)),
        })
    }

    /// The arrow after `receiver.name(args)` starts a functional block,
    /// except at the top level of a `for` source, where it is the loop's.
    fn functional_follows(&self, call: &Expr) -> PResult<bool> {
        if self.for_source || !self.check(TokenKind::Arrow) {
            return Ok(false);
        }
        let ExprKind::Call { callee, .. } = &call.kind else {
            return Ok(false);
        };
        let ExprKind::Get { name, .. } = &callee.kind else {
            return Ok(false);
        };
        if FunctionalOp::from_name(&name.text).is_none() {
            let message = format!("Unsupported functional operation \"{}\".", name.text);
            return Err(self.error_at_name(name, &message));
        }
        Ok(true)
    }

    /// A block holding `value` alone, spanning exactly it.
    fn expression_block(value: Expr) -> crate::syntax::ast::Block {
        let span = value.span;
        crate::syntax::ast::Block {
            stmts: vec![crate::syntax::ast::Stmt {
                kind: crate::syntax::ast::StmtKind::Expr {
                    expr: value,
                    condition: None,
                },
                span,
            }],
            span,
        }
    }

    fn error_at_name(&self, name: &Name, message: &str) -> crate::diagnostics::Diagnostic {
        crate::diagnostics::Diagnostic::syntax(
            message,
            name.span,
            crate::diagnostics::Found::Token(name.text.clone()),
        )
    }

    /// Turns `receiver.op(args)` followed by `-> a, b { body }` into a
    /// functional expression and validates the operation's arguments.
    fn finish_functional(&mut self, call: Expr) -> PResult<Expr> {
        self.consume(
            TokenKind::Arrow,
            "Expect \"->\" before functional bindings.",
        )?;
        if let ExprKind::Call { key: Some(key), .. } = &call.kind {
            return Err(crate::diagnostics::Diagnostic::syntax(
                "A static key is not allowed in a functional block call", key.span,
                crate::diagnostics::Found::Token("=>".into()),
            ));
        }
        let start = call.span;
        let ExprKind::Call { callee, args, .. } = call.into_kind() else {
            unreachable!("finish_functional is only called for member calls");
        };
        let ExprKind::Get {
            object: receiver,
            name: operation_name,
        } = callee.into_kind()
        else {
            unreachable!("finish_functional is only called for member calls");
        };
        let operation = FunctionalOp::from_name(&operation_name.text)
            .expect("the caller checked the operation name");
        // #1570: a call has one body, either shorthand or explicit.
        if matches!(operation, FunctionalOp::Map | FunctionalOp::Filter)
            && let Some(span) = args.iter().find_map(|arg| crate::syntax::limits::element_span(&arg.value))
        {
            return Err(crate::diagnostics::Diagnostic::syntax(
                "Collection shorthand cannot be combined with an explicit functional block; use one explicit block with a named binding.",
                span,
                crate::diagnostics::Found::Token("$".into()),
            ));
        }
        if let Some(named) = args.iter().find_map(|arg| arg.name.as_ref()) {
            let message = format!(
                "Functional operation \"{}\" does not accept named arguments.",
                operation_name.text
            );
            return Err(self.error_at_name(named, &message));
        }
        match operation {
            // One layer refuses wrong arguments for all six operations (#996).
            FunctionalOp::Map
            | FunctionalOp::Filter
            | FunctionalOp::Any
            | FunctionalOp::All
            | FunctionalOp::Find
                if !args.is_empty() =>
            {
                let message = format!(
                    "Functional operation \"{}\" accepts no arguments.",
                    operation_name.text
                );
                return Err(self.error_at_name(&operation_name, &message));
            }
            FunctionalOp::Reduce if args.len() != 1 => {
                return Err(self.error_at_name(
                    &operation_name,
                    "Functional operation \"reduce\" requires exactly one initial value.",
                ));
            }
            _ => {}
        }
        let mut bindings: Vec<Name> = Vec::new();
        loop {
            let binding =
                self.consume_identifier("Expect functional binding name after \"->\".")?;
            if bindings.iter().any(|seen| seen.text == binding.text) {
                let message = format!(
                    "Functional binding \"{}\" is declared more than once.",
                    binding.text
                );
                return Err(self.error_at_name(&binding, &message));
            }
            bindings.push(binding);
            if !self.eat(TokenKind::Comma) {
                break;
            }
        }
        let body = self.block()?;
        Ok(Expr {
            span: start.to(body.span),
            kind: ExprKind::Functional {
                operation,
                operation_name,
                receiver,
                args,
                bindings,
                body,
            },
        })
    }

    // ===== binary operators ==================================================

    /// `logic_or` in the grammar: the whole binary-operator part of an
    /// expression, i.e. everything below the functional suffix.
    ///
    /// The grammar spells the binary operators as a ladder of twelve levels
    /// (`logic_or` ... `factor`). Parsing them with one function per level
    /// would push about thirty stack frames for every parenthesised
    /// sub-expression, so they are parsed here by precedence climbing over
    /// the same table ([`LEVELS`]): identical trees, a few frames per
    /// nesting level.
    pub(super) fn logic_or(&mut self) -> PResult<Expr> {
        self.binary(0)
    }

    /// Parses operators of level `min` (index into [`LEVELS`]) and tighter.
    fn binary(&mut self, min: usize) -> PResult<Expr> {
        let mut left = self.unary()?;
        while matches!(self.peek_kind(), TokenKind::Matches | TokenKind::NotMatches) {
            left = self.regex_match(left)?;
        }
        while let Some((level, operator)) = self.operator_here() {
            if self.selector_depth == Some(self.depth) && matches!(operator, Operator::Range { .. }) {
                break; // #1599: the subscript owns this range delimiter.
            }
            if level < min {
                break;
            }
            // #1568: `in` takes no part in a chain with `==`, `!=` or another `in`.
            if let Some(message) = membership_chain(&operator, &left) {
                return Err(self.error_here(message));
            }
            // #1536: a chain of comparisons goes one way.
            if let (Operator::Binary(op), ExprKind::Binary { op: before, .. }) = (&operator, &left.kind)
                && let (Some(ascends), Some(before)) = (op.ascends(), before.ascends())
                && ascends != before
            {
                return Err(self.error_here("A chain of comparisons goes one way: < and <= together, or > and >=."));
            }
            self.advance();
            let op_span = self.previous().span;
            // #1603: `a..` with no end, in a case pattern only.
            if let Operator::Range { inclusive } = operator
                && self.case_patterns
                && self.pattern_ends()
            {
                return self.open_above(left, inclusive, op_span);
            }
            // Left associativity: the right operand only takes operators
            // that bind strictly tighter.
            let right = self.binary(level + 1)?;
            let span = left.span.to(right.span);
            if let (Operator::Binary(BinaryOp::Add), ExprKind::RegexMatch { subject, literal, .. }) = (&operator, &right.kind)
                && literal.command == RegexCommand::Match
                && !literal.gives_text()
            {
                return Err(self.regex_of_sum(left.span.to(subject.span), right.span));
            }
            left = Expr {
                span,
                kind: match operator {
                    Operator::Binary(op) => ExprKind::Binary {
                        op,
                        op_span,
                        left: Box::new(left),
                        right: Box::new(right),
                    },
                    Operator::StreamWrite => ExprKind::StreamWrite {
                        op_span,
                        sink: Box::new(left),
                        source: Box::new(right),
                    },
                    Operator::Membership => ExprKind::Membership {
                        op_span,
                        value: Box::new(left),
                        collection: Box::new(right),
                    },
                    Operator::Range { inclusive } => ExprKind::Range {
                        inclusive,
                        op_span,
                        start: Box::new(left),
                        end: Box::new(right),
                    },
                },
            };
            if LEVELS[level].chaining == Chaining::Single
                && self.operator_here().is_some_and(|(next, _)| next == level)
            {
                return Err(self.error_here("Range expressions cannot be chained."));
            }
        }
        Ok(left)
    }

    /// The binary operator at the cursor and its level: a token of [`LEVELS`], or the contextual word `in`
    /// (#1568) on the level of `==`, so a name `in` stays a name everywhere an operator cannot stand.
    fn operator_here(&self) -> Option<(usize, Operator)> {
        let token = self.peek();
        if token.kind == TokenKind::Identifier && self.text_of(token.span) == "in" {
            return binary_operator(TokenKind::EqualEqual).map(|(level, _)| (level, Operator::Membership));
        }
        binary_operator(token.kind)
    }

    /// `=~` or `!~` and the regex after it (#1546).
    fn regex_match(&mut self, subject: Expr) -> PResult<Expr> {
        let operator = self.advance();
        let negated = operator.kind == TokenKind::NotMatches;
        let sign = if negated { "!~" } else { "=~" };
        if let ExprKind::Unary { op, op_span, operand } = &subject.kind {
            let inner = self.text_of(operand.span).to_string();
            let mut error = format!("\"{}\" takes only what stands before \"{sign}\".", op.symbol());
            let mut fix = None;
            if *op == UnaryOp::Not && !negated && self.peek_kind() == TokenKind::Regex {
                let end = self.peek().span;
                let mended = format!("{inner} !~ {}", self.text_of(end));
                error.push_str(&format!(" A text that does not match is found with \"!~\". Write: {mended}"));
                fix = Some((op_span.to(end), mended));
            }
            return Err(self.regex_error(&operator, error, fix));
        }
        let token = self.advance();
        let literal = match &token.value {
            Some(TokenValue::Regex(literal)) => literal.clone(),
            _ => return Err(self.no_regex(&operator, &token, subject.span)),
        };
        let wrong = match (literal.command, negated) {
            (RegexCommand::Quote, _) => Some((format!("After \"{sign}\" comes m/…/; qr/…/ makes a Regex to keep."), literal.as_match())),
            (RegexCommand::Substitute, true) => Some(("\"!~\" asks whether nothing matches; a replacement takes \"=~\".".to_string(), String::new())),
            (RegexCommand::Match, true) if literal.flags.global() => {
                Some(("\"!~\" asks whether nothing matches, so the flag \"g\" has no use.".to_string(), literal.without_flag('g')))
            }
            _ => None,
        };
        if let Some((message, text)) = wrong {
            let (span, text) = if text.is_empty() { (operator.span, "=~".to_string()) } else { (token.span, text) };
            let shown = format!("{message} Write: {text}");
            return Err(self.regex_error(&token, shown, Some((span, text))));
        }
        Ok(Expr {
            span: subject.span.to(token.span),
            kind: ExprKind::RegexMatch { negated, op_span: operator.span, subject: Box::new(subject), literal },
        })
    }

    fn regex_error(&self, at: &Token, message: String, fix: Option<(Span, String)>) -> Diagnostic {
        self.error_at(at, &message).fixed_by(fix.map(|(span, text)| Fix { span, text }))
    }

    /// `first + last =~ m/…/`: the match takes only `last`.
    fn regex_of_sum(&self, sum: Span, matched: Span) -> Diagnostic {
        let text = format!("({})", self.text_of(sum));
        let message = format!("\"=~\" binds tighter than \"+\" and takes only the last text. Write: {text}{}", &self.text_of(sum.to(matched))[sum.range().len()..]);
        let found = crate::diagnostics::Found::Token(self.text_of(matched).to_string());
        Diagnostic::syntax(message, matched, found).fixed_by(Some(Fix { span: sum, text }))
    }

    /// Something else than a regex after `=~`.
    fn no_regex(&self, operator: &Token, token: &Token, subject: Span) -> Diagnostic {
        let negated = operator.kind == TokenKind::NotMatches;
        let sign = if negated { "!~" } else { "=~" };
        if let Some(TokenValue::Str(text)) = &token.value
            && let Some(pattern) = crate::syntax::regex::quoted_pattern(&text.value)
        {
            let message = format!("After \"{sign}\" comes a regex, not a string. Write: {pattern}");
            return self.regex_error(token, message, Some((token.span, pattern)));
        }
        if self.is_name_token(token) {
            let name = self.lexeme(token);
            let not = if negated { "!" } else { "" };
            let text = format!("{not}{name}.found({})", self.text_of(subject));
            let message = format!("After \"{sign}\" comes a regex written there: m/…/. A Regex in a variable is asked itself. Write: {text}");
            return self.regex_error(token, message, Some((subject.to(token.span), text)));
        }
        if operator.kind == TokenKind::Matches && matches!(token.kind, TokenKind::Int | TokenKind::LeftParen) {
            let message = "\"=~\" matches a text against a regex: text =~ m/…/. To assign a value with \"~\", put a space between them. Write: = ~";
            return self.regex_error(operator, message.into(), Some((operator.span, "= ~".into())));
        }
        self.regex_error(token, format!("After \"{sign}\" comes a regex: m/…/ looks for a match, s/…/…/ replaces."), None)
    }

    // ===== prefix forms ======================================================

    /// Does the case pattern end here (#1603): the token after an open interval `a..`?
    fn pattern_ends(&self) -> bool {
        matches!(
            self.peek_kind(),
            TokenKind::Colon | TokenKind::LeftBrace | TokenKind::If | TokenKind::Comma | TokenKind::RightParen | TokenKind::RightBracket
        )
    }

    /// `a..`, an interval open above (#1603); `a..=` lacks its last value. Kept out of [`Self::binary`] so the
    /// recursive frame stays small.
    #[inline(never)]
    fn open_above(&mut self, left: Expr, inclusive: bool, op_span: Span) -> PResult<Expr> {
        if inclusive {
            return Err(self.error_at_span(op_span, "An interval `a..=` needs its last value: write `a..=b`, or `a..` for every value from `a` on."));
        }
        let span = left.span.to(op_span);
        Ok(Expr { span, kind: ExprKind::Interval { inclusive, op_span, start: Some(Box::new(left)), end: None } })
    }

    /// `..b` and `..=b`, intervals open below (#1603), after the operator. Kept out of [`Self::unary`] so the
    /// recursive frame stays small.
    #[inline(never)]
    fn open_below(&mut self) -> PResult<Expr> {
        let inclusive = self.advance().kind == TokenKind::DotDotEqual;
        let op_span = self.previous().span;
        if self.pattern_ends() {
            return Err(self.error_at_span(op_span, "An interval needs at least one bound: `..b`, `..=b` or `a..`; for any value write `_`."));
        }
        let level = LEVELS.iter().position(|level| level.chaining == Chaining::Single).expect("the range level");
        let end = self.binary(level + 1)?;
        if binary_operator(self.peek_kind()).is_some_and(|(next, _)| next == level) {
            return Err(self.error_here("Range expressions cannot be chained."));
        }
        let span = op_span.to(end.span);
        Ok(Expr { span, kind: ExprKind::Interval { inclusive, op_span, start: None, end: Some(Box::new(end)) } })
    }

    /// Prefix forms. Each prefix operator recurses through [`Self::operand`],
    /// which counts against the nesting limit (`- - - x` is three levels).
    fn unary(&mut self) -> PResult<Expr> {
        let start = self.peek().span;
        // #1603: `..b` and `..=b` in a case pattern only.
        if self.case_patterns && matches!(self.peek_kind(), TokenKind::DotDot | TokenKind::DotDotEqual) {
            return self.open_below();
        }
        if self.metaoperator_follows() {
            return self.metaoperator();
        }
        if self.check(TokenKind::At) && is_metaoperator_token(self.nth(1).kind) {
            return self.obsolete_prefix_metaoperator();
        }
        let op = match self.peek_kind() {
            TokenKind::Bang => Some(UnaryOp::Not),
            TokenKind::Minus => Some(UnaryOp::Negate),
            TokenKind::Tilde => Some(UnaryOp::BitNot),
            _ => None,
        };
        if let Some(op) = op {
            self.advance();
            let operand = self.operand()?;
            return Ok(Expr {
                span: start.to(operand.span),
                kind: ExprKind::Unary {
                    op,
                    op_span: start,
                    operand: Box::new(operand),
                },
            });
        }
        if self.check(TokenKind::Amp) {
            return Err(self.error_here(
                "Constructor projections have been removed; use Type(args).method().",
            ));
        }
        if self.eat(TokenKind::Await) {
            let value = self.operand()?;
            return Ok(Expr {
                span: start.to(value.span),
                kind: ExprKind::Await {
                    value: Box::new(value),
                },
            });
        }
        // `spawn(`, written without a space, is an ordinary call of an action
        // labelled `spawn` (for example the native `runtime/process` action);
        // `spawn expr` is the task operator and requires a call operand, which
        // may be parenthesised: `spawn (f())` (#987).
        if self.check(TokenKind::Spawn)
            && self.check_next(TokenKind::LeftParen)
            && self.peek().span.end == self.nth(1).span.start
        {
            return self.postfix();
        }
        if self.eat(TokenKind::Spawn) {
            return self.spawn_expression(start);
        }
        if self.eat(TokenKind::Panic) {
            let value = self.panic_value()?;
            return Ok(Expr {
                span: start.to(value.span),
                kind: ExprKind::Panic {
                    value: Box::new(value),
                },
            });
        }
        if self.starts_named_projection() {
            return Err(self.error_here(
                "Constructor projections have been removed; use Type(args).method().",
            ));
        }
        self.postfix()
    }

    /// `[op]` before a collection (#1661), where a prefix expression may begin. An operator alone between brackets
    /// is never an array literal, so three tokens decide; `[< =]` is four, seen only to be refused.
    fn metaoperator_follows(&self) -> bool {
        self.check(TokenKind::LeftBracket)
            && (is_metaoperator_token(self.nth(1).kind) && self.nth(2).kind == TokenKind::RightBracket
                || self.split_comparison(1))
    }

    /// `< =` or `> =` at token `offset`, closed by `]`: a comparison metaoperator written apart.
    fn split_comparison(&self, offset: usize) -> bool {
        matches!(self.nth(offset).kind, TokenKind::Less | TokenKind::Greater)
            && self.nth(offset + 1).kind == TokenKind::Equal
            && self.nth(offset + 2).kind == TokenKind::RightBracket
    }

    // Keep the collection operand and diagnostic construction off the recursive unary frame.
    #[cfg_attr(debug_assertions, inline(never))]
    fn metaoperator(&mut self) -> PResult<Expr> {
        let open = self.advance().span;
        let (token, close) = (self.advance(), self.advance());
        if close.kind != TokenKind::RightBracket {
            let written = open.to(self.advance().span);
            return Err(self.loose_metaoperator(written, &format!("{}=", self.text_of(token.span))));
        }
        let written = open.to(close.span);
        let Some(op) = collection_operator(token.kind) else {
            let message = format!("Unsupported collection metaoperator `[{}]`.", self.text_of(token.span));
            return Err(self.error_at_span(written, &message));
        };
        if open.end != token.span.start || token.span.end != close.span.start {
            return Err(self.loose_metaoperator(written, op.symbol()));
        }
        if self.operand_is_missing() {
            let message = format!("Expected a collection expression after `[{}]`.", op.symbol());
            return Err(self.error_at_span(written, &message));
        }
        let collection = self.metaoperator_operand()?;
        Ok(Expr {
            span: open.to(collection.span),
            kind: ExprKind::Reduce { collection: Box::new(collection), op, op_span: token.span },
        })
    }

    /// The collection after a metaoperator. At this unary level `else` belongs to the reduction. Nested
    /// expressions clear the flag, so an explicitly grouped index fallback still works.
    fn metaoperator_operand(&mut self) -> PResult<Expr> {
        let enclosing = std::mem::replace(&mut self.confirm_condition, true);
        let collection = self.operand();
        self.confirm_condition = enclosing;
        collection
    }

    /// Does the expression end here, right after a metaoperator?
    fn operand_is_missing(&self) -> bool {
        matches!(
            self.peek_kind(),
            TokenKind::Semicolon | TokenKind::Comma | TokenKind::Colon | TokenKind::RightParen | TokenKind::RightBracket
                | TokenKind::LeftBrace | TokenKind::RightBrace | TokenKind::Else | TokenKind::Eof
        )
    }

    /// `[ + ]` or `[< =]`: the brackets and the operator are one unit.
    fn loose_metaoperator(&self, written: Span, op: &str) -> Diagnostic {
        let message = format!("A collection metaoperator is one unit, with nothing inside the brackets but the operator. Write `[{op}]`.");
        let fix = self.without_comment(written).then(|| Fix { span: written, text: format!("[{op}]") });
        self.error_at_span(written, &message).fixed_by(fix)
    }

    /// Would replacing the tokens of `span` lose no comment? Tokens carry none, so compare what they cover.
    fn without_comment(&self, span: Span) -> bool {
        let text = self.text_of(span);
        !text.contains("//") && !text.contains("/*")
    }

    /// `@+ xs`, the syntax of #1619: refused, with the bracket form as the fix. Only the operator is replaced, so
    /// the operand keeps its grouping and comments.
    #[cfg_attr(debug_assertions, inline(never))]
    fn obsolete_prefix_metaoperator(&mut self) -> PResult<Expr> {
        let at = self.advance().span;
        let token = self.advance();
        let written = at.to(token.span);
        let Some(op) = collection_operator(token.kind) else {
            let message = format!("Unsupported collection metaoperator `@{}`.", self.text_of(token.span));
            return Err(self.error_at_span(written, &message));
        };
        let op = op.symbol();
        let operand = if self.operand_is_missing() {
            String::new()
        } else {
            let collection = self.metaoperator_operand()?;
            format!(" {}", self.operand_shown(collection.span))
        };
        let message = format!(
            "Collection metaoperators use bracketed prefix notation. Write `[{op}]{operand}` instead of `@{op}{operand}`."
        );
        let spaced = self.text[written.end as usize..].starts_with(char::is_whitespace);
        let text = format!("[{op}]{}", if spaced { "" } else { " " });
        let fix = self.without_comment(written).then_some(Fix { span: written, text });
        Err(self.error_at_span(written, &message).fixed_by(fix))
    }

    /// `xs[+]`, the syntax of #1571, after its `[`: refused, with the prefix form as the fix.
    #[cfg_attr(debug_assertions, inline(never))]
    fn obsolete_postfix_metaoperator(&mut self, collection: &Expr) -> Diagnostic {
        let open = self.previous().span;
        let (token, close) = (self.advance(), self.advance().span);
        let written = open.to(close);
        let Some(op) = collection_operator(token.kind) else {
            let message = format!(
                "Unsupported collection metaoperator `[{}]`. Collection metaoperators stand before the collection: `[+] numbers`.",
                self.text_of(token.span)
            );
            return self.error_at_span(written, &message);
        };
        let op = op.symbol();
        // `a [+] b`: the operator has an operand of its own, so what is missing is before it.
        if self.operand_follows() {
            let message = format!(
                "A collection metaoperator begins an expression: put an operator or \";\" before `[{op}]`."
            );
            return self.error_at_span(written, &message);
        }
        let shown = self.operand_shown(collection.span);
        let message = format!(
            "Collection metaoperators use bracketed prefix notation. Write `[{op}] {shown}` instead of `{shown}[{op}]`."
        );
        // What stands between the collection and the bracket is a comment or space.
        let between = self.text_of(Span::new(collection.span.end, open.start));
        let between = if between.trim().is_empty() { "" } else { between };
        let mended = format!("[{op}] {}{between}", self.text_of(collection.span));
        // A postfix form took the reduction and would now take the collection.
        let chained = matches!(self.peek_kind(), TokenKind::Dot | TokenKind::DoubleColon | TokenKind::Ellipsis);
        let span = collection.span.to(close);
        let text = if chained { format!("({mended})") } else { mended };
        let fix = self.without_comment(written).then_some(Fix { span, text });
        self.error_at_span(span, &message).fixed_by(fix)
    }

    /// Does an operand of its own follow `[+]`? A reduction is neither called nor indexed, so `(` and `[` start one.
    fn operand_follows(&self) -> bool {
        match self.peek_kind() {
            TokenKind::Identifier => self.text_of(self.peek().span) != "in",
            TokenKind::Int | TokenKind::Float | TokenKind::String | TokenKind::Char | TokenKind::SelfKw
            | TokenKind::Dollar | TokenKind::At | TokenKind::WordList | TokenKind::LeftParen | TokenKind::LeftBracket => true,
            _ => false,
        }
    }

    /// The operand as a message quotes it: its text, or `…` when that takes more than a short line.
    fn operand_shown(&self, span: Span) -> &str {
        let text = self.text_of(span);
        if text.contains('\n') || text.chars().count() > 60 { "…" } else { text }
    }

    // #1614: this less common prefix carries a token and an expression;
    // keep its locals out of every recursive unary frame in debug builds.
    #[cfg_attr(debug_assertions, inline(never))]
    fn spawn_expression(&mut self, start: Span) -> PResult<Expr> {
        let keyword = self.previous().clone();
        let call = self.operand()?;
        let mut inner = &call;
        while let ExprKind::Grouping(grouped) = &inner.kind {
            inner = grouped;
        }
        if !matches!(
            inner.kind,
            ExprKind::Call { .. } | ExprKind::ArrayCast { .. }
        ) {
            return Err(self.error_at(&keyword, "spawn requires an action call"));
        }
        Ok(Expr {
            span: start.to(call.span),
            kind: ExprKind::Spawn {
                call: Box::new(call),
            },
        })
    }

    /// The operand of a prefix operator: one more `unary`, one level deeper.
    fn operand(&mut self) -> PResult<Expr> {
        self.nested(Self::unary)
    }

    /// The operand of `panic`, which is a full expression. The bare
    /// `panic;` is a removed rethrow form.
    pub(super) fn panic_value(&mut self) -> PResult<Expr> {
        if self.check(TokenKind::Semicolon) {
            let keyword = self.previous().clone();
            return Err(self.error_at(
                &keyword,
                "\"panic;\" is not supported; use \"throw;\" to rethrow.",
            ));
        }
        self.expression()
    }

    /// `prefix Type(` or `prefix module.Type(` where `prefix` is a
    /// lower-case identifier: a named constructor projection.
    fn starts_named_projection(&self) -> bool {
        if !self.check(TokenKind::Identifier) || !is_lower_word(self.lexeme(self.peek())) {
            return false;
        }
        if self.pos + 2 >= self.tokens.len() {
            return false;
        }
        let target = &self.tokens[self.pos + 1];
        if self.is_name_token(target)
            && is_type_word(self.lexeme(target))
            && self.tokens[self.pos + 2].kind == TokenKind::LeftParen
        {
            return true;
        }
        if self.pos + 4 >= self.tokens.len() {
            return false;
        }
        let object = &self.tokens[self.pos + 3];
        self.is_name_token(target)
            && is_lower_word(self.lexeme(target))
            && self.tokens[self.pos + 2].kind == TokenKind::Dot
            && self.is_name_token(object)
            && is_type_word(self.lexeme(object))
            && self.tokens[self.pos + 4].kind == TokenKind::LeftParen
    }

    // ===== postfix ===========================================================

    fn postfix(&mut self) -> PResult<Expr> {
        let primary = self.primary()?;
        self.finish_postfix(primary)
    }

    /// Calls, member access, cap selection, indexing and unpack chain left to
    /// right from one primary expression.
    fn finish_postfix(&mut self, mut expr: Expr) -> PResult<Expr> {
        loop {
            if self.eat(TokenKind::DoubleColon) {
                let name = self.consume_name("Expect selection name after \"::\".")?;
                let span = expr.span.to(name.span);
                // Inside `shows Owner::Name { }`, `Owner::field` reads a private
                // field of the owner rather than selecting a cap.
                let owner_field = match (&expr.kind, &self.external_cap_owner) {
                    (ExprKind::Name(owner), Some(cap_owner)) if owner.text == *cap_owner => {
                        Some(owner.clone())
                    }
                    _ => None,
                };
                expr = Expr {
                    span,
                    kind: match owner_field {
                        Some(owner) => ExprKind::OwnerField { owner, name },
                        None => ExprKind::Select {
                            object: Box::new(expr),
                            name,
                        },
                    },
                };
                continue;
            }
            if self.eat(TokenKind::LeftParen) {
                expr = self.finish_call(expr)?;
                if self.functional_follows(&expr)? {
                    expr = self.finish_functional(expr)?;
                }
                continue;
            }
            // The removed `Type:(args)` projection: a bare type name before
            // `:(`. Anything else followed by `: (` is a map key and its value
            // (`["b": (2 + 3) * 2]`, `[x: (2)]`, #263), and so is a constant
            // key, which is all capitals where a type name is not.
            if self.check(TokenKind::Colon)
                && self.check_next(TokenKind::LeftParen)
                && !self.starts_anonymous_action(self.pos + 1)
                && matches!(&expr.kind, ExprKind::Name(name) if is_projected_type_name(&name.text))
            {
                return Err(self.error_here(
                    "Constructor projections have been removed; use Type(args).method().",
                ));
            }
            if self.eat(TokenKind::Dot) {
                if self.check(TokenKind::Case)
                    && matches!(&expr.kind, ExprKind::Name(test) if test.text == "test")
                    && self.check_next(TokenKind::LeftParen)
                {
                    self.advance();
                    expr = self.test_case(expr.span)?;
                    continue;
                }
                let name = self.consume_member_name("Expect property name after \".\".")?;
                if name.text == "throws"
                    && matches!(&expr.kind, ExprKind::Name(test) if test.text == "test")
                    && self.check(TokenKind::LeftParen)
                {
                    expr = self.test_throws(expr.span)?;
                    continue;
                }
                expr = Expr {
                    span: expr.span.to(name.span),
                    kind: ExprKind::Get {
                        object: Box::new(expr),
                        name,
                    },
                };
                continue;
            }
            if self.eat(TokenKind::LeftBracket) {
                // An operator alone is no index: the metaoperator stands before its collection (#1619, #1661).
                if self.check_next(TokenKind::RightBracket) && is_metaoperator_token(self.peek_kind()) {
                    return Err(self.obsolete_postfix_metaoperator(&expr));
                }
                // #1599: ranges here describe spans, not arrays of indices.
                let mut selectors = self.array_selectors()?;
                let close = self.consume(
                    TokenKind::RightBracket,
                    "Expect \"]\" after index expression.",
                )?;
                // In a `confirm` condition the `else` is the confirm's (#521).
                // `else:` is a compact `if`'s (#921), never the index's fallback.
                let fallback = if !self.confirm_condition
                    && self.check(TokenKind::Else)
                    && self.nth(1).kind != TokenKind::Colon
                    && !self.let_exit_follows()
                    && self.eat(TokenKind::Else)
                {
                    Some(Box::new(self.fallback()?))
                } else {
                    None
                };
                let end = fallback.as_ref().map_or(close.span, |value| value.span);
                expr = Expr {
                    span: expr.span.to(end),
                    kind: if selectors.len() == 1 && matches!(selectors[0], crate::syntax::ast::Selector::Index(_)) {
                        let crate::syntax::ast::Selector::Index(index) = selectors.pop().unwrap() else { unreachable!() };
                        ExprKind::Index { object: Box::new(expr), index: Box::new(index), fallback }
                    } else {
                        ExprKind::ArraySelection { object: Box::new(expr), selectors, fallback }
                    },
                };
                continue;
            }
            if self.eat(TokenKind::Ellipsis) {
                let ellipsis = self.previous().span;
                expr = Expr {
                    span: expr.span.to(ellipsis),
                    kind: ExprKind::Unpack {
                        operand: Box::new(expr),
                    },
                };
                continue;
            }
            return Ok(expr);
        }
    }

    /// `test.throws(Type) { … }` (#216) after `test.throws`: the block must
    /// throw a `Type`, whose value is the expression's. It is written as the
    /// `try` it means — the block, then a panic that fails the test, under a
    /// `catch` of `Type` that yields the error — so checking and every engine
    /// treat it as one. The binding's name cannot be written in source.
    fn test_throws(&mut self, start: Span) -> PResult<Expr> {
        self.consume(TokenKind::LeftParen, "Expect \"(\" after test.throws.")?;
        let ty = self.type_expr()?;
        self.consume(TokenKind::RightParen, "Expect \")\" after the error type of test.throws.")?;
        if !self.check(TokenKind::LeftBrace) {
            return Err(self.error_here("Expect a block after test.throws(Type): test.throws(Type) { … }"));
        }
        let mut body = self.block()?;
        let span = start.to(body.span);
        let expected = format!("test.throws: the block did not throw {}", self.text_of(ty.span));
        let literal = |value: String| Expr {
            kind: ExprKind::Literal(Literal::String(StrLiteral { value, form: StringForm::Quoted })),
            span,
        };
        let panic = Expr { kind: ExprKind::Panic { value: Box::new(literal(expected)) }, span };
        body.stmts.push(Stmt { kind: StmtKind::Expr { expr: panic, condition: None }, span: body.span });
        let caught = Name { text: "test.throws#error".into(), span: ty.span };
        let clause = CatchClause {
            name: Some(caught.clone()),
            types: vec![ty],
            patterns: Vec::new(),
            body: Block {
                stmts: vec![Stmt {
                    kind: StmtKind::Expr { expr: Expr { kind: ExprKind::Name(caught), span }, condition: None },
                    span,
                }],
                span,
            },
            span,
        };
        Ok(Expr { kind: ExprKind::Try(Box::new(TryBody { body, catches: vec![clause], span })), span })
    }

    /// `test.case(name) { … }` (#809): a named sub-case of the running test,
    /// in the test API, as `test.throws` is. It reads as
    ///
    /// ```text
    /// if test.case(name) {
    ///     try { …; test.case#end(); }
    ///     catch test.case#error is Error { test.fail(test.case#error.text()); test.case#end(); }
    /// } else {}
    /// ```
    ///
    /// `test.case` opens the sub-case and says whether to run it (a filter may
    /// leave it out); an error the block throws fails the sub-case, and the
    /// sub-cases after it still run.
    fn test_case(&mut self, start: Span) -> PResult<Expr> {
        self.consume(TokenKind::LeftParen, "Expect \"(\" after test.case.")?;
        let label = self.expression()?;
        self.consume(TokenKind::RightParen, "Expect \")\" after the name of test.case.")?;
        if !self.check(TokenKind::LeftBrace) {
            return Err(self.error_here("Expect a block after test.case(name): test.case(name) { … }"));
        }
        let mut body = self.block()?;
        let span = start.to(body.span);
        let test = || Expr { kind: ExprKind::Name(Name { text: "test".into(), span: start }), span: start };
        let action = |name: &str, args: Vec<Expr>| Expr {
            kind: ExprKind::Call {
                key: None,
                callee: Box::new(Expr {
                    kind: ExprKind::Get { object: Box::new(test()), name: Name { text: name.into(), span: start } },
                    span: start,
                }),
                args: args.into_iter().map(|value| Argument { name: None, span: value.span, value, shorthand: false }).collect(),
            },
            span,
        };
        let statement = |expr: Expr| Stmt { kind: StmtKind::Expr { expr, condition: None }, span };
        body.stmts.push(statement(action("case#end", Vec::new())));
        let caught = Name { text: "test.case#error".into(), span: start };
        let text = Expr {
            kind: ExprKind::Call {
                key: None,
                callee: Box::new(Expr {
                    kind: ExprKind::Get {
                        object: Box::new(Expr { kind: ExprKind::Name(caught.clone()), span }),
                        name: Name { text: "text".into(), span: start },
                    },
                    span,
                }),
                args: Vec::new(),
            },
            span,
        };
        let clause = CatchClause {
            name: Some(caught),
            types: vec![TypeExpr {
                kind: TypeKind::Named { path: vec![Name { text: "Error".into(), span: start }], args: Vec::new() },
                span: start,
            }],
            patterns: Vec::new(),
            body: Block {
                stmts: vec![statement(action("fail", vec![text])), statement(action("case#end", Vec::new()))],
                span,
            },
            span,
        };
        let guarded = Stmt { kind: StmtKind::Try(TryBody { body, catches: vec![clause], span }), span };
        Ok(Expr {
            kind: ExprKind::If {
                condition: Box::new(action("case", vec![label])),
                then_block: Block { stmts: vec![guarded], span },
                else_block: Block { stmts: Vec::new(), span },
            },
            span,
        })
    }

    /// Arguments after `(` up to and including `)`.
    fn finish_call(&mut self, callee: Expr) -> PResult<Expr> {
        // Only variant-shaped calls contain structural subpatterns. Computed value calls
        // parse their arguments as ordinary expressions, including array guards and spreads.
        let patterns = self.case_patterns && Self::pattern_callee(&callee);
        let enclosing = std::mem::replace(&mut self.case_patterns, patterns);
        let key = if self.eat(TokenKind::KeyArrow) {
            let key = self.key_expression()?;
            if self.check(TokenKind::As) {
                return Err(self.error_here("A key binding with as is allowed only in declarations."));
            }
            if !self.check(TokenKind::RightParen) {
                self.consume(TokenKind::Comma, "Expect comma after static key.")?;
            }
            Some(Box::new(key))
        } else { None };
        let args = self.arguments();
        self.case_patterns = enclosing;
        let args = args?;
        let close = self.previous().span;
        Ok(Expr {
            span: callee.span.to(close),
            kind: ExprKind::Call {
                key,
                callee: Box::new(callee),
                args,
            },
        })
    }

    /// Parse the source key separately from the ordinary argument list.
    pub(super) fn key_expression(&mut self) -> PResult<Expr> {
        self.expression()
    }

    fn pattern_callee(callee: &Expr) -> bool {
        fn type_receiver(expr: &Expr) -> bool {
            match &expr.kind {
                ExprKind::Name(name) | ExprKind::Get { name, .. } => is_type_word(&name.text),
                ExprKind::TypeValue(_) => true,
                ExprKind::Grouping(inner) => type_receiver(inner),
                _ => false,
            }
        }
        match &callee.kind {
            ExprKind::ImpliedCase(_) => true,
            ExprKind::Get { object, .. } => type_receiver(object),
            ExprKind::Grouping(inner) => Self::pattern_callee(inner),
            _ => false,
        }
    }

    /// `(arg ("," arg)* ","?)` after the `(`; consumes the `)`.
    fn arguments(&mut self) -> PResult<Vec<Argument>> {
        let mut args = Vec::new();
        if !self.check(TokenKind::RightParen) {
            loop {
                args.push(self.argument()?);
                if !self.eat(TokenKind::Comma) || self.check(TokenKind::RightParen) {
                    break;
                }
            }
        }
        self.consume(TokenKind::RightParen, "Expect \")\" after arguments.")?;
        Ok(args)
    }

    /// `name: expr` or `expr`.
    fn argument(&mut self) -> PResult<Argument> {
        // The removed `Type:(...)` / `Type:{...}` projection syntax.
        if self.check_type_name()
            && self.check_next(TokenKind::Colon)
            && matches!(
                self.nth(2).kind,
                TokenKind::LeftParen | TokenKind::LeftBrace
            )
            && self.pos + 2 < self.tokens.len()
        {
            let colon = self.nth(1).clone();
            return Err(self.error_at(
                &colon,
                "Constructor projections have been removed; use Type(args).method().",
            ));
        }
        if self.check(TokenKind::Colon) {
            return self.shorthand_argument();
        }
        if self.check_name() && self.check_next(TokenKind::Colon) {
            let token = self.advance();
            let name = self.name_of(&token);
            self.consume(TokenKind::Colon, "Expect \":\" after argument name.")?;
            let value = self.expression()?;
            return Ok(Argument {
                span: name.span.to(value.span),
                name: Some(name),
                value,
                shorthand: false,
            });
        }
        let value = self.expression()?;
        Ok(Argument {
            span: value.span,
            name: None,
            value,
            shorthand: false,
        })
    }

    /// `:name`, the shorthand of the named argument `name: name` (#1567), as the shorthand constructor
    /// declaration `Customer(:id)` names its fields. It is one plain name: anything else after the colon
    /// asks for the long form.
    fn shorthand_argument(&mut self) -> PResult<Argument> {
        let colon = self.advance();
        if !self.check_name() {
            return Err(self.error_here(
                "Expect a name after \":\": a shorthand argument is one name, \":name\" for \"name: name\".",
            ));
        }
        if self.peek().span.start != colon.span.end {
            return Err(self.error_here(
                "A shorthand argument is written \":name\", with no space after the colon.",
            ));
        }
        let token = self.advance();
        let name = self.name_of(&token);
        if !self.check(TokenKind::Comma) && !self.check(TokenKind::RightParen) {
            let text = name.text.clone();
            return Err(self.error_here(format!(
                "A shorthand argument is one name; write the named argument \"{text}: expression\" for anything else."
            )));
        }
        Ok(Argument {
            span: colon.span.to(name.span),
            value: Expr {
                span: name.span,
                kind: ExprKind::Name(name.clone()),
            },
            name: Some(name),
            shorthand: true,
        })
    }

    /// `(` at `index` followed by `name is` (or `)`) starts an anonymous
    /// action rather than a grouping.
    fn starts_anonymous_action(&self, index: usize) -> bool {
        index + 2 < self.tokens.len()
            && self.tokens[index].kind == TokenKind::LeftParen
            && (self.tokens[index + 2].kind == TokenKind::Is || Self::group_ends_in_is(&self.tokens, index + 1))
    }

    // ===== primaries =========================================================

    // #1599: restore the subscript scope even when editor recovery follows an error.
    fn array_selectors(&mut self) -> PResult<Vec<crate::syntax::ast::Selector>> {
        self.subscript_depth += 1;
        let result = (|| {
            let mut selectors = Vec::new();
            loop {
                let start_span = self.peek().span;
                let start = if matches!(self.peek_kind(), TokenKind::DotDot | TokenKind::DotDotEqual) {
                    None
                } else { Some(self.selector_bound()?) };
                let selector = if matches!(self.peek_kind(), TokenKind::DotDot | TokenKind::DotDotEqual) {
                    let inclusive = self.advance().kind == TokenKind::DotDotEqual;
                    let end = if matches!(self.peek_kind(), TokenKind::Comma | TokenKind::RightBracket) {
                        if inclusive { return Err(self.error_here("An inclusive array selection requires an end bound.")); }
                        None
                    } else { Some(self.selector_bound()?) };
                    let span = start_span.to(self.previous().span);
                    crate::syntax::ast::Selector::Range { start, end, inclusive, span }
                } else {
                    crate::syntax::ast::Selector::Index(start.expect("a scalar selector"))
                };
                selectors.push(selector);
                if !self.eat(TokenKind::Comma) { break; }
            }
            Ok(selectors)
        })();
        self.subscript_depth -= 1;
        result
    }

    // #1599: only the outer range delimiter belongs to this selector.
    fn selector_bound(&mut self) -> PResult<Expr> {
        let saved = self.selector_depth.replace(self.depth + 1);
        let result = self.expression();
        self.selector_depth = saved;
        result
    }

    /// Primary expressions. Like `statement`, this is a small dispatcher:
    /// grouping recurses into `expression`, so the bulky forms live in
    /// their own functions to keep the recursive frame small.
    fn primary(&mut self) -> PResult<Expr> {
        let start = self.peek().span;
        match self.peek_kind() {
            TokenKind::Hash => {
                if self.subscript_depth == 0 {
                    return Err(self.error_here("`#` is available only inside an array subscript."));
                }
                self.advance();
                Ok(Expr { span: start, kind: ExprKind::LastIndex }) // #1599: binding is checked in analysis.
            }
            TokenKind::At => {
                self.advance();
                self.array_cast(start)
            }
            TokenKind::Try => self.try_expression(start),
            TokenKind::Int
            | TokenKind::Float
            | TokenKind::String
            | TokenKind::Char
            | TokenKind::True
            | TokenKind::False => self.literal(),
            // #1570: binding is resolved by semantic analysis.
            TokenKind::Dollar => {
                self.advance();
                Ok(Expr { span: start, kind: ExprKind::Element })
            }
            TokenKind::SelfKw => {
                self.advance();
                Ok(Expr {
                    span: start,
                    kind: ExprKind::SelfValue,
                })
            }
            TokenKind::Regex => {
                let token = self.advance();
                let Some(TokenValue::Regex(literal)) = token.value else { return Err(self.error_at(&token, "Expect expression.")) };
                Ok(Expr { span: start, kind: ExprKind::Regex(literal) })
            }
            TokenKind::InterpolationStart => self.interpolated_string(),
            TokenKind::WordList => {
                let token = self.advance();
                let Some(TokenValue::Words(words)) = token.value else { return Err(self.error_at(&token, "Expect expression.")) };
                Ok(Expr { span: start, kind: ExprKind::WordList(words) })
            }
            TokenKind::Dot => {
                self.advance();
                if !self.case_patterns {
                    return Err(self.error_at_span(
                        start,
                        "A case written `.name` stands only in a match pattern, where the subject gives its enum; elsewhere write the enum: `Type.name`.",
                    ));
                }
                let name = self.consume_member_name("Expect a case name after \".\".")?;
                Ok(Expr { span: start.to(name.span), kind: ExprKind::ImpliedCase(name) })
            }
            TokenKind::LeftParen => self.parenthesized(start),
            TokenKind::LeftBracket => {
                self.advance();
                if self.case_patterns { self.array_pattern(start) } else { self.bracket_literal(start) }
            }
            TokenKind::Loop => {
                self.advance();
                self.finish_loop(start)
            }
            TokenKind::If => {
                self.advance();
                self.if_expression(start)
            }
            TokenKind::Match => self.match_expression(start),
            // Only before an anonymous action's signature: elsewhere `async(` is a call of a name (#323, #1499).
            TokenKind::Async if self.starts_anonymous_action(self.pos + 1) => {
                self.advance();
                self.advance();
                self.anonymous_action(start, true)
            }
            // `Name<…>` is a type with arguments when what follows `<` parses
            // as type arguments closed by `>`; otherwise `<` compares, as it
            // does for a constant (`LIMIT < x`) and for a binding of any case
            // (`let Count = 2; Count < 3`, #1004). Arguments that parse and
            // close with `>` stay a type, as before: the comparison chain they
            // would also spell, `(A < B) > c`, orders a bool and is never valid.
            // A `>` that is the first half of a shift does not close them:
            // `Count < a >> 2` is `Count < (a >> 2)`, since the type would be
            // followed by the other `>` (#1032).
            _ if (self.check_type_name()
                && is_generic_type_name(self.lexeme(self.peek()))
                && self.check_next(TokenKind::Less))
                || (self.check_name()
                    && self.check_next(TokenKind::Dot)
                    && is_generic_type_name(self.lexeme(self.nth(2)))
                    && self.nth(3).kind == TokenKind::Less) =>
            {
                self.generic_type_or_name()
            }
            _ if self.check_name() => {
                let token = self.advance();
                Ok(Expr {
                    span: token.span,
                    kind: ExprKind::Name(self.name_of(&token)),
                })
            }
            _ => {
                let token = self.peek().clone();
                self.reject_reserved(&token)?;
                if let Some(error) = self.regex_without_text(&token) {
                    return Err(error);
                }
                Err(self.error_here(self.foreign_operator().unwrap_or("Expect expression.")))
            }
        }
    }

    /// #1811. Parse each substitution here with the ordinary expression
    /// parser. Only a colon left over after that expression introduces a
    /// specifier. In particular, a named argument, map or compact if keeps
    /// its own colons. Preserve the spec's spelling, including leading zeroes.
    fn interpolated_string(&mut self) -> PResult<Expr> {
        use TokenKind as K;
        fn arg(value: Expr) -> Argument {
            Argument { span: value.span, name: None, shorthand: false, value }
        }
        fn text(value: String, span: Span) -> Argument {
            let literal = StrLiteral { value, form: StringForm::Quoted };
            arg(Expr { kind: ExprKind::Literal(Literal::String(literal)), span })
        }

        let start = self.advance().span;
        let mut args = Vec::new();
        loop {
            if self.check(K::InterpolationText) {
                let token = self.advance();
                let Some(TokenValue::Str(literal)) = token.value else {
                    return Err(self.error_at(&token, "Expect literal text."));
                };
                args.push(text(literal.value, token.span));
            } else {
                args.push(text(String::new(), Span::empty(self.peek().span.start)));
            }
            if self.eat(K::InterpolationEnd) {
                break;
            }
            self.consume(K::LeftBrace, "Expect a substitution or the closing backtick.")?;
            if matches!(self.peek_kind(), K::RightBrace | K::Colon) {
                return Err(self.error_here("Expect an expression in the interpolation."));
            }
            args.push(arg(self.expression()?));
            let spec = if self.eat(K::Colon) {
                let colon = self.previous().span;
                if self.check(K::RightBrace) {
                    return Err(self.error_at_span(colon, "Expect a format specifier after ':'."));
                }
                while !matches!(self.peek_kind(), K::RightBrace | K::Eof) {
                    if matches!(self.peek_kind(), K::LeftBrace | K::InterpolationStart) {
                        return Err(self.error_here("A format specifier cannot contain a substitution or a string."));
                    }
                    self.advance();
                }
                Span::new(colon.end, self.peek().span.start)
            } else {
                Span::empty(self.peek().span.start)
            };
            args.push(text(self.text_of(spec).to_owned(), spec));
            self.consume(K::RightBrace, "Expect '}' after the interpolation expression or format specifier.")?;
        }
        let name = Name { text: crate::syntax::INTERPOLATE.into(), span: start };
        let callee = Box::new(Expr { kind: ExprKind::Name(name), span: start });
        Ok(Expr { span: start.to(self.previous().span), kind: ExprKind::Call { callee, args, key: None } })
    }

    // #1614: speculative type parsing must not enlarge every primary frame.
    #[cfg_attr(debug_assertions, inline(never))]
    fn generic_type_or_name(&mut self) -> PResult<Expr> {
        let from = self.pos;
        // Only a token that can start a type is worth a try.
        let first = if self.check_next(TokenKind::Less) { self.nth(2) } else { self.nth(4) };
        let may_start = matches!(
            first.kind,
            TokenKind::At | TokenKind::Percent | TokenKind::LeftParen | TokenKind::Async
        ) || self.is_name_token(first);
        let mark = self.splits.len();
        let parsed = if may_start { self.type_expr().ok() } else { None };
        let parsed = parsed.filter(|_| !self.at_split_shift(mark));
        match parsed {
            Some(ty) => Ok(Expr {
                span: ty.span,
                kind: ExprKind::TypeValue(ty),
            }),
            None => {
                self.pos = from;
                self.unsplit_since(mark);
                let token = self.advance();
                Ok(Expr {
                    span: token.span,
                    kind: ExprKind::Name(self.name_of(&token)),
                })
            }
        }
    }

    /// `line == m/a/`, `line.split(/,/)`: slashes around a pattern read as divisions.
    fn regex_without_text(&self, here: &Token) -> Option<Diagnostic> {
        let line = self.text[..here.span.start as usize].rfind('\n').map_or(0, |at| at + 1);
        let start = if here.kind == TokenKind::Slash {
            here.span.start
        } else {
            let on_line = self.tokens[..self.pos].iter().rposition(|token| (token.span.start as usize) < line).map_or(0, |at| at + 1);
            let mut pairs = self.tokens[on_line..self.pos].windows(2);
            let closed = self.pos > 0 && self.previous().kind == TokenKind::Slash;
            let command = pairs.find(|pair| {
                matches!(self.lexeme(&pair[0]), "m" | "s") && pair[1].kind == TokenKind::Slash && pair[0].span.end == pair[1].span.start
            });
            command.filter(|_| closed)?[0].span.start
        };
        let found = crate::syntax::regex::without_text(self.text, start as usize);
        if here.kind == TokenKind::Slash && found.fix.is_none() {
            return None;
        }
        let shown = found.fix.as_ref().map(|(_, text)| format!(" Write: {text}")).unwrap_or_default();
        let error = self.error_at_span(found.span, &format!("{}{shown}", found.message));
        Some(error.fixed_by(found.fix.map(|(span, text)| Fix { span, text })))
    }

    /// `x += 1`, `x++` and `x--` stop here with an operator and no right
    /// operand; name what Okkama writes instead (#256).
    fn foreign_operator(&self) -> Option<&'static str> {
        use TokenKind::{
            Amp, Caret, Equal, Minus, Percent, Pipe, Plus, ShiftLeft, ShiftRight, ShiftUnsigned,
            Slash, Star,
        };
        const STEP: &str =
            "Okkama has no `++` or `--`: a name is bound once; bind a new name, or use `reduce` or a successor.";
        let (before, here) = (self.previous(), self.peek());
        // `x--` reads as `x - -` and stops after the unary minus.
        if self.pos >= 2 {
            let first = &self.tokens[self.pos - 2];
            if first.kind == Minus && before.kind == Minus && first.span.end == before.span.start {
                return Some(STEP);
            }
        }
        if self.pos == 0 || before.span.end != here.span.start {
            return None;
        }
        match (before.kind, here.kind) {
            (Plus, Plus) | (Minus, Minus) => Some(STEP),
            (
                Plus | Minus | Star | Slash | Percent | Amp | Pipe | Caret | ShiftLeft | ShiftRight
                | ShiftUnsigned,
                Equal,
            ) => Some(
                "Okkama has no compound assignment: a name is bound once; bind a new name, or use `reduce` or a successor.",
            ),
            _ => None,
        }
    }

    fn literal(&mut self) -> PResult<Expr> {
        let token = self.advance();
        let literal = match token.kind {
            TokenKind::True => Literal::Bool(true),
            TokenKind::False => Literal::Bool(false),
            _ => match token.value {
                Some(TokenValue::Int(value)) => Literal::Int(value),
                Some(TokenValue::Float(value)) => Literal::Float(*value),
                Some(TokenValue::Str(value)) => Literal::String(value),
                Some(TokenValue::Char(value)) => Literal::Char(value),
                // Literal tokens always carry a value, and a regex is no literal here; stay total anyway.
                Some(TokenValue::Regex(_) | TokenValue::Words(_)) | None => {
                    return Err(self.error_at(&token, "Expect expression."));
                }
            },
        };
        Ok(Expr {
            span: token.span,
            kind: ExprKind::Literal(literal),
        })
    }

    /// `try?` / `try!`: the mark is written without a space after `try`.
    pub(super) fn try_mark_follows(&self) -> bool {
        self.check(TokenKind::Try)
            && matches!(self.nth(1).kind, TokenKind::Question | TokenKind::Bang)
            && self.peek().span.end == self.nth(1).span.start
    }

    fn try_expression(&mut self, start: Span) -> PResult<Expr> {
        if self.try_mark_follows() {
            self.advance();
            let force = self.advance().kind == TokenKind::Bang;
            // The mark covers the whole operand to its right, up to `else`.
            // Like every prefix, it parses its operand one nesting level
            // deeper, so a `try? try? …` chain meets the limit (#977).
            let value = self.nested(Self::logic_or)?;
            return Ok(Expr {
                span: start.to(value.span),
                kind: ExprKind::TryMark {
                    force,
                    value: Box::new(value),
                },
            });
        }
        self.advance();
        let body = self.finish_try(start)?;
        Ok(Expr {
            span: body.span,
            kind: ExprKind::Try(Box::new(body)),
        })
    }

    fn match_expression(&mut self, start: Span) -> PResult<Expr> {
        self.advance();
        let body = self.finish_match(start)?;
        Ok(Expr {
            span: body.span,
            kind: ExprKind::Match(Box::new(body)),
        })
    }

    /// `(` starts a grouping or, when followed by `)` or `name is`, an
    /// anonymous action.
    fn parenthesized(&mut self, start: Span) -> PResult<Expr> {
        self.advance();
        if self.check(TokenKind::RightParen)
            || self.nth(1).kind == TokenKind::Is
            || Self::group_ends_in_is(&self.tokens, self.pos)
        {
            return self.anonymous_action(start, false);
        }
        let inner = self.expression()?;
        let close = self.consume(TokenKind::RightParen, "Expect \")\" after expression.")?;
        Ok(Expr {
            span: start.to(close.span),
            kind: ExprKind::Grouping(Box::new(inner)),
        })
    }

    /// After `@`: `int|float|byte|string (args)`.
    fn array_cast(&mut self, marker: Span) -> PResult<Expr> {
        let target = self.consume_name("Expect primitive cast type after \"@\".")?;
        if !matches!(target.text.as_str(), "int" | "float" | "byte" | "string") {
            return Err(self.error_at_name(
                &target,
                "Array casts support int, float, byte and string only.",
            ));
        }
        self.consume(TokenKind::LeftParen, "Expect \"(\" after array cast type.")?;
        let args = self.arguments()?;
        let close = self.previous().span;
        Ok(Expr {
            span: marker.to(close),
            kind: ExprKind::ArrayCast { target, args },
        })
    }

    /// After `(`: `params? ")" "is" result block`.
    fn anonymous_action(&mut self, start: Span, is_async: bool) -> PResult<Expr> {
        let mut params = Vec::new();
        if !self.check(TokenKind::RightParen) {
            'params: loop {
                for param in self.parameter_group()? {
                if params
                    .iter()
                    .any(|seen: &crate::syntax::ast::Param| seen.name.text == param.name.text)
                {
                    let message = format!(
                        "Anonymous action parameter \"{}\" is declared more than once.",
                        param.name.text
                    );
                    return Err(self.error_at_name(&param.name, &message));
                }
                if param.variadic {
                    return Err(self.error_at_name(
                        &param.name,
                        "Variadic anonymous action parameters are not supported.",
                    ));
                }
                // Defaults exist only on object actions and constructors (#149);
                // an action value is called with every argument (#958).
                if let Some(default) = &param.default {
                    return Err(self.error_at_span(
                        default.span,
                        "Anonymous action parameters cannot declare default values.",
                    ));
                }
                params.push(param);
                }
                if !self.eat(TokenKind::Comma) {
                    break 'params;
                }
                if self.check(TokenKind::RightParen) {
                    return Err(self.error_here("Expect anonymous action parameter after \",\"."));
                }
            }
        }
        self.consume(
            TokenKind::RightParen,
            "Expect \")\" after anonymous action parameters.",
        )?;
        let result_marker = self.consume(
            TokenKind::Is,
            "Anonymous action requires an explicit result: \"is <type>\" or \"is void\".",
        )?;
        let result = match self.result_spec()? {
            ResultSpec::Void(span) => ActionResult::Void(span),
            ResultSpec::Type(ty) => ActionResult::Type(Box::new(ty)),
            ResultSpec::Successor { .. } => {
                return Err(self.error_at(
                    &result_marker,
                    "Anonymous actions cannot declare successor results.",
                ));
            }
        };
        let body = self.block()?;
        Ok(Expr {
            span: start.to(body.span),
            kind: ExprKind::AnonymousAction {
                is_async,
                params,
                result,
                body,
            },
        })
    }

    /// Structural array patterns have their own boundary (#1601), independent of literal guards and maps.
    #[inline(never)]
    fn array_pattern(&mut self, start: Span) -> PResult<Expr> {
        let mut elements = Vec::new();
        let mut rest = false;
        while !self.check(TokenKind::RightBracket) {
            let element = self.expression()?;
            if let ExprKind::Unpack { operand } = &element.kind {
                if !matches!(operand.kind, ExprKind::Name(_)) {
                    return Err(self.error_at_span(element.span, "An array rest pattern is name... or _..."));
                }
                if rest {
                    return Err(self.error_at_span(element.span, "Only one rest pattern is allowed per array level"));
                }
                rest = true;
            }
            elements.push(element);
            if !self.eat(TokenKind::Comma) || self.check(TokenKind::RightBracket) { break; }
        }
        let close = self.consume(TokenKind::RightBracket, "Expect \"]\" after array pattern.")?;
        Ok(Expr { span: start.to(close.span), kind: ExprKind::Array { elements } })
    }

    /// After `[`: `[]`, `[:]`, `[a, b,]` or `[k: v, ...,]`. The first
    /// separator decides between an array and a map.
    fn bracket_literal(&mut self, start: Span) -> PResult<Expr> {
        if self.eat(TokenKind::Colon) {
            let close = self.consume(
                TokenKind::RightBracket,
                "Expect \"]\" after empty map literal.",
            )?;
            return Ok(Expr {
                span: start.to(close.span),
                kind: ExprKind::Map {
                    entries: Vec::new(),
                },
            });
        }
        if self.check(TokenKind::RightBracket) {
            let close = self.advance();
            return Ok(Expr {
                span: start.to(close.span),
                kind: ExprKind::Array {
                    elements: Vec::new(),
                },
            });
        }
        let first = self.expression()?;
        if self.eat(TokenKind::Colon) {
            self.map_literal(start, first)
        } else {
            self.array_literal(start, first)
        }
    }

    // #1614: keep collection tails out of the frame that parses the first
    // element. Debug frames otherwise exhaust 2 MiB before the nesting guard.
    // Optimized builds may inline these helpers as usual.
    #[cfg_attr(debug_assertions, inline(never))]
    fn map_literal(&mut self, start: Span, first: Expr) -> PResult<Expr> {
        let value = self.expression()?;
        let mut entries = vec![self.map_entry(first, value)?];
        while self.eat(TokenKind::Comma) && !self.check(TokenKind::RightBracket) {
            let key = self.expression()?;
            self.consume(TokenKind::Colon, "Expect \":\" after map key.")?;
            let value = self.expression()?;
            entries.push(self.map_entry(key, value)?);
        }
        let close = self.consume(TokenKind::RightBracket, "Expect \"]\" after map literal.")?;
        Ok(Expr {
            span: start.to(close.span),
            kind: ExprKind::Map { entries },
        })
    }

    #[cfg_attr(debug_assertions, inline(never))]
    fn array_literal(&mut self, start: Span, first: Expr) -> PResult<Expr> {
        let mut elements = vec![self.element(first)?];
        while self.eat(TokenKind::Comma) && !self.check(TokenKind::RightBracket) {
            let element = self.expression()?;
            elements.push(self.element(element)?);
        }
        let close = self.consume(TokenKind::RightBracket, "Expect \"]\" after array literal.")?;
        Ok(Expr {
            span: start.to(close.span),
            kind: ExprKind::Array { elements },
        })
    }

    /// An array element, with its guard if `if` follows (#1569).
    fn element(&mut self, value: Expr) -> PResult<Expr> {
        let Some(guard) = self.literal_guard(&value)? else {
            return Ok(value);
        };
        Ok(Expr {
            span: value.span.to(guard.span),
            kind: ExprKind::Guarded {
                value: Box::new(value),
                guard: Box::new(guard),
            },
        })
    }

    /// A map entry, with its guard if `if` follows (#1569).
    fn map_entry(&mut self, key: Expr, value: Expr) -> PResult<MapEntry> {
        let guard = self.literal_guard(&value)?;
        let end = guard.as_ref().map_or(value.span, |guard| guard.span);
        Ok(MapEntry {
            span: key.span.to(end),
            key,
            value,
            guard,
        })
    }

    /// `if condition` after an element or entry of a collection literal. A
    /// conditional value before it is parenthesized, so that
    /// `(if a: x else: y) if c` cannot be read as a guard of `y` alone.
    fn literal_guard(&mut self, value: &Expr) -> PResult<Option<Expr>> {
        if !self.check(TokenKind::If) {
            return Ok(None);
        }
        if matches!(value.kind, ExprKind::If { .. }) {
            return Err(self.error_here(
                "Put a conditional value in parentheses before its guard: \"(if … else …) if condition\".",
            ));
        }
        self.advance();
        Ok(Some(self.expression()?))
    }

    /// After `if` in expression position: `expr block "else" (if_expr |
    /// block)`. An `else if` link is an else block holding the nested `if`
    /// alone and spanning exactly it; the
    /// formatter prints it back as `else if`. Each link counts against the
    /// nesting limit.
    fn if_expression(&mut self, start: Span) -> PResult<Expr> {
        self.nested(|parser| {
            if parser.check(TokenKind::Let) {
                return Err(parser.error_here(
                    "`if let` is a statement, not a value; for a value, match the Maybe or write `maybe else default`.",
                ));
            }
            let condition = parser.expression()?;
            parser.expect_if_body()?;
            if parser.check(TokenKind::Colon) {
                return parser.compact_if(start, condition);
            }
            let then_block = parser.block()?;
            parser.consume(TokenKind::Else, "If expression requires else branch.")?;
            parser.reject_compact_else()?;
            let else_block = if parser.eat(TokenKind::If) {
                let nested_start = parser.previous().span;
                Self::expression_block(parser.if_expression(nested_start)?)
            } else {
                parser.block()?
            };
            Ok(Expr {
                span: start.to(else_block.span),
                kind: ExprKind::If {
                    condition: Box::new(condition),
                    then_block,
                    else_block,
                },
            })
        })
    }
}

impl Parser<'_> {
    /// The compact form after `if condition` (#921): `":" expression "else" ":" expression`. It builds the same
    /// `ExprKind::If` as the block form, each branch a block holding its expression alone and spanning exactly
    /// it, which is how the formatter tells the forms apart. `else` is mandatory, a branch is one expression (no
    /// block), and the forms do not mix. A branch's own fallback needs parentheses: `else:` never starts one.
    pub(super) fn compact_if(&mut self, start: Span, condition: Expr) -> PResult<Expr> {
        self.consume(TokenKind::Colon, "Expect \":\" after the condition of a compact if.")?;
        let then_value = self.compact_branch("if condition:")?;
        // `if c: a else b`: the branch swallowed a fallback; the other branch needs `else:`.
        if let ExprKind::Coalesce { fallback, .. } = &then_value.kind
            && !self.check(TokenKind::Else)
        {
            return Err(self.error_at_span(
                fallback.span,
                "A compact if writes \"else:\" before its other branch; a fallback inside a branch takes parentheses: `if c: (x else y) else: z`.",
            ));
        }
        if !self.check(TokenKind::Else) {
            return Err(self.error_here("A compact if needs an else branch: `if condition: value else: other`."));
        }
        self.advance();
        if !self.check(TokenKind::Colon) {
            return Err(self.error_here(
                "Expect \":\" after \"else\" in a compact if; the forms do not mix: `if c: a else: b` or `if c { a; } else { b; }`.",
            ));
        }
        self.advance();
        let else_value = self.compact_branch("else:")?;
        Ok(Expr {
            span: start.to(else_value.span),
            kind: ExprKind::If {
                condition: Box::new(condition),
                then_block: Self::expression_block(then_value),
                else_block: Self::expression_block(else_value),
            },
        })
    }

    /// One branch of a compact `if`: an expression, never a block.
    fn compact_branch(&mut self, after: &str) -> PResult<Expr> {
        if self.check(TokenKind::LeftBrace) {
            return Err(self.error_here(format!(
                "A compact if takes an expression after \"{after}\", not a block; write blocks as `if c {{ a; }} else {{ b; }}`."
            )));
        }
        self.expression()
    }

    /// After the condition of an `if`: a block or, compact, `:` (#921).
    pub(super) fn expect_if_body(&self) -> PResult<()> {
        if !matches!(self.peek().kind, TokenKind::LeftBrace | TokenKind::Colon) {
            return Err(self.error_here("Expect \"{\" or \":\" after the if condition."));
        }
        Ok(())
    }

    /// After the `else` of a block-form `if`: `else:` belongs to the compact form only.
    pub(super) fn reject_compact_else(&self) -> PResult<()> {
        if self.check(TokenKind::Colon) {
            return Err(self.error_here(
                "A block if takes a block after \"else\"; the forms do not mix: `if c { a; } else { b; }` or `if c: a else: b`.",
            ));
        }
        Ok(())
    }
}

/// What a binary operator builds.
#[derive(Copy, Clone, Debug)]
enum Operator {
    Binary(BinaryOp),
    StreamWrite,
    Range { inclusive: bool },
    /// `in` (#1568), on the level of `==`.
    Membership,
}

/// How operators of one level combine with each other.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Chaining {
    /// `a - b - c` is `(a - b) - c`.
    Left,
    /// At most one operator: `1..2..3` is an error.
    Single,
}

/// One precedence level of the grammar's ladder.
struct Level {
    chaining: Chaining,
    operators: &'static [(TokenKind, Operator)],
}

/// Every binary operator, by precedence level from the loosest to the
/// tightest: the one place that knows token, AST operation, precedence and
/// chaining (#46). A new operator is a new row; a new level a new entry.
const LEVELS: &[Level] = {
    use BinaryOp as B;
    use Chaining::*;
    use Operator::Binary;
    use TokenKind as T;
    &[
        Level { chaining: Left, operators: &[(T::PipePipe, Binary(B::Or))] },
        Level { chaining: Left, operators: &[(T::AmpAmp, Binary(B::And))] },
        Level { chaining: Left, operators: &[(T::StreamWrite, Operator::StreamWrite)] },
        Level { chaining: Left, operators: &[(T::EqualEqual, Binary(B::Equal)), (T::BangEqual, Binary(B::NotEqual))] },
        Level {
            chaining: Single,
            operators: &[
                (T::DotDot, Operator::Range { inclusive: false }),
                (T::DotDotEqual, Operator::Range { inclusive: true }),
            ],
        },
        Level {
            chaining: Left,
            operators: &[
                (T::Less, Binary(B::Less)),
                (T::LessEqual, Binary(B::LessEqual)),
                (T::Greater, Binary(B::Greater)),
                (T::GreaterEqual, Binary(B::GreaterEqual)),
            ],
        },
        Level { chaining: Left, operators: &[(T::Pipe, Binary(B::BitOr))] },
        Level { chaining: Left, operators: &[(T::Caret, Binary(B::BitXor))] },
        Level { chaining: Left, operators: &[(T::Amp, Binary(B::BitAnd))] },
        Level {
            chaining: Left,
            operators: &[
                (T::ShiftLeft, Binary(B::ShiftLeft)),
                (T::ShiftRight, Binary(B::ShiftRight)),
                (T::ShiftUnsigned, Binary(B::ShiftRightUnsigned)),
            ],
        },
        Level { chaining: Left, operators: &[(T::Plus, Binary(B::Add)), (T::Minus, Binary(B::Subtract))] },
        Level {
            chaining: Left,
            operators: &[(T::Star, Binary(B::Multiply)), (T::Slash, Binary(B::Divide)), (T::Percent, Binary(B::Remainder))],
        },
    ]
};

/// A name the removed `Type:(args)` projection could have started with: a
/// type name (`ParsedInt`), not a constant (`LIMIT`).
fn is_projected_type_name(text: &str) -> bool {
    is_generic_type_name(text)
}

/// A type name that `<` may follow with type arguments (`List<int>`): it has a
/// lower-case letter, so a constant (`PI`, `LIMIT`, `E`) is not one (#487).
fn is_generic_type_name(text: &str) -> bool {
    is_type_word(text) && text.contains(|c: char| c.is_ascii_lowercase())
}

/// The level (index into [`LEVELS`]) and operation of a binary operator token.
/// Why `operator` cannot follow `left` (#1568): `in` does not chain with `==`, `!=` or another `in`.
fn membership_chain(operator: &Operator, left: &Expr) -> Option<&'static str> {
    let equality = |kind: &ExprKind| {
        matches!(kind, ExprKind::Binary { op: BinaryOp::Equal | BinaryOp::NotEqual, .. })
    };
    match (operator, &left.kind) {
        (Operator::Membership, ExprKind::Membership { .. }) => {
            Some("`in` does not chain: write (a in b) in c, or test each membership on its own.")
        }
        (Operator::Membership, kind) if equality(kind) => {
            Some("`in` does not chain with == or !=: put the comparison in parentheses, (a == b) in c.")
        }
        (Operator::Binary(BinaryOp::Equal | BinaryOp::NotEqual), ExprKind::Membership { .. }) => {
            Some("`in` does not chain with == or !=: put the membership in parentheses, (a in b) == c.")
        }
        _ => None,
    }
}

/// An operator token that, alone between brackets, can only mean a collection metaoperator, supported or not.
fn is_metaoperator_token(kind: TokenKind) -> bool {
    matches!(kind, TokenKind::Bang | TokenKind::Tilde | TokenKind::StarStar)
        || binary_operator(kind).is_some_and(|(_, operator)| !matches!(operator, Operator::Range { .. }))
}

/// The operator of a collection metaoperator (#1571): it folds the elements or compares adjacent ones.
fn collection_operator(kind: TokenKind) -> Option<BinaryOp> {
    let (_, Operator::Binary(op)) = binary_operator(kind)? else { return None };
    use BinaryOp as B;
    matches!(
        op,
        B::Add | B::Subtract | B::Multiply | B::Divide | B::Remainder | B::BitAnd | B::BitOr | B::BitXor
            | B::Less | B::LessEqual | B::Greater | B::GreaterEqual
    )
    .then_some(op)
}

fn binary_operator(kind: TokenKind) -> Option<(usize, Operator)> {
    LEVELS.iter().enumerate().find_map(|(level, entry)| {
        entry.operators.iter().find(|(token, _)| *token == kind).map(|&(_, operator)| (level, operator))
    })
}
