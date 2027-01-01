//! The typed abstract syntax tree.
//!
//! The AST is a faithful, purely syntactic representation of one source
//! file. It contains no symbol tables, resolved names, computed types or
//! runtime values. It stays close to the source: `async`, casts, projections,
//! functional suffixes and `test`/`fake` blocks are kept as written. The parser
//! does rewrite a few forms into ordinary nodes: `test.throws`/`test.case` and the
//! compact `if`/`case` (#921), which keep their spans.
//!
//! Every node carries the byte [`Span`] of the source text it was parsed
//! from. Names are [`Name`] values (text plus span). Declarations, statements,
//! expressions and type expressions are separate types:
//!
//! * [`Program`], [`Item`] and the declaration structs in this module;
//! * statements in [`stmt`];
//! * expressions in [`expr`];
//! * type expressions in [`types`].

pub mod expr;
pub mod stmt;
pub mod types;

pub use expr::*;
pub use stmt::*;
pub use types::*;

use crate::source::Span;
use crate::syntax::token::StrLiteral;

/// A name token: identifier, type name, contextual keyword-shaped label, ...
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Name {
    pub text: String,
    pub span: Span,
}

/// A string literal used in a declaration (import path, test name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StringLit {
    pub literal: StrLiteral,
    pub span: Span,
}

/// One parsed source file.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub module: ModuleDecl,
    /// Imports always precede declarations; the grammar enforces the order.
    pub imports: Vec<ImportDecl>,
    pub items: Vec<Item>,
    pub span: Span,
}

/// `module app/api v1.2.3;` or `module app/api;`
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleDecl {
    /// Path segments (`app`, `api`).
    pub path: Vec<Name>,
    /// Optional: a blade project keeps its version in `blade.toml`.
    pub version: Option<Version>,
    pub span: Span,
}

/// `vMAJOR.MINOR.PATCH`, kept as the source spelling of each component.
///
/// The lexer has no version token: `v1.0.0` arrives as `v1`, `.`, `0.0`
/// (a float). The parser reassembles the components and keeps their exact
/// spelling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: String,
    pub minor: String,
    pub patch: String,
    pub span: Span,
}

impl Version {
    /// `v1.0.0`
    pub fn text(&self) -> String {
        format!("v{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl ModuleDecl {
    /// `v1.0.0`, or an empty string for a module without a version.
    pub fn version_text(&self) -> String {
        self.version
            .as_ref()
            .map_or_else(String::new, Version::text)
    }

    /// ABI major of native symbols (§5.9); a module without a version is major `0`.
    pub fn major(&self) -> &str {
        self.version
            .as_ref()
            .map_or("0", |version| version.major.as_str())
    }
}

/// `import "path" as alias take a, b;`
#[derive(Clone, Debug, PartialEq)]
pub struct ImportDecl {
    pub path: StringLit,
    pub alias: Option<Name>,
    pub take: Vec<Name>,
    /// For a folder (`"DIR/*"`, #1534) without `take`: every `NAME` the file writes as `namespace.NAME`. The walk of
    /// the imports loads the folder's files that declare them.
    pub uses: Vec<String>,
    /// In a production parse: only the skipped tests of the file write its names (#1934). The walk of the imports
    /// leaves it out.
    pub tests_only: bool,
    pub span: Span,
}

impl ImportDecl {
    /// `DIR` of `import "DIR/*"` (#1534); `None` for the import of one file.
    pub fn folder(&self) -> Option<&str> {
        self.path.literal.value.strip_suffix("/*")
    }

    /// The name its declarations are written with: the alias, or the last part of the path.
    pub fn namespace(&self) -> &str {
        if let Some(alias) = &self.alias {
            return &alias.text;
        }
        let path = self.path.literal.value.as_str();
        let path = self.folder().or_else(|| path.strip_suffix(".ok")).unwrap_or(path);
        path.rsplit('/').next().unwrap_or(path)
    }
}

/// A module-scope declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Object(ObjectDecl),
    Role(RoleDecl),
    Enum(EnumDecl),
    Test(TestDecl),
    NativeAction(NativeActionDecl),
    NativeObject(NativeObjectDecl),
    /// `shows Owner::Name { ... }` declared outside its owner.
    Cap(CapDecl),
    /// The entry point. The grammar allows only `main()` at module scope.
    Action(ActionDecl),
    /// `const NAME = value;` (#153).
    Const(ConstDecl),
}

impl Item {
    pub fn span(&self) -> Span {
        match self {
            Item::Object(decl) => decl.span,
            Item::Role(decl) => decl.span,
            Item::Enum(decl) => decl.span,
            Item::Test(decl) => decl.span,
            Item::NativeAction(decl) => decl.span,
            Item::NativeObject(decl) => decl.span,
            Item::Cap(decl) => decl.span,
            Item::Action(decl) => decl.span,
            Item::Const(decl) => decl.span,
        }
    }
}

/// A generic declaration parameter `T` or `T: Bound<T>`.
#[derive(Clone, Debug, PartialEq)]
pub struct GenericParam {
    pub name: Name,
    pub bound: Option<TypeExpr>,
    pub span: Span,
}

/// `object Name<T> does Role, Other { members }`
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectDecl {
    /// `hidden object`: not visible outside its module.
    pub hidden: bool,
    pub name: Name,
    pub generics: Vec<GenericParam>,
    pub roles: Vec<TypeExpr>,
    pub members: Vec<ObjectMember>,
    pub span: Span,
}

/// A member of an object body (also used for role `fake` bodies).
#[derive(Clone, Debug, PartialEq)]
pub enum ObjectMember {
    Has(HasDecl),
    Cap(CapDecl),
    Constructor(ConstructorDecl),
    Destroy(DestroyDecl),
    Test(TestDecl),
    Action(ActionDecl),
}

impl ObjectMember {
    pub fn span(&self) -> Span {
        match self {
            ObjectMember::Has(decl) => decl.span,
            ObjectMember::Cap(decl) => decl.span,
            ObjectMember::Constructor(decl) => decl.span,
            ObjectMember::Destroy(decl) => decl.span,
            ObjectMember::Test(decl) => decl.span,
            ObjectMember::Action(decl) => decl.span,
        }
    }
}

/// `has a, b is Type = default;` — the type and the default are optional.
#[derive(Clone, Debug, PartialEq)]
pub struct HasDecl {
    pub names: Vec<Name>,
    pub ty: Option<TypeExpr>,
    pub default: Option<Expr>,
    pub span: Span,
}

/// `shows Name { field is T { body } ... }` inside an object, or
/// `shows Owner::Name { ... }` at module scope.
#[derive(Clone, Debug, PartialEq)]
pub struct CapDecl {
    pub owner: Option<Name>,
    pub name: Name,
    pub fields: Vec<ComputedField>,
    pub span: Span,
}

/// `name is Type { body }` inside a cap.
#[derive(Clone, Debug, PartialEq)]
pub struct ComputedField {
    pub name: Name,
    pub ty: TypeExpr,
    pub body: Block,
    pub span: Span,
}

/// A constructor declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct ConstructorDecl {
    pub name: Name,
    pub form: ConstructorForm,
    pub span: Span,
}

/// The three constructor shapes are syntactically distinct and stay so:
/// `Name(a is int) { }` is `Full`, `Name(:a, :b);` / `Name(:a) { }` is
/// `Shorthand`, and `Name();` is a `Shorthand` with no fields (which differs
/// from the full form `Name() {}`).
#[derive(Clone, Debug, PartialEq)]
pub enum ConstructorForm {
    Full {
        params: Vec<Param>,
        body: Block,
    },
    Shorthand {
        fields: Vec<Name>,
        body: Option<Block>,
    },
}

/// `destroy { ... }` or `async destroy { ... }` (#154).
#[derive(Clone, Debug, PartialEq)]
pub struct DestroyDecl {
    pub is_async: bool,
    pub body: Block,
    pub span: Span,
}

/// `test "name" { }` or `async test "name" { }`.
#[derive(Clone, Debug, PartialEq)]
pub struct TestDecl {
    pub is_async: bool,
    pub name: StringLit,
    pub body: TestBody,
    pub span: Span,
}

/// Test bodies are fully parsed in [`ParseMode::Full`]. In
/// [`ParseMode::Production`] the language skips their inner grammar (only
/// balanced braces are required), and the body is recorded as `Skipped`.
/// A fake's body is parsed in both modes (#1494).
///
/// [`ParseMode::Full`]: crate::syntax::ParseMode::Full
/// [`ParseMode::Production`]: crate::syntax::ParseMode::Production
#[derive(Clone, Debug, PartialEq)]
pub enum TestBody {
    Parsed(Block),
    Skipped(Span),
}

/// Who may call an action: anyone, or (`hidden`, #365) only the object's own
/// actions through `self`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Visibility {
    Public,
    Hidden,
}

impl Visibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Visibility::Public => "public",
            Visibility::Hidden => "hidden",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActionDecl {
    pub keyed: Option<Box<(Option<Name>, Expr)>>,
    /// Written direct receiver of `by field;` (#1586); body is synthesized during analysis.
    pub delegate: Option<Name>,
    /// Common source extent of a written delegation group. Each action keeps its own signature.
    pub delegation_group: Option<Span>,
    pub is_async: bool,
    pub visibility: Visibility,
    pub name: Name,
    pub params: Vec<Param>,
    pub result: ResultSpec,
    pub body: Block,
    pub span: Span,
}

/// `name is Type` or the variadic `name is ...Type`.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: Name,
    pub variadic: bool,
    pub ty: TypeExpr,
    pub span: Span,
    /// Written `a, b is T` (#232): this parameter's type is written once,
    /// after the next one's name — kept so `okkama fmt` keeps the grouping.
    pub shares_type: bool,
    /// `name is T = value` (#149): the value when a call leaves this trailing
    /// parameter out, evaluated at each such call in the declaration's scope.
    pub default: Option<Expr>,
}

/// `role Name<T> { signatures, fake, tests }`
#[derive(Clone, Debug, PartialEq)]
pub struct RoleDecl {
    /// `hidden role`: not visible outside its module.
    pub hidden: bool,
    pub name: Name,
    pub generics: Vec<GenericParam>,
    pub members: Vec<RoleMember>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RoleMember {
    Signature(ActionSignature),
    Fake(FakeDecl),
    Test(TestDecl),
}

impl RoleMember {
    pub fn span(&self) -> Span {
        match self {
            RoleMember::Signature(decl) => decl.span,
            RoleMember::Fake(decl) => decl.span,
            RoleMember::Test(decl) => decl.span,
        }
    }
}

/// A bodyless action signature in a role.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionSignature {
    pub is_async: bool,
    pub name: Name,
    pub params: Vec<Param>,
    pub result: ResultSpec,
    pub span: Span,
}

/// `fake { object members }` inside a role: an implementation of the role usable everywhere (`Role.fake()`,
/// #1494), so its body is parsed in every mode.
#[derive(Clone, Debug, PartialEq)]
pub struct FakeDecl {
    pub members: Vec<ObjectMember>,
    pub span: Span,
}

/// `const NAME is Type = value;`: a module constant the compiler computes
/// (#153); `hidden const` keeps it inside its module.
#[derive(Clone, Debug, PartialEq)]
pub struct ConstDecl {
    pub hidden: bool,
    pub name: Name,
    pub ty: Option<TypeExpr>,
    pub value: Expr,
    pub span: Span,
}

/// `enum Name = (a, b);`
#[derive(Clone, Debug, PartialEq)]
pub struct EnumDecl {
    /// `hidden enum`: not visible outside its module.
    pub hidden: bool,
    pub name: Name,
    pub generics: Vec<GenericParam>,
    /// `enum Name is Error = (...)`: роль, которую делают значения enum.
    pub role: Option<Name>,
    pub payloads: Vec<Vec<Param>>,
    pub cases: Vec<Name>,
    /// Each case through the end of its payload: `okkama fmt` looks for a
    /// trailing comma after the last one, as in every other list (#594).
    pub case_spans: Vec<Span>,
    pub span: Span,
}

/// `native async? name(params) is Result;`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeActionDecl {
    pub is_async: bool,
    pub name: Name,
    pub params: Vec<Param>,
    pub result: ResultSpec,
    pub span: Span,
}

/// `native object Name;`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeObjectDecl {
    pub name: Name,
    pub span: Span,
}
