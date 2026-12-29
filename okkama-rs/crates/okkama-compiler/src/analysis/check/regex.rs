//! Regex literals (#1546): `text =~ m/…/`, `text !~ m/…/`, `text =~ s/…/…/` and `qr/…/`.
//!
//! The pattern alone gives the type of a match. Without capturing groups it is a `bool`. One group without a name
//! makes it that group's text, a `Maybe<string>`. Named groups make it a `bool` and are variables where the match is
//! certain: in the branch of an `if`, to the right in `&&`, after `confirm`, in a statement before its `if`, in the
//! body of a guarded `case`. With the flag `g` it is a traversal of every match.
//!
//! Such a variable is declared before the statement that holds the match, with a value nobody can read, and gets its
//! text when the match succeeds; the scopes here let no other place name it. Every mistake the compiler can mend it
//! reports with the text to write.

use super::expected::Expected;
use super::stmt::strip_grouping;
use super::Checker;
use crate::analysis::thir::{Block, Callee, Constant, Expr, ExprKind, LocalId, Stmt, StmtKind, UnaryOp};
use crate::analysis::ty::{EnumId, Ty};
use crate::source::Span;
use crate::syntax::ast;
use crate::syntax::regex::{RegexCommand, RegexLiteral};
use crate::syntax::token::{StrLiteral, StringForm, TokenKind};

mod habits;

pub(super) use habits::Found;

const NATIVES: &str = "std.runtime.regex";
const PATTERN: &str = "std.regex.pattern";
const SEARCH: &str = "std.regex.search";

/// A group of a successful match, not yet visible: its name and its variable.
pub(super) type Bound = (String, LocalId);

/// A match written in the source.
struct Written<'e> {
    subject: &'e ast::Expr,
    literal: &'e RegexLiteral,
    negated: bool,
    span: Span,
}

fn written(expr: &ast::Expr) -> Option<Written<'_>> {
    let expr = strip_grouping(expr);
    match &expr.kind {
        ast::ExprKind::RegexMatch { negated, subject, literal, .. } => {
            Some(Written { subject, literal, negated: *negated, span: expr.span })
        }
        _ => None,
    }
}

/// `qr/…/`.
fn quote_of(expr: &ast::Expr) -> Option<&RegexLiteral> {
    match &strip_grouping(expr).kind {
        ast::ExprKind::Regex(literal) => Some(literal),
        _ => None,
    }
}

impl Written<'_> {
    /// `=~ m/…/` without `g`.
    fn tests(&self) -> bool {
        !self.negated && self.literal.command == RegexCommand::Match && !self.literal.flags.global()
    }

    fn one_text(&self) -> bool {
        self.tests() && self.literal.gives_text()
    }
}

fn maybe_text() -> Ty {
    Ty::Variant(EnumId(0), vec![Ty::Str])
}

fn read(local: LocalId, ty: Ty, span: Span) -> Expr {
    Checker::typed(ExprKind::Local(local), ty, span)
}

fn boolean(value: bool, span: Span) -> Expr {
    Checker::typed(ExprKind::Constant(Constant::Bool(value)), Ty::Bool, span)
}

fn text(value: impl Into<String>, span: Span) -> Expr {
    Checker::typed(ExprKind::Constant(Constant::Str(value.into())), Ty::Str, span)
}

fn number(value: usize, span: Span) -> Expr {
    Checker::typed(ExprKind::Constant(Constant::Int(value.to_string())), Ty::Int, span)
}

fn some(value: Expr, span: Span) -> Expr {
    Checker::typed(ExprKind::VariantNew { case: 0, values: vec![value] }, maybe_text(), span)
}

fn none(span: Span) -> Expr {
    Checker::typed(ExprKind::VariantNew { case: 1, values: Vec::new() }, maybe_text(), span)
}

fn choice(condition: Expr, yes: Vec<Stmt>, no: Expr, ty: Ty, span: Span) -> Expr {
    let no = vec![Stmt { kind: StmtKind::Expr(no), span }];
    let kind = ExprKind::If {
        condition: Box::new(condition),
        then_block: Block { stmts: yes, span },
        else_block: Some(Block { stmts: no, span }),
    };
    Checker::typed(kind, ty, span)
}

fn bind(local: LocalId, value: Expr, span: Span) -> Stmt {
    Stmt { kind: StmtKind::Let { local, value, once: false }, span }
}

impl Checker<'_, '_> {
    pub(super) fn error_fixed(&mut self, at: Span, message: String, fix: Span, text: String) {
        self.reg.set_module(self.module);
        self.reg.error_fixed(at, message, fix, text);
    }

    /// The source at `span`, or `other` where there is none.
    pub(super) fn source_or(&self, span: Span, other: &str) -> String {
        self.reg.source_text(self.module, span).unwrap_or(other).to_string()
    }

    /// A call of a native action of `runtime/regex`.
    fn regex_native(&self, name: &str, args: Vec<Expr>, span: Span) -> Expr {
        let native = self.reg.find_qualified_native(self.module, NATIVES, name).expect("a regex imports runtime/regex");
        let ty = self.reg.natives[native].result.clone().expect("the natives of a regex give a value");
        Self::typed(ExprKind::Call { callee: Callee::Native(native), args, order: None, defaulted: Box::default() }, ty, span)
    }

    /// A variable no source can name.
    fn hidden(&mut self, ty: Ty, span: Span) -> LocalId {
        let name = ast::Name { text: format!("$regex{}", self.locals.len()), span };
        self.new_local(&name, ty, false)
    }

    /// `qr/…/`: `Regex(pattern, flags)`.
    pub(super) fn regex_value(&mut self, literal: &RegexLiteral) -> Expr {
        let expr = quoted(literal);
        self.value(&expr, Expected::Free)
    }

    /// The text before `=~`.
    fn regex_subject(&mut self, found: &Written<'_>) -> Expr {
        let value = self.value(found.subject, Expected::Required(&Ty::Str));
        let ty = Self::ty_of(&value).taken();
        if ty == Ty::Str || ty.is_error() || value.diverges {
            return value;
        }
        let span = found.subject.span;
        let source = self.source_or(span, "text");
        let message = format!("A regex looks at a string, not at {}.", self.type_name(&ty));
        let mended = match &ty {
            Ty::Int | Ty::Byte | Ty::Float | Ty::Rat | Ty::Char => Some(format!("string({source})")),
            ty if *ty == maybe_text() => Some(format!("({source} else \"\")")),
            _ => None,
        };
        match mended {
            Some(mended) => self.error_fixed(span, format!("{message} Write: {mended}"), span, mended),
            None => self.error(span, message),
        }
        Self::poisoned(span)
    }

    /// A match or a substitution, and the variables of its groups.
    pub(super) fn regex_match(&mut self, expr: &ast::Expr) -> (Expr, Vec<Bound>) {
        let found = written(expr).expect("a match");
        let (literal, span) = (found.literal, found.span);
        // Every form but `m/…/g` (which goes through RegexMatches) calls runtime/regex. Without it (a program lowered
        // on its own, or a std root without the module) there is nothing to call: a diagnostic, not a panic in
        // `regex_native` (#1648).
        let every = literal.command != RegexCommand::Substitute && literal.flags.global();
        if !every && self.reg.find_qualified_native(self.module, NATIVES, "regex_literal_test").is_none() {
            self.error(span, "A regex needs the standard library module runtime/regex, which is not loaded.");
            return (Self::poisoned(span), Vec::new());
        }
        let subject = self.regex_subject(&found);
        let diverges = subject.diverges;
        let pattern = text(&literal.pattern, literal.span);
        let flags = number(literal.flags.bits().into(), literal.span);
        let (mut value, bound) = match literal.command {
            RegexCommand::Substitute => {
                let every = boolean(literal.flags.global(), literal.span);
                let template = text(literal.template(), literal.span);
                (self.regex_native("regex_literal_replaced", vec![pattern, flags, template, every, subject], span), Vec::new())
            }
            _ if literal.flags.global() => (self.every_match(literal, subject, span), Vec::new()),
            _ if found.negated => {
                let test = self.regex_native("regex_literal_test", vec![pattern, flags, subject], span);
                (Self::typed(ExprKind::Unary { op: UnaryOp::Not, operand: Box::new(test) }, Ty::Bool, span), Vec::new())
            }
            _ => self.groups(&found, pattern, flags, subject),
        };
        value.diverges |= diverges;
        if found.tests() {
            self.keep_match(found.subject.span, literal, span);
        }
        for group in literal.named() {
            self.group_names.push(group.name.clone().expect("a named group"));
        }
        (value, bound)
    }

    /// `text =~ m/…/g`: `RegexMatches(origin: text, regex: qr/…/)`.
    fn every_match(&mut self, literal: &RegexLiteral, subject: Expr, span: Span) -> Expr {
        if Self::ty_of(&subject).is_error() {
            return subject;
        }
        self.push_scope();
        let name = ast::Name { text: format!("$regex{}", self.locals.len()), span: subject.span };
        let local = self.declare(&name, Ty::Str, false);
        let argument = |name: &str, value: ast::Expr| ast::Argument {
            name: Some(ast::Name { text: name.into(), span }),
            span: value.span,
            value,
            shorthand: false,
        };
        let origin = ast::Expr { kind: ast::ExprKind::Name(name), span: subject.span };
        let call = ast::Expr {
            kind: ast::ExprKind::Call {
                key: None, callee: Box::new(member(SEARCH, &["RegexMatches"], span)),
                args: vec![argument("origin", origin), argument("regex", quoted(literal))],
            },
            span,
        };
        let value = self.value(&call, Expected::Free);
        self.pop_scope();
        let ty = Self::ty_of(&value);
        let stmts = vec![bind(local, subject, span), Stmt { kind: StmtKind::Expr(value), span }];
        Self::typed(ExprKind::Block(Block { stmts, span }), ty, span)
    }

    /// A match without `g`: a `bool`, the text of its one group, or a `bool` with variables.
    fn groups(&mut self, found: &Written<'_>, pattern: Expr, flags: Expr, subject: Expr) -> (Expr, Vec<Bound>) {
        let (literal, span) = (found.literal, found.span);
        if literal.groups.is_empty() {
            return (self.regex_native("regex_literal_test", vec![pattern, flags, subject], span), Vec::new());
        }
        let names = literal.named().count();
        let single = names == 0 && literal.groups.len() == 1;
        if names < literal.groups.len() && !single {
            self.unnamed_groups(found, names);
        }
        let origin = self.hidden(Ty::Str, span);
        let call = self.regex_native("regex_literal_query", vec![pattern, flags, read(origin, Ty::Str, span)], span);
        let query_ty = Self::ty_of(&call);
        let query = self.hidden(query_ty.clone(), span);
        let stmts = vec![bind(origin, subject, span), bind(query, call, span)];
        let query = || read(query, query_ty.clone(), span);
        let group_text = |checker: &Self, index: usize| {
            checker.regex_native("regex_query_text", vec![query(), number(index, span), read(origin, Ty::Str, span)], span)
        };
        let matched = |checker: &Self, index: usize| checker.regex_native("regex_query_group", vec![query(), number(index, span)], span);
        let finish = |mut stmts: Vec<Stmt>, value: Expr| {
            let ty = Self::ty_of(&value);
            stmts.push(Stmt { kind: StmtKind::Expr(value), span });
            Self::typed(ExprKind::Block(Block { stmts, span }), ty, span)
        };
        if single {
            let yes = some(group_text(self, 1), span);
            let yes = vec![Stmt { kind: StmtKind::Expr(yes), span }];
            let value = choice(matched(self, 1), yes, none(span), maybe_text(), span);
            return (finish(stmts, value), Vec::new());
        }
        let mut bound = Vec::new();
        let mut yes = Vec::new();
        for (index, group) in literal.groups.iter().enumerate() {
            let Some(name) = &group.name else { continue };
            self.group_name(name, group.span);
            let ty = if group.always { Ty::Str } else { maybe_text() };
            let local = self.new_local(&ast::Name { text: name.clone(), span: group.span }, ty.clone(), false);
            let (before, value) = if group.always {
                (text("", group.span), group_text(self, index + 1))
            } else {
                let present = vec![Stmt { kind: StmtKind::Expr(some(group_text(self, index + 1), span)), span }];
                (none(group.span), choice(matched(self, index + 1), present, none(span), ty, span))
            };
            self.group_locals.push(local);
            self.before.push(bind(local, before, group.span));
            yes.push(Stmt { kind: StmtKind::Rebind { local, value }, span });
            bound.push((name.clone(), local));
        }
        yes.push(Stmt { kind: StmtKind::Expr(boolean(true, span)), span });
        let value = choice(matched(self, 0), yes, boolean(false, span), Ty::Bool, span);
        (finish(stmts, value), bound)
    }

    /// Several groups, and not every one has a name.
    fn unnamed_groups(&mut self, found: &Written<'_>, names: usize) {
        let literal = found.literal;
        let place = literal.groups.iter().find(|group| group.name.is_none()).expect("an unnamed group").span;
        let named = literal.with_names();
        if names == 0 {
            let message = format!(
                "A match with several groups gives each a name, and each is a variable where the match is certain. Write: {named}. To keep the numbers, take the match itself: {}.first({})",
                literal.as_quote(),
                self.source_or(found.subject.span, "text"),
            );
            return self.error_fixed(place, message, literal.span, named);
        }
        let plain = literal.without_captures();
        let message = format!("This group has no name, and others have. Parentheses that only group are (?:…). Write: {plain}, or give it a name: {named}");
        self.error_fixed(place, message, literal.span, plain);
    }

    /// The name of a group becomes a variable: it must be free and not a word of the language.
    fn group_name(&mut self, name: &str, span: Span) {
        let mended = format!("found_{name}");
        let reason = if TokenKind::keyword(name).is_some() || matches!(name, "endl" | "std") {
            "is a word of the language"
        } else if self.names_local(name) {
            "is already a variable here"
        } else {
            return;
        };
        let message = format!("A group becomes a variable, and \"{name}\" {reason}. Name the group otherwise. Write: (?<{mended}>…)");
        self.error_fixed(span, message, span, mended);
    }

    /// Whether `name` is a variable in sight; unlike [`Checker::local`], it captures nothing.
    fn names_local(&self, name: &str) -> bool {
        let (visible, inherited) = self.outer_view();
        let outer = self.outer.as_ref().filter(|_| self.barrier.is_none());
        visible.contains_key(name) || inherited.contains_key(name) || outer.is_some_and(|outer| outer.visible.contains_key(name))
    }

    /// Makes the groups of a certain match visible in the current scope.
    pub(super) fn bind_groups(&mut self, bound: Vec<Bound>) {
        let scope = self.scopes.last_mut().expect("statements run inside a scope");
        scope.extend(bound);
    }

    /// A condition: a `bool`, and the groups that are certain when it is true.
    pub(super) fn condition(&mut self, expr: &ast::Expr, what: &str) -> (Expr, Vec<Bound>) {
        let inner = strip_grouping(expr);
        if let ast::ExprKind::Binary { op: ast::BinaryOp::And, left, right, .. } = &inner.kind {
            return self.conjunction(left, right, inner.span);
        }
        let Some(found) = written(inner) else {
            let value = self.value(expr, Expected::Required(&Ty::Bool));
            if self.regex_condition(expr, &Self::ty_of(&value), what) {
                return (Self::poisoned(expr.span), Vec::new());
            }
            // #1604: a Maybe is not a condition; `if let` tests it and names the value.
            let ty = Self::ty_of(&value).taken();
            if what == "If condition" && matches!(ty, Ty::Variant(EnumId(0), _)) {
                let source = self.source_or(expr.span, "value");
                let found = self.type_name(&ty);
                self.error(
                    expr.span,
                    format!("{what} must be bool, got {found}. To run the block when it holds a value, and name the value, write: if let value = {source} {{ … }}"),
                );
                return (Self::poisoned(expr.span), Vec::new());
            }
            self.expect(&value, &Ty::Bool, expr.span, what);
            return (value, Vec::new());
        };
        let literal = found.literal;
        let (value, bound) = self.regex_match(inner);
        if Self::ty_of(&value).is_error() || value.diverges {
            return (value, bound);
        }
        let subject = self.source_or(found.subject.span, "text");
        if found.one_text() {
            let plain = literal.without_captures();
            let mut message = format!("{what} must be bool, and this match gives the text of its group, a Maybe<string>. To only test, do not capture. Write: {plain}");
            if what != "Operand of ||" {
                message.push_str(&format!(". To use the text here, name the group: {}", literal.with_names()));
            }
            self.error_fixed(literal.span, message, literal.span, plain);
        } else if literal.command == RegexCommand::Substitute {
            let test = literal.as_match();
            let message = format!("{what} must be bool, and s/…/…/ gives the new string. To ask whether the pattern matches, write: {subject} =~ {}", without_global(&test));
            self.error_fixed(literal.span, message, literal.span, without_global(&test));
        } else if literal.flags.global() {
            let once = literal.without_flag('g');
            let message = format!(
                "{what} must be bool, and the flag \"g\" asks for every match. To test, remove it. Write: {once}. To walk the matches: for {subject} =~ {} -> found {{ … }}",
                literal.text()
            );
            self.error_fixed(literal.span, message, literal.span, once);
        } else {
            self.expect(&value, &Ty::Bool, expr.span, what);
            return (value, bound);
        }
        (Self::poisoned(expr.span), bound)
    }

    /// `left && right`: the groups of `left` are certain in `right`, and the groups of both after them.
    pub(super) fn conjunction(&mut self, left: &ast::Expr, right: &ast::Expr, span: Span) -> (Expr, Vec<Bound>) {
        let (lhs, mut bound) = self.condition(left, "Operand of &&");
        self.push_scope();
        self.bind_groups(bound.clone());
        let (rhs, more) = self.condition(right, "Operand of &&");
        self.pop_scope();
        bound.extend(more);
        let diverges = lhs.diverges;
        let kind = ExprKind::Logical { and: true, left: Box::new(lhs), right: Box::new(rhs) };
        let mut value = Self::typed(kind, Ty::Bool, span);
        value.diverges = diverges;
        (value, bound)
    }

    /// `!(text =~ m/(…)/)`: what `!` was meant for. `false` when `operand` is something else.
    pub(super) fn negated_text(&mut self, operand: &ast::Expr, span: Span) -> bool {
        let Some(found) = written(operand).filter(Written::one_text) else { return false };
        let mended = format!("{} !~ {}", self.source_or(found.subject.span, "text"), found.literal.without_captures());
        let message = format!("This match gives the text of its group, a Maybe<string>, not a bool. Write: {mended}");
        self.error_fixed(span, message, span, mended);
        true
    }

    /// A `for` over a match without `g`, reported.
    pub(super) fn single_source(&mut self, source: &ast::Expr) -> Option<Expr> {
        let found = written(source).filter(Written::tests)?;
        let mended = found.literal.with_flag('g');
        let message = format!("A \"for\" walks every match, which the flag \"g\" asks for. Write: {mended}");
        self.error_fixed(found.literal.span, message, found.literal.span, mended);
        Some(Self::poisoned(found.span))
    }

    /// A statement that is only a match or a substitution does nothing.
    pub(super) fn unused_match(&mut self, expr: &ast::Expr) {
        let Some(found) = written(expr) else { return };
        let literal = found.literal;
        let source = self.source_or(found.span, "text =~ …");
        if literal.command == RegexCommand::Substitute {
            let mended = format!("let changed = {source}");
            let message = format!("The new string is not used: s/…/…/ returns it and leaves the old one as it was. Write: {mended}");
            self.error_fixed(found.span, message, found.span, mended);
        } else if literal.named().next().is_some() && found.tests() {
            let mended = format!("confirm {source} else panic \"no match\"");
            let message = format!("The match is not used. Its groups have values where it is certain: in the branch of an \"if\", or after a \"confirm\". Write: {mended}");
            self.error_fixed(found.span, message, found.span, mended);
        } else {
            self.error(found.span, "The result of the match is not used. Test it with \"if\" or \"confirm\", or give it a name with \"let\".");
        }
    }

    /// `case m/…/` (#1580): the regex literal of a case that is one, as the parser leaves it.
    pub(super) fn regex_case(case: &ast::MatchCase) -> Option<&RegexLiteral> {
        match case.patterns.as_slice() {
            [pattern] => quote_of(pattern).filter(|literal| literal.command == RegexCommand::Match),
            _ => None,
        }
    }

    /// The subject of a match with a regex case, as the guards name it: a name is read again, as an explicit
    /// `case _ if name =~ m/…/` reads it; any other subject is evaluated once into a hidden local, bound by the
    /// returned statement before the match. A subject that is not a string is refused here: `None`.
    pub(super) fn regex_case_subject(&mut self, written: &ast::Expr, subject: Expr) -> Option<(Option<Stmt>, Expr, ast::Name)> {
        let ty = Self::ty_of(&subject).taken();
        let span = written.span;
        if ty != Ty::Str && !ty.is_error() && !subject.diverges {
            let source = self.source_or(span, "text");
            let message = format!("A regex case looks at a string, and the subject is {}.", self.type_name(&ty));
            let mended = match &ty {
                Ty::Int | Ty::Byte | Ty::Float | Ty::Rat | Ty::Char => Some(format!("string({source})")),
                ty if *ty == maybe_text() => Some(format!("({source} else \"\")")),
                _ => None,
            };
            match mended {
                Some(mended) => self.error_fixed(span, format!("{message} Write: match {mended} {{ … }}"), span, mended),
                None => self.error(span, message),
            }
            return None;
        }
        if let ast::ExprKind::Name(name) = &strip_grouping(written).kind {
            return Some((None, subject, name.clone()));
        }
        let name = ast::Name { text: format!("$match{}", self.locals.len()), span };
        let local = self.declare(&name, ty.clone(), false);
        Some((Some(bind(local, subject, span)), read(local, ty, span), name))
    }

    /// The guard of `case m/…/ if guard`: `subject =~ m/…/ && guard`, so the groups are variables in the guard
    /// and the body, and a false guard goes on to the next case without a second search.
    pub(super) fn regex_case_guard(
        &mut self,
        literal: &RegexLiteral,
        pattern: &ast::Expr,
        subject: &ast::Name,
        guard: Option<&ast::Expr>,
        bindings: &mut Vec<Stmt>,
    ) -> Block {
        let at = literal.span;
        let refusal = if literal.flags.global() {
            let once = literal.without_flag('g');
            let source = self.source_or(subject.span, "text");
            Some((
                format!(
                    "A regex case tests one match, and the flag \"g\" asks for every match. Remove it. Write: {once}. To walk the matches: for {source} =~ {} -> found {{ … }}",
                    literal.text()
                ),
                once,
            ))
        } else if literal.groups.iter().any(|group| group.name.is_none()) {
            let plain = literal.without_captures();
            Some((
                format!(
                    "A regex case binds named groups only; a group without a name gives its text as a Maybe<string>. Parentheses that only group are (?:…). Write: {plain}, or give it a name: {}",
                    literal.with_names()
                ),
                plain,
            ))
        } else {
            None
        };
        if let Some((message, mended)) = refusal {
            self.error_fixed(at, message, at, mended);
            // The named groups are poisoned names: no echo in the guard or the body.
            for group in literal.named() {
                let name = ast::Name { text: group.name.clone().expect("a named group"), span: group.span };
                let local = self.declare(&name, Ty::Error, false);
                bindings.push(Stmt { kind: StmtKind::Let { local, value: Self::poisoned(group.span), once: false }, span: group.span });
            }
            if let Some(guard) = guard {
                let _ = self.condition(guard, "Guard");
            }
            let mut stmts = bindings.clone();
            stmts.push(Stmt { kind: StmtKind::Expr(Self::poisoned(pattern.span)), span: pattern.span });
            return Block { stmts, span: pattern.span };
        }
        let name = ast::Expr { kind: ast::ExprKind::Name(subject.clone()), span: subject.span };
        let test = ast::Expr {
            kind: ast::ExprKind::RegexMatch { negated: false, op_span: at, subject: Box::new(name), literal: Box::new(literal.clone()) },
            span: pattern.span,
        };
        let (mut value, mut bound) = self.condition(&test, "Guard");
        let mut span = pattern.span;
        if let Some(guard) = guard {
            self.push_scope();
            self.bind_groups(bound.clone());
            let (rhs, more) = self.condition(guard, "Guard");
            self.pop_scope();
            bound.extend(more);
            span = span.to(guard.span);
            let diverges = value.diverges;
            value = Self::typed(ExprKind::Logical { and: true, left: Box::new(value), right: Box::new(rhs) }, Ty::Bool, span);
            value.diverges = diverges;
        }
        self.guard_block(value, bound, bindings, span)
    }

    /// Why a name that is a group of some match has no value where it is read.
    pub(super) fn group_out_of_sight(&self, name: &str) -> Option<String> {
        self.group_names.iter().any(|known| known == name).then(|| {
            format!("The group \"{name}\" has no value here: its match may not have happened. It is a variable in the branch of \"if text =~ m/…/\", to the right of it in \"&&\", in the body of \"for … -> x if x =~ m/…/\", in the element of \"[x if text =~ m/…/]\", in the guard and body of \"case m/…/\" and after \"confirm text =~ m/…/ else throw …\"")
        })
    }
}

/// `m/…/` without the flag `g`, in its spelling.
fn without_global(text: &str) -> String {
    let end = text.rfind(['/', '}']).map_or(0, |at| at + 1);
    format!("{}{}", &text[..end], text[end..].replace('g', ""))
}

/// `space.names…` as the source would name it through the hidden import.
fn member(space: &str, names: &[&str], span: Span) -> ast::Expr {
    let mut expr = ast::Expr { kind: ast::ExprKind::Name(ast::Name { text: space.into(), span }), span };
    for name in names {
        expr = ast::Expr {
            kind: ast::ExprKind::Get { object: Box::new(expr), name: ast::Name { text: (*name).into(), span } },
            span,
        };
    }
    expr
}

/// `Regex("…", [flags])`.
fn quoted(literal: &RegexLiteral) -> ast::Expr {
    let span = literal.span;
    let pattern = ast::Expr {
        kind: ast::ExprKind::Literal(ast::Literal::String(StrLiteral { value: literal.pattern.clone(), form: StringForm::Quoted })),
        span,
    };
    let argument = |value| ast::Argument { name: None, value, span, shorthand: false };
    let mut args = vec![argument(pattern)];
    let flags: Vec<ast::Expr> = ["ascii", "ignore_case", "multiline", "dot_all", "verbose"]
        .iter()
        .enumerate()
        .filter(|(bit, _)| literal.flags.bits() & (1 << bit) != 0)
        .map(|(_, name)| member(PATTERN, &["RegexFlag", name], span))
        .collect();
    if !flags.is_empty() {
        args.push(argument(ast::Expr { kind: ast::ExprKind::Array { elements: flags }, span }));
    }
    ast::Expr { kind: ast::ExprKind::Call { key: None, callee: Box::new(member(PATTERN, &["Regex"], span)), args }, span }
}
