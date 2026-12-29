//! Blocks and statements.

use super::{PResult, Parser};
use crate::source::Span;
use crate::syntax::ast::{
    Block, CapBinding, CatchClause, ConfirmFallback, ElseBranch, Expr, ExprKind, ForBinding, IfStmt,
    MatchBody, MatchCase, Name, Stmt, StmtKind, TryBody,
};
use crate::syntax::token::{TokenKind, TokenValue};

impl Parser<'_> {
    /// `block = "{" statement* "}"`
    pub(super) fn block(&mut self) -> PResult<Block> {
        self.nested(|parser| {
            let open = parser.consume(TokenKind::LeftBrace, "Expect \"{\" before block.")?;
            parser.finish_block(open.span)
        })
    }

    /// Statements up to and including the closing `}` of a block whose `{`
    /// (at `open`) was already consumed.
    fn finish_block(&mut self, open: Span) -> PResult<Block> {
        let mut stmts = Vec::new();
        while !self.check(TokenKind::RightBrace) && !self.is_at_end() {
            if !self.recovering {
                stmts.push(self.statement()?);
                continue;
            }
            if self.at_line_start() {
                // An unindented line is the next declaration: this block
                // lacks its `}` (recovering parses only).
                return Err(self.error_here("Expect \"}\" after block."));
            }
            let (from, for_source, confirm_condition, owner) =
                (self.pos, self.for_source, self.confirm_condition, self.external_cap_owner.clone());
            match self.statement() {
                Ok(statement) => stmts.push(statement),
                Err(error) => {
                    self.damaged = true;
                    (self.for_source, self.confirm_condition, self.external_cap_owner) =
                        (for_source, confirm_condition, owner);
                    if !self.recover(error) {
                        // The cap is reached and reported: this error only
                        // unwinds the declaration, and is not recorded.
                        return Err(self.error_here("Too many syntax errors."));
                    }
                    self.synchronize_statement(from);
                }
            }
        }
        let close = self.consume(TokenKind::RightBrace, "Expect \"}\" after block.")?;
        Ok(Block {
            stmts,
            span: open.to(close.span),
        })
    }

    /// One statement. Statement keywords are tried first; then the two
    /// assignment-shaped forms; everything else is an expression statement.
    ///
    /// Every form is parsed by its own function so this dispatcher keeps a
    /// small stack frame: blocks nest statements recursively.
    fn statement(&mut self) -> PResult<Stmt> {
        self.reject_native_outside_module()?;
        let start = self.peek().span;
        let kind = match self.peek_kind() {
            TokenKind::Let => self.let_statement(false)?,
            TokenKind::Defer => self.defer_statement()?,
            // Like `if` and `loop`, a statement `try` and `match` take one
            // optional `;` (#302).
            TokenKind::Try if !self.try_mark_follows() => {
                self.advance();
                let statement = self.finish_try(start)?;
                self.eat(TokenKind::Semicolon);
                StmtKind::Try(statement)
            }
            TokenKind::Throw => self.throw_statement()?,
            TokenKind::Return => self.return_statement()?,
            TokenKind::Catch => return Err(self.error_here("\"catch\" must follow a try block.")),
            TokenKind::Finally => return Err(self.error_here("finally is not supported.")),
            TokenKind::Confirm => self.confirm_statement()?,
            TokenKind::Caret => self.successor_assignment()?,
            TokenKind::LeftBrace => self.block_statement()?,
            TokenKind::If => {
                self.advance();
                match self.if_statement_or_compact(start)? {
                    Ok(statement) => {
                        self.eat(TokenKind::Semicolon);
                        StmtKind::If(statement)
                    }
                    // A compact `if` (#921) is an expression: it stands as an expression statement.
                    Err(expr) => {
                        if !self.check(TokenKind::RightBrace) {
                            self.consume(TokenKind::Semicolon, "Expect \";\" after expression.")?;
                        }
                        StmtKind::Expr { expr, condition: None }
                    }
                }
            }
            TokenKind::Match => {
                self.advance();
                let statement = self.finish_match(start)?;
                self.eat(TokenKind::Semicolon);
                StmtKind::Match(statement)
            }
            TokenKind::For => self.for_statement()?,
            TokenKind::Loop => self.loop_statement(start)?,
            TokenKind::Next => self.next_statement()?,
            TokenKind::Last => self.last_statement()?,
            TokenKind::Ellipsis => self.unimplemented_statement()?,
            // `once let` (#491): `once` is a word only right before `let`.
            _ if self.check_name() && self.lexeme(self.peek()) == "once" && self.check_next(TokenKind::Let) => {
                self.advance();
                self.let_statement(true)?
            }
            _ if self.is_member_field_bind() => self.self_field_bind()?,
            _ if self.check_name() && self.check_next(TokenKind::Equal) => self.field_bind()?,
            _ => self.expression_statement()?,
        };
        let end = self.previous().span;
        Ok(Stmt {
            kind,
            span: start.to(end),
        })
    }

    /// `...` (#1402): the `;` may be left out before the block's `}`, as after an expression statement.
    fn unimplemented_statement(&mut self) -> PResult<StmtKind> {
        self.advance();
        if !self.check(TokenKind::RightBrace) {
            self.consume(TokenKind::Semicolon, "Expect \";\" after \"...\".")?;
        }
        Ok(StmtKind::Unimplemented)
    }

    /// `defer expr ;`
    fn defer_statement(&mut self) -> PResult<StmtKind> {
        self.advance();
        let value = self.expression()?;
        self.consume(TokenKind::Semicolon, "Expect \";\" after defer statement.")?;
        Ok(StmtKind::Defer { value })
    }

    /// `throw expr? (if cond)? ;` — the bare form rethrows.
    fn throw_statement(&mut self) -> PResult<StmtKind> {
        self.advance();
        let (value, condition) = self.exit_value()?;
        self.consume(TokenKind::Semicolon, "Expect \";\" after throw statement.")?;
        Ok(StmtKind::Throw { value, condition })
    }

    /// `return expr? (if cond)? ;` — exactly one value.
    fn return_statement(&mut self) -> PResult<StmtKind> {
        self.advance();
        let (value, condition) = self.exit_value()?;
        self.consume(
            TokenKind::Semicolon,
            "Expect \";\" after return; only one value is allowed.",
        )?;
        Ok(StmtKind::Return { value, condition })
    }

    /// The optional value and postfix condition of `return` and `throw`, up
    /// to the `;`. Right after the keyword, `if c;` is the bare form with a
    /// condition, while `if c { … } else { … }` is an `if` expression value:
    /// the condition is parsed once to see which follows, then again as part
    /// of the value.
    fn exit_value(&mut self) -> PResult<(Option<Expr>, Option<Expr>)> {
        if self.check(TokenKind::Semicolon) {
            return Ok((None, None));
        }
        if self.check(TokenKind::If) && !self.if_values.contains(&self.pos) {
            let (pos, errors, damaged) = (self.pos, self.errors.len(), self.damaged);
            self.advance();
            let condition = self.expression()?;
            if self.check(TokenKind::Semicolon) {
                return Ok((None, Some(condition)));
            }
            self.pos = pos;
            self.errors.truncate(errors);
            self.damaged = damaged;
            self.if_values.insert(pos);
        }
        let value = self.expression()?;
        let condition = if self.eat(TokenKind::If) {
            Some(self.expression()?)
        } else {
            None
        };
        Ok((Some(value), condition))
    }

    /// The optional postfix condition of an assignment or an expression statement: `if cond`.
    fn postfix_condition(&mut self) -> PResult<Option<Expr>> {
        if self.eat(TokenKind::If) { self.expression().map(Some) } else { Ok(None) }
    }

    /// `^ name (= | += | -= | *=) expr (if cond)? ;`
    fn successor_assignment(&mut self) -> PResult<StmtKind> {
        self.advance();
        let name = self.consume_member_identifier("Expect successor field name after \"^\".")?;
        use crate::syntax::ast::BinaryOp;
        let compound = match self.peek_kind() {
            TokenKind::Plus => Some(BinaryOp::Add),
            TokenKind::Minus => Some(BinaryOp::Subtract),
            TokenKind::Star => Some(BinaryOp::Multiply),
            _ => None,
        };
        if compound.is_some() {
            let op = self.advance();
            if !self.check(TokenKind::Equal) || op.span.end != self.peek().span.start {
                return Err(self.error_here("Write +=, -= or *= as one operator after a successor field."));
            }
        }
        self.consume(TokenKind::Equal, "Expect \"=\" after successor field name.")?;
        let value = self.expression()?;
        let condition = self.postfix_condition()?;
        self.consume(
            TokenKind::Semicolon,
            "Expect \";\" after successor assignment.",
        )?;
        Ok(StmtKind::SuccessorAssign { name, compound, value, condition })
    }

    /// A nested `{ ... }` block statement; the nesting guard bounds depth.
    fn block_statement(&mut self) -> PResult<StmtKind> {
        let block = self.nested(|parser| {
            let open = parser.advance().span;
            parser.finish_block(open)
        })?;
        Ok(StmtKind::Block(block))
    }

    /// `loop { }` in statement position is an expression statement whose
    /// terminating `;` is optional.
    fn loop_statement(&mut self, start: Span) -> PResult<StmtKind> {
        self.advance();
        let expr = self.finish_loop(start)?;
        self.eat(TokenKind::Semicolon);
        Ok(StmtKind::Expr {
            expr,
            condition: None,
        })
    }

    /// `self . name = expr (if cond)? ;`; any other receiver is rejected because
    /// object fields are not mutable.
    fn self_field_bind(&mut self) -> PResult<StmtKind> {
        if !self.check(TokenKind::SelfKw) {
            return Err(self.error_here(
                "Only \"self.field\" may be assigned; object fields are not mutable.",
            ));
        }
        let receiver = self.advance().span;
        self.consume(TokenKind::Dot, "Expect \".\" after \"self\".")?;
        let name = self.consume_member_identifier("Expect field name after \"self.\".")?;
        self.consume(TokenKind::Equal, "Expect \"=\" after receiver field.")?;
        let value = self.expression()?;
        let condition = self.postfix_condition()?;
        self.consume(
            TokenKind::Semicolon,
            "Expect \";\" after receiver field bind.",
        )?;
        Ok(StmtKind::SelfFieldBind {
            receiver,
            name,
            value,
            condition,
        })
    }

    /// `name = expr (if cond)? ;` — a constructor field bind or a local rebinding. The
    /// name follows the binding rule (`let`, `for`, `catch`): any case, so a
    /// local bound as `let Value` can be rebound (#1471).
    fn field_bind(&mut self) -> PResult<StmtKind> {
        let name = self.consume_binding_name("Expect field name.")?;
        self.consume(TokenKind::Equal, "Expect \"=\" after field name.")?;
        let value = self.expression()?;
        let condition = self.postfix_condition()?;
        self.consume(TokenKind::Semicolon, "Expect \";\" after assignment.")?;
        Ok(StmtKind::FieldBind { name, value, condition })
    }

    /// `expr ("if" expr)? ;`
    fn expression_statement(&mut self) -> PResult<StmtKind> {
        let expr = self.expression()?;
        let condition = self.postfix_condition()?;
        if !self.check(TokenKind::RightBrace) {
            if !self.check(TokenKind::Semicolon)
                && let Some((name, hint)) = foreign_loop(&expr)
            {
                return Err(self.error_at_span(name, hint));
            }
            self.consume(TokenKind::Semicolon, "Expect \";\" after expression.")?;
        }
        Ok(StmtKind::Expr { expr, condition })
    }

    /// `receiver "." name "="` where the receiver is `self` or any name.
    /// Only `self.field = ...` is valid; other receivers get an explicit
    /// error instead of being parsed as an expression. The field may be a
    /// member named `none` (#1472).
    fn is_member_field_bind(&self) -> bool {
        if self.pos + 3 >= self.tokens.len() {
            return false;
        }
        let receiver = &self.tokens[self.pos];
        let field = &self.tokens[self.pos + 2];
        (receiver.kind == TokenKind::SelfKw || self.is_name_token(receiver))
            && self.tokens[self.pos + 1].kind == TokenKind::Dot
            && (self.is_name_token(field) || field.kind == TokenKind::None)
            && self.tokens[self.pos + 3].kind == TokenKind::Equal
    }

    /// A nonempty list of computed fields. Selection and local names can differ (#1803).
    fn cap_bindings(&mut self) -> PResult<StmtKind> {
        let mut fields = Vec::new();
        loop {
            let colon = self.consume(TokenKind::Colon, "Expect ':field' in a view binding.")?;
            let field = self.consume_binding_name("Expect a computed field name after ':'.")?;
            let alias = if self.eat(TokenKind::As) {
                Some(self.consume_binding_name("Expect a local name after 'as'.")?)
            } else {
                None
            };
            fields.push(CapBinding { field, alias, span: colon.span.to(self.previous().span) });
            if !self.eat(TokenKind::Comma) || self.check(TokenKind::RightParen) {
                break;
            }
        }
        self.consume(TokenKind::RightParen, "Expect ')' after view bindings.")?;
        self.consume(TokenKind::Equal, "Expect '=' after view bindings.")?;
        let value = self.expression()?;
        self.consume(TokenKind::Semicolon, "Expect ';' after view bindings.")?;
        Ok(StmtKind::CapBindings { fields, value })
    }

    /// `once? let name ("is" type)? "=" expr ";"`; the `once` is already read.
    fn let_statement(&mut self, once: bool) -> PResult<StmtKind> {
        self.advance();
        if !once && self.eat(TokenKind::LeftParen) {
            return self.cap_bindings();
        }
        let name = self.consume_binding_name("Expect variable name after \"let\".")?;
        let ty = if self.eat(TokenKind::Is) {
            Some(self.type_expr()?)
        } else {
            None
        };
        self.consume(TokenKind::Equal, "Expect \"=\" after variable name.")?;
        // The initializer's own top level is one level down, in `expression_with_fallback`.
        let enclosing = self.let_exit.replace(self.depth + 1);
        let value = self.expression();
        self.let_exit = enclosing;
        let value = value?;
        let exit = if self.check(TokenKind::Else) && self.exit_at(1) {
            self.advance();
            Some(Box::new(self.let_exit_statement()?))
        } else {
            None
        };
        if self.check(TokenKind::If) {
            // Unlike an assignment (#1535), the name would have no value when the condition is false.
            return Err(self.error_here(
                "`let` takes no postfix `if`: the name needs a value either way; write `if … { … } else { … }` as the value.",
            ));
        }
        self.consume(TokenKind::Semicolon, "Expect \";\" after let declaration.")?;
        Ok(StmtKind::Let { name, ty, value, once, exit })
    }

    /// After `let x = source else` (#1605): `return [value]`, `next` or `last [value]`, the statement that runs
    /// when the source has no value.
    fn let_exit_statement(&mut self) -> PResult<Stmt> {
        let keyword = self.advance();
        let value = |parser: &mut Self| -> PResult<Option<Expr>> {
            if parser.check(TokenKind::Semicolon) || parser.check(TokenKind::If) { Ok(None) } else { parser.expression().map(Some) }
        };
        let kind = match keyword.kind {
            TokenKind::Next => StmtKind::Next { condition: None },
            TokenKind::Last => StmtKind::Last { value: value(self)?, condition: None },
            _ => StmtKind::Return { value: value(self)?, condition: None },
        };
        let end = self.previous().span;
        Ok(Stmt { kind, span: keyword.span.to(end) })
    }

    /// After `try`: `block catch_clause+`. Shared by the statement and the
    /// expression form.
    pub(super) fn finish_try(&mut self, start: Span) -> PResult<TryBody> {
        let body = self.block()?;
        if !self.eat(TokenKind::Catch) {
            return Err(self.error_here("Expect \"catch\" after try block."));
        }
        let mut catches = vec![self.catch_clause()?];
        while self.eat(TokenKind::Catch) {
            catches.push(self.catch_clause()?);
        }
        if self.check(TokenKind::Finally) {
            return Err(self.error_here("finally is not supported."));
        }
        let end = catches.last().map_or(body.span, |clause| clause.span);
        Ok(TryBody {
            body,
            catches,
            span: start.to(end),
        })
    }

    /// After `catch`: `name "is" type ("," type)* block` or
    /// `pattern ("," pattern)* block`, where a pattern is an error enum case
    /// (`Enum.case`, `Enum.case(x, _)`) or an error type.
    fn catch_clause(&mut self) -> PResult<CatchClause> {
        let keyword = self.previous().span;
        if self.check(TokenKind::Is) {
            return Err(self.error_here("Expect error name after \"catch\"."));
        }
        let (name, types, patterns) = if self.check_name() && self.nth(1).kind == TokenKind::Is {
            let name = self.consume_binding_name("Expect error name after \"catch\".")?;
            self.consume(TokenKind::Is, "Expect \"is\" after catch error name.")?;
            let mut types = Vec::new();
            loop {
                if !self.check(TokenKind::At) && !self.check(TokenKind::Percent) && !self.check_name()
                {
                    return Err(self.error_here("Expect error type after \"is\"."));
                }
                types.push(self.type_expr()?);
                if !self.eat(TokenKind::Comma) {
                    break;
                }
            }
            (Some(name), types, Vec::new())
        } else {
            if !self.check_name() {
                // `catch none is ...`: the reserved-word message, as for `let none` (#1471).
                let token = self.peek().clone();
                self.reject_reserved(&token)?;
                return Err(self.error_here(
                    "Expect an error name or an error pattern after \"catch\".",
                ));
            }
            // A lone lowercase name is a binding without `is` (catch-all is not
            // supported); patterns name types (`Type`, `space.Type.case`).
            let lowercase = self
                .lexeme(self.peek())
                .starts_with(|c: char| c.is_ascii_lowercase());
            if lowercase && self.nth(1).kind != TokenKind::Dot {
                self.advance();
                return Err(self.error_here("Expect \"is\" after catch error name."));
            }
            let mut patterns = vec![self.expression()?];
            while self.eat(TokenKind::Comma) {
                patterns.push(self.expression()?);
            }
            (None, Vec::new(), patterns)
        };
        // A `catch` pattern binds names and `_` only: no guard (#1242).
        if self.check(TokenKind::If) {
            return Err(self.error_here("Catch patterns take no guard; test the error inside the catch."));
        }
        if !self.check(TokenKind::LeftBrace) {
            return Err(self.error_here("Expect \"{\" before catch body."));
        }
        let body = self.block()?;
        Ok(CatchClause {
            span: keyword.to(body.span),
            name,
            types,
            patterns,
            body,
        })
    }

    /// `confirm expr ("else" ("panic" | "throw") expr)? ";"`
    fn confirm_statement(&mut self) -> PResult<StmtKind> {
        self.advance();
        let condition = self.expression_with_fallback(false)?;
        let mut fallback = None;
        if self.eat(TokenKind::Else) {
            if self.eat(TokenKind::Panic) {
                let keyword = self.previous().span;
                let value = self.panic_value()?;
                fallback = Some(ConfirmFallback::Panic { keyword, value });
            } else if self.eat(TokenKind::Throw) {
                let keyword = self.previous().span;
                let value = self.expression()?;
                fallback = Some(ConfirmFallback::Throw { keyword, value });
            } else {
                return Err(self.error_here("Expect \"throw\" or \"panic\" after confirm else."));
            }
        }
        self.consume(
            TokenKind::Semicolon,
            "Expect \";\" after confirm statement.",
        )?;
        Ok(StmtKind::Confirm {
            condition,
            fallback,
        })
    }

    /// `if` in statement position: the block form as a statement, or the compact form (#921) as the
    /// expression it is.
    fn if_statement_or_compact(&mut self, start: Span) -> PResult<Result<IfStmt, Expr>> {
        self.nested(|parser| {
            let binding = parser.if_binding()?;
            let condition = parser.expression()?;
            parser.expect_if_body()?;
            if parser.check(TokenKind::Colon) {
                if binding.is_some() {
                    return Err(parser.error_here("`if let` takes a block: `if let name = value { … }`."));
                }
                return parser.compact_if(start, condition).map(Err);
            }
            parser.finish_if_statement(start, binding, condition).map(Ok)
        })
    }

    /// After `if`: `expr block ("else" (if_stmt | block))?`. `else if`
    /// chains recurse, so each link counts against the nesting limit.
    fn if_statement(&mut self, start: Span) -> PResult<IfStmt> {
        self.nested(|parser| {
            let binding = parser.if_binding()?;
            let condition = parser.expression()?;
            parser.finish_if_statement(start, binding, condition)
        })
    }

    /// `let name =` after `if` (#1604): the conditional binding of a `Maybe`.
    fn if_binding(&mut self) -> PResult<Option<Name>> {
        if !self.eat(TokenKind::Let) {
            return Ok(None);
        }
        let name = self.consume_binding_name("Expect a name after \"if let\".")?;
        if self.check(TokenKind::Is) {
            return Err(self.error_here("`if let` takes no type: the name gets the type of the Maybe's value."));
        }
        self.consume(TokenKind::Equal, "Expect \"=\" after the name of `if let`.")?;
        Ok(Some(name))
    }

    fn finish_if_statement(&mut self, start: Span, binding: Option<Name>, condition: Expr) -> PResult<IfStmt> {
        let then_block = self.block()?;
        let mut else_branch = None;
        if self.eat(TokenKind::Else) {
            self.reject_compact_else()?;
            if self.eat(TokenKind::If) {
                let nested_start = self.previous().span;
                else_branch = Some(ElseBranch::If(Box::new(self.if_statement(nested_start)?)));
            } else {
                else_branch = Some(ElseBranch::Block(self.block()?));
            }
        }
        let end = match &else_branch {
            None => then_block.span,
            Some(ElseBranch::Block(block)) => block.span,
            Some(ElseBranch::If(nested)) => nested.span,
        };
        Ok(IfStmt { binding, condition, then_block, else_branch, span: start.to(end) })
    }

    /// One pattern of a `match` case: `.name` there is a case shorthand (#1607).
    fn case_pattern(&mut self) -> PResult<Expr> {
        // #1580: `case m/…/` is the whole pattern of its case, before its guard and body.
        if self.check(TokenKind::Regex) {
            let token = self.advance();
            let Some(TokenValue::Regex(literal)) = token.value else { return Err(self.error_at(&token, "Expect expression.")) };
            if !matches!(self.peek_kind(), TokenKind::If | TokenKind::Colon | TokenKind::LeftBrace) {
                return Err(self.error_here(
                    "A regex case is the whole pattern of its case: `case m/…/ { … }`, with an optional guard `if …`. For another pattern, write another case.",
                ));
            }
            return Ok(Expr { span: token.span, kind: ExprKind::Regex(literal) });
        }
        let enclosing = std::mem::replace(&mut self.case_patterns, true);
        let pattern = self.expression();
        self.case_patterns = enclosing;
        pattern
    }

    /// After `match`: `expr "{" ("case" patterns ("if" expr)? body | "else" body)* "}"`, where a body is a block
    /// or, in the compact form (#893), `":" expression ";"`. `case _` is the remainder, another spelling of `else`;
    /// `if expr` is the case's guard (#1242).
    /// Shared by statements and expressions.
    pub(super) fn finish_match(&mut self, start: Span) -> PResult<MatchBody> {
        let subject = self.expression()?;
        self.consume(TokenKind::LeftBrace, "Expect \"{\" after match subject.")?;
        let mut cases = Vec::new();
        let mut else_block = None;
        let mut else_compact = false;
        let mut else_case = false;
        let mut else_keyword = start;
        while !self.check(TokenKind::RightBrace) && !self.is_at_end() {
            if self.eat(TokenKind::Case) {
                let keyword = self.previous().clone();
                if self.lexeme(self.peek()) == "_" && matches!(self.nth(1).kind, TokenKind::Colon | TokenKind::LeftBrace) {
                    self.advance();
                    if else_block.is_some() {
                        return Err(self.error_at(&keyword, "Match cannot have multiple else branches."));
                    }
                    let (body, compact) = self.case_body()?;
                    else_block = Some(body);
                    else_compact = compact;
                    else_case = true;
                    else_keyword = keyword.span;
                    continue;
                }
                // The formatter prints the cases first: an earlier else
                // branch would not survive formatting (#987).
                if else_block.is_some() {
                    return Err(self.error_at(&keyword, "Match else branch must come after every case."));
                }
                let mut patterns = vec![self.case_pattern()?];
                while self.eat(TokenKind::Comma) {
                    patterns.push(self.case_pattern()?);
                }
                // A guard (#1242): the case runs only when it holds.
                let guard = if self.eat(TokenKind::If) { Some(self.expression()?) } else { None };
                let (body, compact) = self.case_body()?;
                cases.push(MatchCase {
                    patterns,
                    guard,
                    span: keyword.span.to(body.span),
                    body,
                    compact,
                });
                continue;
            }
            if self.eat(TokenKind::Else) {
                if else_block.is_some() {
                    let token = self.previous().clone();
                    return Err(self.error_at(&token, "Match cannot have multiple else branches."));
                }
                else_keyword = self.previous().span;
                else_block = Some(self.block()?);
                continue;
            }
            return Err(self.error_here("Expect \"case\" or \"else\" in match."));
        }
        let close = self.consume(TokenKind::RightBrace, "Expect \"}\" after match.")?;
        Ok(MatchBody {
            subject,
            cases,
            else_block,
            else_compact,
            else_case,
            else_keyword,
            span: start.to(close.span),
        })
    }

    /// A match case body: a block, or `":" expression ";"` (#893), whose expression is the case's value
    /// (`throw` allowed), normalized to a one-statement block.
    fn case_body(&mut self) -> PResult<(crate::syntax::ast::Block, bool)> {
        if !self.eat(TokenKind::Colon) {
            return Ok((self.block()?, false));
        }
        // #1488: as after `else` (#1458), an exit is a statement, not the case's value.
        if matches!(self.peek_kind(), TokenKind::Next | TokenKind::Last | TokenKind::Return)
            && !matches!(self.nth(1).kind, TokenKind::LeftParen | TokenKind::Dot | TokenKind::DoubleColon)
        {
            let construct = self.lexeme(self.peek());
            return Err(self.error_here(format!(
                "A compact match case holds a value expression, \"throw\" or \"panic\"; \"{construct}\" is a statement. Use a block case for control flow: \"case … {{ … }}\"."
            )));
        }
        let value = self.value_or_throw()?;
        self.consume(TokenKind::Semicolon, "Expect \";\" after a compact match case.")?;
        let span = value.span;
        Ok((crate::syntax::ast::Block {
            stmts: vec![crate::syntax::ast::Stmt {
                kind: crate::syntax::ast::StmtKind::Expr { expr: value, condition: None },
                span,
            }],
            span,
        }, true))
    }

    /// `for source "->" binding ("," binding)* ("if" expr)? block`.
    ///
    /// A top-level arrow in the source always belongs to the `for` itself,
    /// so a functional call there is not completed and a functional source
    /// has to be grouped.
    fn for_statement(&mut self) -> PResult<StmtKind> {
        self.advance();
        let is_async = self.eat(TokenKind::Await);
        if self.check(TokenKind::LeftBrace) {
            let keyword = self.previous().clone();
            return Err(self.error_at(
                &keyword,
                "Source-less \"for\" is not supported; use \"loop { ... }\".",
            ));
        }
        let enclosing = std::mem::replace(&mut self.for_source, true);
        let source = self.logic_or();
        self.for_source = enclosing;
        let source = source?;
        if !self.eat(TokenKind::Arrow) {
            return Err(self.error_here("Expect \"->\" and a binding after for source."));
        }
        let mut bindings = vec![self.for_binding()?];
        while self.eat(TokenKind::Comma) {
            bindings.push(self.for_binding()?);
        }
        // #1576: a guard after the bindings, read like the condition of an `if`.
        let guard = if self.eat(TokenKind::If) {
            Some(self.expression()?)
        } else {
            None
        };
        let body = self.block()?;
        Ok(StmtKind::For {
            is_async,
            source,
            bindings,
            guard,
            body,
        })
    }

    fn for_binding(&mut self) -> PResult<ForBinding> {
        let name = self.consume_binding_name("Expect loop binding name after \"->\".")?;
        // `name[N]` is not a batched binding by design (#967): a binding is
        // one name, and batching is an operation on the source.
        if self.check(TokenKind::LeftBracket) {
            return Err(self.error_here(
                "A for binding is one name; batched bindings like \"name[2]\" are not part of Okkama. Batch the source instead: a source that does Batching<T> binds one @T batch per step.",
            ));
        }
        Ok(ForBinding { name })
    }

    /// `next ("if" expr)? ";"` — `next` never carries a value.
    fn next_statement(&mut self) -> PResult<StmtKind> {
        self.advance();
        let condition = if self.eat(TokenKind::If) {
            Some(self.expression()?)
        } else {
            None
        };
        if condition.is_none() && !self.check(TokenKind::Semicolon) {
            return Err(self.error_here("\"next\" does not accept a value."));
        }
        self.consume(
            TokenKind::Semicolon,
            "Expect \";\" after loop control statement.",
        )?;
        Ok(StmtKind::Next { condition })
    }

    /// `last ("if" expr | expr ("if" expr)?)? ";"`, read like `return` and
    /// `throw` (#303): `last if c;` is a condition, while
    /// `last if c { 1; } else { 2; };` carries the `if` expression.
    fn last_statement(&mut self) -> PResult<StmtKind> {
        self.advance();
        let (value, condition) = self.exit_value()?;
        self.consume(
            TokenKind::Semicolon,
            "Expect \";\" after loop control statement.",
        )?;
        Ok(StmtKind::Last { value, condition })
    }

    /// After `loop`: a block. Shared by the statement and expression form.
    pub(super) fn finish_loop(&mut self, start: Span) -> PResult<Expr> {
        if !self.check(TokenKind::LeftBrace) {
            return Err(self.error_here("Expect \"{\" after \"loop\"."));
        }
        let body = self.block()?;
        Ok(Expr {
            span: start.to(body.span),
            kind: ExprKind::Loop { body },
        })
    }
}

/// A loop keyword of other languages at the start of a statement, which
/// Okkama reads as a name followed by something a statement cannot hold:
/// `while c { }`, `while (c) { }`, `do { } while c;` (#256).
fn foreign_loop(expr: &Expr) -> Option<(Span, &'static str)> {
    let name = match &expr.kind {
        ExprKind::Name(name) => name,
        ExprKind::Call { callee, .. } => match &callee.kind {
            ExprKind::Name(name) => name,
            _ => return None,
        },
        _ => return None,
    };
    let hint = match name.text.as_str() {
        "while" | "until" => "Okkama has no `while`: write `loop { last if !(condition); ... }`.",
        "do" => "Okkama has no `do ... while`: write `loop { ...; last if !(condition); }`.",
        _ => return None,
    };
    Some((name.span, hint))
}
