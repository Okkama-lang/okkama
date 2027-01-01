//! Module items and object/role members.

use super::{PResult, Parser};
use crate::diagnostics::Fix;
use crate::source::Span;
use crate::syntax::ParseMode;
use crate::syntax::ast::{
    ActionDecl, ActionSignature, Block, CapDecl, ComputedField, ConstDecl, ConstructorDecl, ConstructorForm,
    DestroyDecl, EnumDecl, FakeDecl, HasDecl, Item, Name, NativeActionDecl,
    NativeObjectDecl, ObjectDecl, ObjectMember, Param, RoleDecl, RoleMember,
    TestBody, TestDecl, Visibility,
};
use crate::syntax::token::{TokenKind, is_type_word};

/// How a parameter list is used; selects the context-specific checks.
#[derive(Copy, Clone, PartialEq, Eq)]
enum ParamContext {
    Action,
    Signature,
    Constructor,
    Native,
}

impl ParamContext {
    fn description(self) -> &'static str {
        match self {
            ParamContext::Action => "action parameters",
            ParamContext::Signature => "action signature parameters",
            ParamContext::Constructor => "constructor parameters",
            ParamContext::Native => "native declaration parameters",
        }
    }
}

impl Parser<'_> {
    // ===== module scope ======================================================

    /// One module-scope declaration.
    pub(super) fn module_item(&mut self) -> PResult<Item> {
        if self.check_cap_declaration() {
            return Ok(Item::Cap(self.cap_declaration(true)?));
        }
        if self.check_view_declaration() {
            return Err(self.error_here("The old 'view Name(...)' syntax was removed. Declare a view with 'shows Name { ... }'."));
        }
        if self.check(TokenKind::Async) && self.check_next(TokenKind::Native) {
            return Err(self.error_here("Native declarations cannot be async."));
        }
        // `class Name` and `interface Name` from other languages (#227).
        if self.check_name() && is_type_word(self.lexeme(self.nth(1))) {
            match self.lexeme(self.peek()) {
                "class" | "struct" => {
                    return Err(self.error_here("Okkama has no classes: declare an `object` (fields, a constructor, actions)."));
                }
                "interface" | "trait" | "protocol" => {
                    return Err(self.error_here("Okkama's interfaces are roles: declare a `role` and perform it with `does`."));
                }
                _ => {}
            }
        }
        // `hidden` is contextual: only before `object`, `role`, `enum` or `const`.
        if self.check_name()
            && self.lexeme(self.peek()) == "hidden"
            && matches!(
                self.nth(1).kind,
                TokenKind::Object | TokenKind::Role | TokenKind::Enum | TokenKind::Const
            )
        {
            let start = self.advance().span;
            let mut item = self.module_item()?;
            match &mut item {
                Item::Object(decl) => {
                    decl.hidden = true;
                    decl.span = start.to(decl.span);
                }
                Item::Role(decl) => {
                    decl.hidden = true;
                    decl.span = start.to(decl.span);
                }
                Item::Enum(decl) => {
                    decl.hidden = true;
                    decl.span = start.to(decl.span);
                }
                Item::Const(decl) => {
                    decl.hidden = true;
                    decl.span = start.to(decl.span);
                }
                _ => {}
            }
            return Ok(item);
        }
        if self.eat(TokenKind::Const) {
            return Ok(Item::Const(self.const_declaration()?));
        }
        if self.eat(TokenKind::Object) {
            return Ok(Item::Object(self.object_declaration()?));
        }
        if self.eat(TokenKind::Role) {
            return Ok(Item::Role(self.role_declaration()?));
        }
        if self.eat(TokenKind::Enum) {
            return Ok(Item::Enum(self.enum_declaration()?));
        }
        if self.eat(TokenKind::Test) {
            return Ok(Item::Test(self.test_block(false)?));
        }
        if self.check_async_test() {
            return Ok(Item::Test(self.async_test_block()?));
        }
        if self.eat(TokenKind::Native) {
            return self.native_declaration();
        }
        if self.eat(TokenKind::Import) {
            let token = self.previous().clone();
            return Err(self.error_at(&token, "Imports must appear before module declarations."));
        }
        if self.check_async_modifier() || self.check_name() {
            let decl = self.action_declaration(Visibility::Public, false)?;
            if decl.name.text != "main" {
                return Err(self.error_at_span(
                    decl.name.span,
                    "Only main() may be declared at module scope.",
                ));
            }
            if !decl.params.is_empty() {
                return Err(self.error_at_span(decl.name.span, "main() cannot declare parameters."));
            }
            return Ok(Item::Action(decl));
        }
        let token = self.peek().clone();
        self.reject_reserved(&token)?;
        Err(self.error_here("Expect module declaration item."))
    }

    /// `async test` (as opposed to an `async` action named `test(...)`).
    fn check_async_test(&self) -> bool {
        self.check(TokenKind::Async)
            && self.check_next(TokenKind::Test)
            && !self.check_async_modifier()
    }

    /// `shows` is contextual: it starts a cap declaration only when followed
    /// by another identifier (`shows Card {`, `shows Owner::Card {`).
    fn check_cap_declaration(&self) -> bool {
        self.check(TokenKind::Identifier)
            && matches!(self.lexeme(self.peek()), "shows" | "cap")
            && self.nth(1).kind == TokenKind::Identifier
    }

    /// The removed `view Name(...)` member syntax gets a targeted error.
    fn check_view_declaration(&self) -> bool {
        self.check(TokenKind::Identifier)
            && self.lexeme(self.peek()) == "view"
            && self.nth(1).kind == TokenKind::Identifier
            && is_type_word(self.lexeme(self.nth(1)))
    }

    pub(super) fn reject_native_outside_module(&self) -> PResult<()> {
        if self.check(TokenKind::Native)
            || (self.check(TokenKind::Async) && self.check_next(TokenKind::Native))
        {
            return Err(self.error_here("Native declarations are allowed only at module scope."));
        }
        Ok(())
    }

    // ===== natives ===========================================================

    /// After `native`: `object Name;` or `async? name(params) is Result;`.
    fn native_declaration(&mut self) -> PResult<Item> {
        let keyword = self.previous().span;
        if self.check(TokenKind::Object) {
            return Ok(Item::NativeObject(self.native_object(keyword)?));
        }
        let is_async = self.eat(TokenKind::Async);
        let name = self.consume_action_name("Expect native declaration name.")?;
        if name.text == "main" {
            return Err(
                self.error_at_span(name.span, "Native declaration cannot be named \"main\".")
            );
        }
        let params = self.parameter_list(ParamContext::Native)?;
        self.consume(
            TokenKind::Is,
            &format!(
                "Native declaration \"{}\" requires a return type.",
                name.text
            ),
        )?;
        let result = self.result_spec()?;
        if self.check(TokenKind::LeftBrace) {
            return Err(
                self.error_here("Native declaration requires \";\" and cannot have a body.")
            );
        }
        let semicolon = self.consume(
            TokenKind::Semicolon,
            "Expect \";\" after native declaration.",
        )?;
        Ok(Item::NativeAction(NativeActionDecl {
            is_async,
            name,
            params,
            result,
            span: keyword.to(semicolon.span),
        }))
    }

    fn native_object(&mut self, keyword: Span) -> PResult<NativeObjectDecl> {
        self.advance(); // `object`: the caller checked it.
        let name = self.consume_type_name("Expect native object type name.")?;
        if self.check(TokenKind::Less) {
            return Err(self.error_here("Native object declarations cannot have type parameters."));
        }
        if self.check(TokenKind::LeftBrace) {
            return Err(
                self.error_here("Native object declaration requires \";\" and cannot have a body.")
            );
        }
        let semicolon = self.consume(
            TokenKind::Semicolon,
            "Expect \";\" after native object declaration.",
        )?;
        Ok(NativeObjectDecl {
            name,
            span: keyword.to(semicolon.span),
        })
    }

    // ===== objects ===========================================================

    /// After `object`: `Name<T> does Roles { members }`.
    fn object_declaration(&mut self) -> PResult<ObjectDecl> {
        let keyword = self.previous().span;
        let name = self.consume_type_name("Expect object name.")?;
        let generics = self.generic_params("object", &name)?;
        if self.check(TokenKind::LeftParen) {
            return Err(self.error_here("Object headers do not accept parameters in v1.0."));
        }
        // Words from other languages get the construct Okkama uses (#227).
        if self.check_name() {
            match self.lexeme(self.peek()) {
                "extends" | "inherits" => {
                    return Err(self.error_here(
                        "Okkama has no inheritance: an object holds the objects it builds on as fields and performs roles with `does Role`.",
                    ));
                }
                "implements" => return Err(self.error_here("An object performs a role with `does Role`, not `implements`.")),
                _ => {}
            }
        }
        let mut roles = Vec::new();
        if self.eat(TokenKind::Does) {
            roles.push(self.type_expr()?);
            while self.eat(TokenKind::Comma) {
                roles.push(self.type_expr()?);
            }
        }
        let (members, close) = self.object_body(Some(&name))?;
        Ok(ObjectDecl {
            hidden: false,
            name,
            generics,
            roles,
            members,
            span: keyword.to(close),
        })
    }

    /// `{ members }` of an object (`owner` is set) or a role fake (`None`).
    /// Returns the members and the span of the closing brace.
    fn object_body(&mut self, owner: Option<&Name>) -> PResult<(Vec<ObjectMember>, Span)> {
        self.consume(TokenKind::LeftBrace, "Expect \"{\" before object body.")?;
        let mut members = Vec::new();
        while !self.check(TokenKind::RightBrace) && !self.is_at_end() {
            if self.check_name() && self.lexeme(self.peek()) == "by" && !self.check_next(TokenKind::LeftParen) {
                self.delegation_group(&mut members)?;
            } else {
                members.push(self.object_member(owner)?);
            }
        }
        let close = self.consume(TokenKind::RightBrace, "Expect \"}\" after object body.")?;
        Ok((members, close.span))
    }

    // Expand the listed signatures only. The ordinary delegation checker handles each one.
    fn delegation_group(&mut self, members: &mut Vec<ObjectMember>) -> PResult<()> {
        let start = self.advance().span;
        let field = self.consume_member_identifier("Expect a direct field name after by.")?;
        self.consume(TokenKind::LeftBrace, "Expect a block of delegated action signatures.")?;
        let first = members.len();
        if self.check(TokenKind::RightBrace) {
            return Err(self.error_here("List at least one action signature in a delegation group."));
        }
        while !self.check(TokenKind::RightBrace) && !self.is_at_end() {
            let at = self.peek().span;
            let visibility = if self.check_hidden_action() {
                self.advance();
                Visibility::Hidden
            } else {
                Visibility::Public
            };
            let signature = self.action_signature(ParamContext::Action)?;
            let span = at.to(signature.span);
            members.push(ObjectMember::Action(ActionDecl {
                keyed: None,
                is_async: signature.is_async,
                name: signature.name,
                params: signature.params,
                result: signature.result,
                visibility,
                delegate: Some(field.clone()),
                delegation_group: None,
                body: Block { stmts: Vec::new(), span: self.previous().span },
                span,
            }));
        }
        let end = self.consume(TokenKind::RightBrace, "Expect a closing brace after delegated actions.")?;
        for member in &mut members[first..] {
            if let ObjectMember::Action(action) = member {
                action.delegation_group = Some(start.to(end.span));
            }
        }
        Ok(())
    }

    /// `hidden` before an action (#365) is contextual: `hidden(` is an action
    /// named `hidden`, and `hidden` before anything but an action is an error.
    fn check_hidden_action(&self) -> bool {
        self.check_name() && self.lexeme(self.peek()) == "hidden" && self.nth(1).kind != TokenKind::LeftParen
    }

    /// After `hidden`: the action it marks.
    fn hidden_action(&mut self) -> PResult<ActionDecl> {
        let start = self.advance().span;
        self.reject_native_outside_module()?;
        if self.check_type_name() && self.check_next(TokenKind::LeftParen) {
            return Err(self.error_here(
                "A constructor cannot be hidden: constructors are how the object is made, so they are always public.",
            ));
        }
        let other_member = (self.check(TokenKind::Has) && !self.check_next(TokenKind::LeftParen))
            || self.check(TokenKind::Test)
            || self.check_async_test()
            || self.check(TokenKind::Destroy)
            || (self.check(TokenKind::Async) && self.check_next(TokenKind::Destroy))
            || self.check_cap_declaration();
        if other_member || !(self.check_async_modifier() || self.check_name()) {
            return Err(self.error_here(
                "Inside an object only an action can be hidden, as in \"hidden secret() is int { ... }\".",
            ));
        }
        let mut action = self.action_declaration(Visibility::Hidden, true)?;
        action.span = start.to(action.span);
        Ok(action)
    }

    fn object_member(&mut self, owner: Option<&Name>) -> PResult<ObjectMember> {
        if self.check_hidden_action() {
            return Ok(ObjectMember::Action(self.hidden_action()?));
        }
        if self.check_name() && self.lexeme(self.peek()) == "static" && self.nth(1).kind != TokenKind::LeftParen {
            return Err(self.error_here(
                "Okkama has no static members: shared state is an object passed in, and a helper is an action of a module-level object or a function value.",
            ));
        }
        if self.check_cap_declaration() {
            if owner.is_none() {
                return Err(self.error_here("Declare a view inside an object or at module scope."));
            }
            return Ok(ObjectMember::Cap(self.cap_declaration(false)?));
        }
        if self.check_view_declaration() {
            return Err(self.error_here("The old 'view Name(...)' syntax was removed. Declare a view with 'shows Name { ... }'."));
        }
        self.reject_native_outside_module()?;
        let token = self.peek().clone();
        self.reject_wither(&token)?;
        // `has(` is an action labelled `has`; `has name ...` declares state.
        if self.check(TokenKind::Has) && self.check_next(TokenKind::LeftParen) {
            return Ok(ObjectMember::Action(
                self.action_declaration(Visibility::Public, true)?,
            ));
        }
        if self.eat(TokenKind::Has) {
            return Ok(ObjectMember::Has(self.has_declaration()?));
        }
        // `async destroy { … }` is awaited where its owner's scope ends (#154).
        let start = self.peek().span;
        let is_async = self.check(TokenKind::Async) && self.check_next(TokenKind::Destroy);
        if is_async {
            self.advance();
        }
        if self.eat(TokenKind::Destroy) {
            let keyword = if is_async { start } else { self.previous().span };
            // #1586: lifecycle bodies must remain explicit.
            self.reject_lifecycle_delegation()?;
            let body = self.block()?;
            return Ok(ObjectMember::Destroy(DestroyDecl {
                is_async,
                span: keyword.to(body.span),
                body,
            }));
        }
        if self.eat(TokenKind::Test) {
            return Ok(ObjectMember::Test(self.test_block(false)?));
        }
        if self.check_async_test() {
            return Ok(ObjectMember::Test(self.async_test_block()?));
        }
        // Constructors are type-name-shaped members followed by `(`; action
        // names are lower-case.
        if self.check_type_name() && self.check_next(TokenKind::LeftParen) {
            return Ok(ObjectMember::Constructor(
                self.constructor_declaration(owner)?,
            ));
        }
        if self.eat(TokenKind::Hash) {
            return Err(self.error_here(
                "Action directives have been removed; use an explicit result type and an ordinary method call.",
            ));
        }
        if self.eat(TokenKind::Amp) {
            let token = self.previous().clone();
            return Err(self.error_at(
                &token,
                "Constructor projections have been removed; use Type(args).method().",
            ));
        }
        if self.check_async_modifier() || self.check_name() {
            return Ok(ObjectMember::Action(
                self.action_declaration(Visibility::Public, true)?,
            ));
        }
        let token = self.peek().clone();
        self.reject_reserved(&token)?;
        Err(self.error_here("Expect object member declaration."))
    }

    /// After `has`: `a, b is Type = default;`
    fn has_declaration(&mut self) -> PResult<HasDecl> {
        let keyword = self.previous().span;
        let mut names = vec![self.consume_member_identifier("Expect attribute name after \"has\".")?];
        while self.eat(TokenKind::Comma) {
            names.push(self.consume_member_identifier("Expect attribute name after \",\".")?);
        }
        let ty = if self.eat(TokenKind::Is) {
            Some(self.type_expr()?)
        } else {
            None
        };
        let default = if self.eat(TokenKind::Equal) {
            Some(self.expression()?)
        } else {
            None
        };
        let semicolon =
            self.consume(TokenKind::Semicolon, "Expect \";\" after has declaration.")?;
        Ok(HasDecl {
            names,
            ty,
            default,
            span: keyword.to(semicolon.span),
        })
    }

    /// `Name(params) { }`, `Name(:a, :b);`, `Name(:a) { }` or `Name();`.
    fn constructor_declaration(&mut self, owner: Option<&Name>) -> PResult<ConstructorDecl> {
        // The caller saw a type name followed by `(`.
        let token = self.advance();
        let name = self.name_of(&token);
        if let Some(owner) = owner
            && name.text != owner.text {
                return Err(
                    self.error_at_span(name.span, "Constructor name must match enclosing object.")
                );
            }
        if self.check(TokenKind::LeftParen) && self.check_next(TokenKind::Colon) {
            return self.constructor_shorthand(name);
        }
        let params = self.parameter_list(ParamContext::Constructor)?;
        if params.is_empty() && self.check(TokenKind::Semicolon) {
            // `Name();` — the zero-field shorthand, distinct from `Name() {}`.
            let semicolon = self.advance();
            return Ok(ConstructorDecl {
                span: name.span.to(semicolon.span),
                name,
                form: ConstructorForm::Shorthand {
                    fields: Vec::new(),
                    body: None,
                },
            });
        }
        // #1586: construction cannot forward an action.
        self.reject_lifecycle_delegation()?;
        let body = self.block()?;
        Ok(ConstructorDecl {
            span: name.span.to(body.span),
            name,
            form: ConstructorForm::Full { params, body },
        })
    }

    /// `Name(:a, :b,)` followed by `;` or a block.
    ///
    /// A trailing comma is accepted because the grammar lists
    /// `field_param_list = field_param ("," field_param)* trailing_comma?`
    /// (conformance case `L01.gram.constructor.shorthand-trailing-comma`);
    /// the reference parser rejects it, which is recorded there as defect
    /// DEF-001.
    fn constructor_shorthand(&mut self, name: Name) -> PResult<ConstructorDecl> {
        self.advance(); // `(`: the caller checked it.
        let mut fields = Vec::new();
        loop {
            if self.check_name() && self.check_next(TokenKind::Is) {
                return Err(self.error_here(
                    "Constructor shorthand cannot mix field entries and typed parameters.",
                ));
            }
            self.consume(
                TokenKind::Colon,
                "Expect \":\" before constructor shorthand field.",
            )?;
            fields.push(self.consume_member_identifier("Expect field name after \":\".")?);
            if !self.eat(TokenKind::Comma) || self.check(TokenKind::RightParen) {
                break;
            }
        }
        self.consume(
            TokenKind::RightParen,
            "Expect \")\" after constructor shorthand fields.",
        )?;
        if self.check(TokenKind::LeftBrace) {
            let body = self.block()?;
            return Ok(ConstructorDecl {
                span: name.span.to(body.span),
                name,
                form: ConstructorForm::Shorthand {
                    fields,
                    body: Some(body),
                },
            });
        }
        let semicolon = self.consume(
            TokenKind::Semicolon,
            "Expect \";\" after constructor shorthand.",
        )?;
        Ok(ConstructorDecl {
            span: name.span.to(semicolon.span),
            name,
            form: ConstructorForm::Shorthand { fields, body: None },
        })
    }

    // #1586: share the diagnostic for constructors and destruction.
    fn reject_lifecycle_delegation(&self) -> PResult<()> {
        if self.check_name() && matches!(self.lexeme(self.peek()), "by" | "uses") {
            return Err(self.error_here("Constructors and destruction cannot delegate. Write an explicit body."));
        }
        Ok(())
    }

    /// `async? name(params) is Result { body }`
    fn action_declaration(&mut self, visibility: Visibility, in_object: bool) -> PResult<ActionDecl> {
        let start = self.peek().span;
        let is_async = if self.check_async_modifier() {
            self.advance();
            true
        } else {
            false
        };
        let name = self.consume_action_name("Expect action name.")?;
        if self.check(TokenKind::LeftParen) && self.check_next(TokenKind::KeyArrow) {
            if !in_object {
                return Err(self.error_here("Keyed actions are allowed only on objects."));
            }
            self.advance();
            self.advance();
            let key = self.expression()?;
            if self.check(TokenKind::Is) {
                return Err(self.error_here("Use a flat keyed action: name(=> KEY [as binding], params) is Result { body }."));
            }
            let binding = if self.eat(TokenKind::As) {
                Some(self.consume_binding_name("Expect constant key binding after as.")?)
            } else { None };
            let params = if self.eat(TokenKind::Comma) {
                self.parameter_tail(ParamContext::Action)?
            } else {
                self.consume(TokenKind::RightParen, "Expect comma or closing parenthesis after key.")?;
                Vec::new()
            };
            self.consume(TokenKind::Is, "A keyed action requires an explicit result type.")?;
            let result = self.result_spec()?;
            let body = self.block()?;
            return Ok(ActionDecl {
                keyed: Some(Box::new((binding, key))), delegation_group: None, delegate: None, is_async, visibility,
                name, params, result, span: start.to(body.span), body,
            });
        }
        let params = self.parameter_list(ParamContext::Action)?;
        self.consume(
            TokenKind::Is,
            "Action requires an explicit result: \"is <type>\" or \"is void\".",
        )?;
        let result = self.result_spec()?;
        // #1794: `by` remains an identifier everywhere except this body position.
        let (delegate, body) = if self.check_name() && matches!(self.lexeme(self.peek()), "by" | "uses") {
            let legacy = self.lexeme(self.peek()) == "uses";
            let keyword = self.advance().span;
            if !in_object {
                return Err(self.error_at_span(keyword, "Delegation is allowed only on ordinary object actions. Write an explicit body."));
            }
            let field = self.consume_member_identifier("Expect a direct field name after \"by\". Write an explicit body for another receiver.")?;
            let end = self.consume(TokenKind::Semicolon, "Expect \";\" after the delegation field. Write an explicit body for additional logic.")?;
            if legacy {
                let name = &field.text;
                return Err(self.error_at_span(keyword, &format!("Replace 'uses {name};' with 'by {name};'"))
                    .fixed_by(Some(Fix { span: keyword, text: "by".into() })));
            }
            (Some(field), Block { stmts: Vec::new(), span: keyword.to(end.span) })
        } else {
            (None, self.block()?)
        };
        Ok(ActionDecl {
            keyed: None,
            delegation_group: None,
            delegate,
            is_async,
            visibility,
            name,
            params,
            result,
            span: start.to(body.span),
            body,
        })
    }

    /// A role signature: `async? name(params) is Result;`
    fn action_signature(&mut self, context: ParamContext) -> PResult<ActionSignature> {
        let start = self.peek().span;
        let is_async = if self.check_async_modifier() {
            self.advance();
            true
        } else {
            false
        };
        let name = self.consume_action_name("Expect action name.")?;
        let params = self.parameter_list(context)?;
        self.consume(
            TokenKind::Is,
            "Action requires an explicit result: \"is <type>\" or \"is void\".",
        )?;
        let result = self.result_spec()?;
        let semicolon =
            self.consume(TokenKind::Semicolon, "Expect \";\" after action signature.")?;
        Ok(ActionSignature {
            is_async,
            name,
            params,
            result,
            span: start.to(semicolon.span),
        })
    }

    /// `(param ("," param)* ","?)`
    fn parameter_list(&mut self, context: ParamContext) -> PResult<Vec<Param>> {
        let description = context.description();
        self.consume(
            TokenKind::LeftParen,
            &format!("Expect \"(\" before {description}."),
        )?;
        self.parameter_tail(context)
    }

    fn parameter_tail(&mut self, context: ParamContext) -> PResult<Vec<Param>> {
        let description = context.description();
        let mut params = Vec::new();
        if !self.check(TokenKind::RightParen) {
            loop {
                if context == ParamContext::Constructor && self.check(TokenKind::Colon) {
                    return Err(self.error_here(
                        "Constructor shorthand cannot mix field entries and typed parameters.",
                    ));
                }
                let group = self.parameter_group()?;
                if context == ParamContext::Native
                    && let Some(default) = group.iter().find_map(|param| param.default.as_ref())
                {
                    return Err(self.error_at_span(default.span, "Native parameters cannot have default values."));
                }
                // Before the placement checks, which would name a rule that
                // does not apply to natives (#987).
                if context == ParamContext::Native
                    && let Some(variadic) = group.iter().find(|param| param.variadic)
                {
                    return Err(self.error_at_span(variadic.name.span, "Native parameters cannot be variadic."));
                }
                params.extend(group);
                if !self.eat(TokenKind::Comma) || self.check(TokenKind::RightParen) {
                    break;
                }
            }
        }
        // Variadic placement is checked before the closing parenthesis, in
        // the same order as the reference parser.
        if let Some(second) = params.iter().filter(|param| param.variadic).nth(1) {
            return Err(self.error_at_span(
                second.name.span,
                "Action may declare only one variadic parameter.",
            ));
        }
        if let Some(misplaced) = params
            .iter()
            .take(params.len().saturating_sub(1))
            .find(|param| param.variadic)
        {
            return Err(self.error_at_span(
                misplaced.name.span,
                &format!(
                    "Variadic parameter \"{}\" must be the last parameter.",
                    misplaced.name.text
                ),
            ));
        }
        self.consume(
            TokenKind::RightParen,
            &format!("Expect \")\" after {description}."),
        )?;
        Ok(params)
    }

    /// `name ("," name)* is ...? Type` (#232): names before one type share
    /// it, as fields do (`has given, family is string;`). A group cannot be
    /// variadic.
    pub(super) fn parameter_group(&mut self) -> PResult<Vec<Param>> {
        let mut names = Vec::new();
        while self.grouped_name_follows() {
            names.push(self.consume_identifier("Expect parameter name.")?);
            self.advance();
        }
        let last = self.parameter()?;
        if names.is_empty() {
            return Ok(vec![last]);
        }
        if last.variadic {
            return Err(self.error_at_span(
                names[0].span,
                "Grouped parameters cannot be variadic: give the variadic parameter its own type.",
            ));
        }
        let mut params: Vec<Param> = names
            .into_iter()
            .map(|name| Param {
                span: name.span.to(last.ty.span),
                name,
                variadic: false,
                ty: last.ty.clone(),
                shares_type: true,
                default: None,
            })
            .collect();
        params.push(last);
        Ok(params)
    }

    /// At `name ,` inside a group that ends in `is`: another name follows.
    pub(super) fn grouped_name_follows(&self) -> bool {
        self.check_name_token(0) && self.nth(1).kind == TokenKind::Comma && Self::group_ends_in_is(&self.tokens, self.pos + 2)
    }

    fn check_name_token(&self, offset: usize) -> bool {
        self.nth(offset).kind == TokenKind::Identifier
    }

    /// Do the tokens from `index` read `name ("," name)* is`? A `none` among
    /// the names still reads as a group, so the parameter itself is refused
    /// with the reserved-word message (#1471).
    pub(super) fn group_ends_in_is(tokens: &[crate::syntax::token::Token], mut index: usize) -> bool {
        let name = |kind: Option<TokenKind>| matches!(kind, Some(TokenKind::Identifier | TokenKind::None));
        loop {
            let (kind, next) = (tokens.get(index).map(|t| t.kind), tokens.get(index + 1).map(|t| t.kind));
            match next {
                Some(TokenKind::Is) if name(kind) => return true,
                Some(TokenKind::Comma) if name(kind) => index += 2,
                _ => return false,
            }
        }
    }

    /// `name is ...? Type`
    pub(super) fn parameter(&mut self) -> PResult<Param> {
        let name = self.consume_identifier("Expect parameter name.")?;
        self.consume(TokenKind::Is, "Expect \"is\" after parameter name.")?;
        let variadic = self.eat(TokenKind::Ellipsis);
        // The element is any type (`parameter = LOWER_NAME "is" ["..."] type`):
        // an action type too, with or without `async` (#987).
        if variadic
            && !self.check(TokenKind::At)
            && !self.check(TokenKind::Percent)
            && !self.check(TokenKind::LeftParen)
            && !self.check_name()
        {
            let ellipsis = self.previous().clone();
            return Err(self.error_at(&ellipsis, "Expect element type after \"...\"."));
        }
        let ty = self.type_expr()?;
        if variadic && self.check(TokenKind::Equal) {
            return Err(self.error_here(format!(
                "Variadic parameter \"{}\" cannot have a default value.",
                name.text
            )));
        }
        let default = if self.eat(TokenKind::Equal) { Some(self.expression()?) } else { None };
        let end = default.as_ref().map_or(ty.span, |value| value.span);
        Ok(Param {
            span: name.span.to(end),
            name,
            variadic,
            ty,
            shares_type: false,
            default,
        })
    }

    // ===== caps ==============================================================

    /// `shows Name { fields }` (in an object) or `shows Owner::Name { fields }`
    /// (at module scope, `external`).
    fn cap_declaration(&mut self, external: bool) -> PResult<CapDecl> {
        if self.lexeme(self.peek()) == "cap" {
            return Err(self.error_here("Replace 'cap' with 'shows' to declare a view.")
                .fixed_by(Some(Fix { span: self.peek().span, text: "shows".into() })));
        }
        let keyword = self.advance().span;
        let owner = if external {
            // `check_cap_declaration` saw an identifier after `shows`.
            let token = self.advance();
            let owner = self.name_of(&token);
            self.consume(
                TokenKind::DoubleColon,
                "A module-level view requires Owner::Name.",
            )?;
            Some(owner)
        } else {
            None
        };
        let name = self.consume_name("Expect view name.")?;
        self.consume(
            TokenKind::LeftBrace,
            "A view contains only synchronous computed fields; expect \"{\".",
        )?;
        let previous_owner = std::mem::replace(
            &mut self.external_cap_owner,
            owner.as_ref().map(|owner| owner.text.clone()),
        );
        let fields = self.cap_fields();
        self.external_cap_owner = previous_owner;
        let (fields, close) = fields?;
        Ok(CapDecl {
            owner,
            name,
            fields,
            span: keyword.to(close),
        })
    }

    fn cap_fields(&mut self) -> PResult<(Vec<ComputedField>, Span)> {
        let mut fields = Vec::new();
        while !self.check(TokenKind::RightBrace) && !self.is_at_end() {
            let name =
                self.consume_binding_name("A view contains only synchronous computed fields.")?;
            self.consume(
                TokenKind::Is,
                "A view field uses \"name is Type { body }\"; methods and declarations are not allowed.",
            )?;
            if self.check(TokenKind::Caret) {
                return Err(self.error_here("A computed field cannot declare a successor result."));
            }
            let ty = self.type_expr()?;
            let body = self.block()?;
            fields.push(ComputedField {
                span: name.span.to(body.span),
                name,
                ty,
                body,
            });
        }
        let close = self.consume(TokenKind::RightBrace, "Expect \"}\" after view.")?;
        Ok((fields, close.span))
    }

    // ===== roles =============================================================

    /// After `role`: `Name<T> { members }`.
    fn role_declaration(&mut self) -> PResult<RoleDecl> {
        let keyword = self.previous().span;
        let name = self.consume_type_name("Expect role name.")?;
        let generics = self.generic_params("role", &name)?;
        if generics.iter().any(|param| param.bound.is_some()) {
            return Err(self.error_at_span(
                name.span,
                "Generic bounds are currently supported only on object declarations.",
            ));
        }
        self.consume(TokenKind::LeftBrace, "Expect \"{\" before role body.")?;
        let mut members = Vec::new();
        while !self.check(TokenKind::RightBrace) && !self.is_at_end() {
            members.push(self.role_member()?);
        }
        let close = self.consume(TokenKind::RightBrace, "Expect \"}\" after role body.")?;
        Ok(RoleDecl {
            hidden: false,
            name,
            generics,
            members,
            span: keyword.to(close.span),
        })
    }

    fn role_member(&mut self) -> PResult<RoleMember> {
        if self.check_cap_declaration() {
            return Err(self.error_here("Declare a view inside an object or at module scope."));
        }
        if self.check_view_declaration() {
            return Err(self.error_here("The old 'view Name(...)' syntax was removed. Declare a view with 'shows Name { ... }'."));
        }
        self.reject_native_outside_module()?;
        let token = self.peek().clone();
        self.reject_wither(&token)?;
        if self.eat(TokenKind::Fake) {
            return Ok(RoleMember::Fake(self.fake_block()?));
        }
        if self.eat(TokenKind::Test) {
            return Ok(RoleMember::Test(self.test_block(false)?));
        }
        if self.check_async_test() {
            return Ok(RoleMember::Test(self.async_test_block()?));
        }
        if self.check_async_modifier() || self.check_name() {
            return Ok(RoleMember::Signature(self.action_signature(ParamContext::Signature)?));
        }
        let token = self.peek().clone();
        self.reject_reserved(&token)?;
        Err(self.error_here("Expect role member declaration."))
    }

    /// After `fake`: an object body without constructor-name checks.
    fn fake_block(&mut self) -> PResult<FakeDecl> {
        let keyword = self.previous().span;
        // #1494: a fake is code of every build, so production parses it too.
        let (members, close) = self.object_body(None)?;
        Ok(FakeDecl {
            members,
            span: keyword.to(close),
        })
    }

    // ===== enums and tests ===================================================

    /// After `const`: `NAME ("is" type)? "=" expr ";"`.
    fn const_declaration(&mut self) -> PResult<ConstDecl> {
        let start = self.previous().span;
        let name = self.consume_binding_name("Expect constant name after \"const\".")?;
        let ty = if self.eat(TokenKind::Is) {
            Some(self.type_expr()?)
        } else {
            None
        };
        self.consume(TokenKind::Equal, "Expect \"=\" after constant name.")?;
        let value = self.expression()?;
        let end = self.consume(TokenKind::Semicolon, "Expect \";\" after constant declaration.")?;
        Ok(ConstDecl {
            hidden: false,
            name,
            ty,
            value,
            span: start.to(end.span),
        })
    }

    /// After `enum`: `Name = (a, b);` or `Name is Error = (a(message is string));`
    fn enum_declaration(&mut self) -> PResult<EnumDecl> {
        let keyword = self.previous().span;
        let name = self.consume_type_name("Expect enum name after \"enum\".")?;
        let generics = self.generic_params("enum", &name)?;
        if generics.iter().any(|g| g.bound.is_some()) {
            return Err(self.error_here(
                "Enum type parameter bounds are not supported; payload types are invariant.",
            ));
        }
        let role = if self.eat(TokenKind::Is) {
            Some(self.consume_type_name("Expect role name after \"is\" in an enum declaration.")?)
        } else {
            None
        };
        self.consume(TokenKind::Equal, "Expect \"=\" after enum name.")?;
        self.consume(TokenKind::LeftParen, "Expect \"(\" before enum cases.")?;
        let mut cases = Vec::new();
        let mut payloads = Vec::new();
        let mut case_spans = Vec::new();
        if !self.check(TokenKind::RightParen) {
            loop {
                let case = self.consume_member_identifier("Expect enum case name.")?;
                payloads.push(if self.check(TokenKind::LeftParen) {
                    self.parameter_list(ParamContext::Signature)?
                } else {
                    Vec::new()
                });
                case_spans.push(case.span.to(self.previous().span));
                cases.push(case);
                if !self.eat(TokenKind::Comma) {
                    break;
                }
                // `enum_cases = enum_case ("," enum_case)* trailing_comma?`, as
                // for parameters, arguments and literals (#594).
                if self.check(TokenKind::RightParen) {
                    break;
                }
            }
        }
        self.consume(TokenKind::RightParen, "Expect \")\" after enum cases.")?;
        let semicolon =
            self.consume(TokenKind::Semicolon, "Expect \";\" after enum declaration.")?;
        Ok(EnumDecl {
            hidden: false,
            name,
            generics,
            role,
            payloads,
            cases,
            case_spans,
            span: keyword.to(semicolon.span),
        })
    }

    fn async_test_block(&mut self) -> PResult<TestDecl> {
        let async_keyword = self.advance().span;
        self.advance(); // `test`: `check_async_test` saw it.
        let mut test = self.test_block(true)?;
        test.span = async_keyword.to(test.span);
        Ok(test)
    }

    /// After `test`: `"name" { body }`.
    fn test_block(&mut self, is_async: bool) -> PResult<TestDecl> {
        let keyword = self.previous().span;
        let name_token = self.consume(TokenKind::String, "Expect test name after \"test\".")?;
        let name = self.string_lit(&name_token);
        let body = if self.mode == ParseMode::Production {
            TestBody::Skipped(self.skip_braced_body("test block")?)
        } else {
            TestBody::Parsed(self.block()?)
        };
        let end = match &body {
            TestBody::Parsed(block) => block.span,
            TestBody::Skipped(span) => *span,
        };
        Ok(TestDecl {
            is_async,
            name,
            body,
            span: keyword.to(end),
        })
    }

    /// Production mode consumes test bodies as balanced braces
    /// without parsing their inner grammar (spec §14). Lexical errors were
    /// already reported for the whole file, so they still apply.
    fn skip_braced_body(&mut self, context: &str) -> PResult<Span> {
        let open = self.consume(
            TokenKind::LeftBrace,
            &format!("Expect \"{{\" before {context}."),
        )?;
        let start = self.pos;
        let mut depth = 1usize;
        loop {
            if self.is_at_end() {
                return Err(self.error_here(format!("Expect \"}}\" after {context}.")));
            }
            let token = self.advance();
            match token.kind {
                TokenKind::LeftBrace => depth += 1,
                TokenKind::RightBrace => {
                    depth -= 1;
                    if depth == 0 {
                        self.skipped.push(start..self.pos);
                        return Ok(open.span.to(token.span));
                    }
                }
                _ => {}
            }
        }
    }
}
