//! What a position expects of an expression's type (#1553).

use crate::analysis::ty::Ty;

/// The type an expression is checked against.
///
/// Two different things reach an expression from outside. A declared boundary
/// (`let x is T`, a parameter, a field, an action's result) *requires* its
/// type: a computation under it may take the type as its own, so a `reduce`
/// accumulates a role, and `[]` is an `@T`. A position that converts the
/// finished value (a `...string` tail takes any value through its `string()`,
/// `rat(n, d)` takes an `int` or a `byte`) only *hints* at a type: the hint
/// supplies what the expression does not say itself (`Maybe.none`, an empty
/// source, an initial value that never arrives) and never overrides a type it
/// has. The position checks and converts the result; nothing under a hint does.
#[derive(Clone, Copy, Debug)]
pub(in crate::analysis) enum Expected<'t> {
    /// Nothing is known: the expression's own type is the answer.
    Free,
    /// The value must have this type.
    Required(&'t Ty),
    /// The value may have any type; this one fills in what is missing.
    Hint(&'t Ty),
}

impl<'t> Expected<'t> {
    /// A boundary whose type may be unknown.
    pub fn required(ty: Option<&'t Ty>) -> Self {
        ty.map_or(Expected::Free, Expected::Required)
    }

    /// The type, required or hinted: for a form that only reads what fits it
    /// (`@T` for an array literal, an action type for a bound action) and is
    /// checked by its position afterwards.
    pub fn ty(self) -> Option<&'t Ty> {
        match self {
            Expected::Free => None,
            Expected::Required(ty) | Expected::Hint(ty) => Some(ty),
        }
    }

    /// The same strength for another type, such as `T` for `Maybe<T>`.
    pub fn with<'u>(self, ty: Option<&'u Ty>) -> Expected<'u> {
        match (self, ty) {
            (Expected::Free, _) | (_, None) => Expected::Free,
            (Expected::Required(_), Some(ty)) => Expected::Required(ty),
            (Expected::Hint(_), Some(ty)) => Expected::Hint(ty),
        }
    }

    pub fn cloned(self) -> ExpectedTy {
        match self {
            Expected::Free => ExpectedTy::Free,
            Expected::Required(ty) => ExpectedTy::Required(ty.clone()),
            Expected::Hint(ty) => ExpectedTy::Hint(ty.clone()),
        }
    }
}

/// An [`Expected`] that owns its type, kept by a loop for its `last` values.
#[derive(Clone, Debug)]
pub(in crate::analysis) enum ExpectedTy {
    Free,
    Required(Ty),
    Hint(Ty),
}

impl ExpectedTy {
    pub fn as_ref(&self) -> Expected<'_> {
        match self {
            ExpectedTy::Free => Expected::Free,
            ExpectedTy::Required(ty) => Expected::Required(ty),
            ExpectedTy::Hint(ty) => Expected::Hint(ty),
        }
    }
}
