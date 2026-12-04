//! Семантические типы Okkama.
//!
//! В отличие от типов OIR, generic-объявление здесь одно: `Box<T>` и
//! `Box<int>` — это `Object(Box, [Param T])` и `Object(Box, [Int])`.
//! Тела generic-объявлений проверяются один раз, с параметрами как
//! непрозрачными типами; мономорфизация — забота lowering.

/// Объект модуля (включая системные `NativeFailure` и `Cancelled`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectId(pub usize);

/// Роль (включая системную `Error`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RoleId(pub usize);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EnumId(pub usize);

/// `native object Name;` — непрозрачный тип рантайма.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HandleId(pub usize);

/// Параметр generic-объявления (`T` в `Box<T>`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ParamId(pub usize);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    Int,
    Bool,
    Byte,
    Char,
    Float,
    Rat,
    Str,
    /// Явная верхняя граница `any` (§6.2): непрозрачная коробка.
    Any,
    Range,
    /// `@T`; `@never` — нетегированный пустой литерал `[]`.
    Array(Box<Ty>),
    /// `%K:V`; `%never:never` — нетегированный `[:]`.
    Map(Box<Ty>, Box<Ty>),
    /// Объект с аргументами типа (пусто у не-generic).
    Object(ObjectId, Vec<Ty>),
    /// Ограниченная ссылка роли с аргументами типа.
    Role(RoleId, Vec<Ty>),
    Enum(EnumId),
    /// Nominal tagged variants, including generic enums.
    Variant(EnumId, Vec<Ty>),
    Handle(HandleId),
    /// `^C`: обязательство использования результата successor (§11.9).
    Successor(Box<Ty>),
    /// Параметр типа внутри своего объявления.
    Param(ParamId),
    /// Тип action-значения `(A, B) is R` / `async (A) is void`.
    Action(Box<ActionTy>),
    /// Результат вызова async-действия; `None` — async void.
    Future(Option<Box<Ty>>),
    /// `Owner::Cap` — cap объекта (`index` — номер cap владельца).
    Cap(ObjectId, Vec<Ty>, usize),
    /// Variadic-привязка `values is ...T` внутри действия.
    Varargs(Box<Ty>),
    /// Контекстная возможность `test` (§14): доступна во время теста.
    Test,
    /// Нижний тип: элемент пустой нетегированной коллекции.
    Never,
    /// `void` inferred for a type parameter that only stands for a result
    /// (#1295): never written, never the type of a value. Substituted into
    /// `Future<T>` it gives `Future(None)`, into a result `is T` no result
    /// ([`Ty::subst_result`]); anywhere else the specialization is refused.
    Void,
    /// Тип после уже сообщённой ошибки: не порождает новых.
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ActionTy {
    pub is_async: bool,
    pub params: Vec<Ty>,
    /// `None` — `is void`.
    pub result: Option<Ty>,
}

/// Deepest type a local may hold (#49). Written types are bounded by the
/// parser's nesting limit, but a chain of `let`s can deepen a generic type
/// one level per step (`let b2 = b1.deeper();` with `deeper() is Box<@T>`),
/// and lowering keeps a full copy of each value's type: memory grows with
/// the square of the depth (2 000 levels took 840 MB to build).
pub const MAX_TYPE_DEPTH: usize = 64;

impl Ty {
    /// Nesting depth (a scalar is 1), counted without recursion up to
    /// `cap + 1`: a deeper type stops the walk.
    pub fn depth_up_to(&self, cap: usize) -> usize {
        let mut deepest = 0;
        let mut stack = vec![(self, 1usize)];
        while let Some((ty, depth)) = stack.pop() {
            deepest = deepest.max(depth);
            if deepest > cap {
                return deepest;
            }
            let next = depth + 1;
            match ty {
                Ty::Array(inner) | Ty::Successor(inner) | Ty::Varargs(inner) => stack.push((inner, next)),
                Ty::Future(inner) => stack.extend(inner.iter().map(|inner| (&**inner, next))),
                Ty::Map(key, value) => stack.extend([(&**key, next), (&**value, next)]),
                Ty::Object(_, args) | Ty::Role(_, args) | Ty::Variant(_, args) | Ty::Cap(_, args, _) => {
                    stack.extend(args.iter().map(|arg| (arg, next)))
                }
                Ty::Action(action) => {
                    stack.extend(action.params.iter().chain(action.result.iter()).map(|ty| (ty, next)))
                }
                _ => {}
            }
        }
        deepest
    }

    pub fn array(element: Ty) -> Ty {
        Ty::Array(Box::new(element))
    }

    pub fn map(key: Ty, value: Ty) -> Ty {
        Ty::Map(Box::new(key), Box::new(value))
    }

    pub fn object(id: ObjectId) -> Ty {
        Ty::Object(id, Vec::new())
    }

    pub fn role(id: RoleId) -> Ty {
        Ty::Role(id, Vec::new())
    }

    /// Тип после погашения обязательства `^C` → `C`.
    pub fn taken(&self) -> Ty {
        match self {
            Ty::Successor(inner) => (**inner).clone(),
            other => other.clone(),
        }
    }

    /// #790: `Future<^C>` handed on as `Future<C>` (`Some(C)`), the result types equal once the marker is gone.
    pub fn future_handoff(&self, to: &Ty) -> Option<&Ty> {
        match (self, to) {
            (Ty::Future(Some(from)), Ty::Future(Some(target))) => match &**from {
                Ty::Successor(inner) if **inner == **target => Some(&**inner),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn is_successor(&self) -> bool {
        matches!(self, Ty::Successor(_))
    }

    /// `[]` без целевого типа.
    pub fn is_untagged_array(&self) -> bool {
        matches!(self, Ty::Array(element) if **element == Ty::Never)
    }

    /// `[:]` без целевого типа.
    pub fn is_untagged_map(&self) -> bool {
        matches!(self, Ty::Map(key, _) if **key == Ty::Never)
    }

    pub fn is_untagged(&self) -> bool {
        self.is_untagged_array() || self.is_untagged_map()
    }

    /// Подходит ли тип к `target`, отличаясь только местами `Never`
    /// нетегированных пустых коллекций, на любой глубине (#297): `@[]`
    /// (`[[]]`) подходит к `@@int`, `%string:@never` — к `%string:@int`.
    pub fn fits_untagged(&self, target: &Ty) -> bool {
        match (self, target) {
            _ if self == target => true,
            (Ty::Never, _) => true,
            (Ty::Array(a), Ty::Array(b)) => a.fits_untagged(b),
            (Ty::Map(k1, v1), Ty::Map(k2, v2)) => k1.fits_untagged(k2) && v1.fits_untagged(v2),
            _ => false,
        }
    }

    /// Общий тип, к которому оба подходят перетегированием, или `None`.
    pub fn unify_untagged(&self, other: &Ty) -> Option<Ty> {
        if self.fits_untagged(other) {
            return Some(other.clone());
        }
        if other.fits_untagged(self) {
            return Some(self.clone());
        }
        match (self, other) {
            (Ty::Array(a), Ty::Array(b)) => Some(Ty::array(a.unify_untagged(b)?)),
            (Ty::Map(k1, v1), Ty::Map(k2, v2)) => {
                Some(Ty::map(k1.unify_untagged(k2)?, v1.unify_untagged(v2)?))
            }
            _ => None,
        }
    }

    /// Общий тип значений по `unify_untagged`, если он есть.
    pub fn unify_all(types: &[Ty]) -> Option<Ty> {
        let (first, rest) = types.split_first()?;
        rest.iter().try_fold(first.clone(), |joined, ty| joined.unify_untagged(ty))
    }

    /// Ключ словаря (§6.3, D-007: `byte` ключом не бывает).
    pub fn is_map_key(&self) -> bool {
        matches!(
            self,
            Ty::Int | Ty::Bool | Ty::Char | Ty::Float | Ty::Rat | Ty::Str | Ty::Enum(_)
        )
    }

    pub fn is_numeric(&self) -> bool {
        matches!(self, Ty::Int | Ty::Byte | Ty::Float | Ty::Rat)
    }

    /// Тип содержит уже сообщённую ошибку: проверки с ним молчат.
    pub fn is_error(&self) -> bool {
        match self {
            Ty::Error => true,
            Ty::Array(inner) | Ty::Successor(inner) | Ty::Varargs(inner) => inner.is_error(),
            Ty::Map(key, value) => key.is_error() || value.is_error(),
            Ty::Object(_, args)
            | Ty::Role(_, args)
            | Ty::Variant(_, args)
            | Ty::Cap(_, args, _) => args.iter().any(Ty::is_error),
            Ty::Action(action) => {
                action.params.iter().any(Ty::is_error)
                    || action.result.as_ref().is_some_and(Ty::is_error)
            }
            Ty::Future(Some(inner)) => inner.is_error(),
            _ => false,
        }
    }

    /// Подстановка параметров типа.
    pub fn subst(&self, env: &[(ParamId, Ty)]) -> Ty {
        if env.is_empty() {
            return self.clone();
        }
        match self {
            Ty::Param(param) => env
                .iter()
                .find(|(bound, _)| bound == param)
                .map_or_else(|| self.clone(), |(_, ty)| ty.clone()),
            Ty::Array(inner) => Ty::Array(Box::new(inner.subst(env))),
            Ty::Successor(inner) => Ty::Successor(Box::new(inner.subst(env))),
            Ty::Varargs(inner) => Ty::Varargs(Box::new(inner.subst(env))),
            Ty::Map(key, value) => Ty::Map(Box::new(key.subst(env)), Box::new(value.subst(env))),
            Ty::Variant(id, args) => {
                Ty::Variant(*id, args.iter().map(|arg| arg.subst(env)).collect())
            }
            Ty::Object(id, args) => {
                Ty::Object(*id, args.iter().map(|arg| arg.subst(env)).collect())
            }
            Ty::Role(id, args) => Ty::Role(*id, args.iter().map(|arg| arg.subst(env)).collect()),
            Ty::Cap(id, args, cap) => {
                Ty::Cap(*id, args.iter().map(|arg| arg.subst(env)).collect(), *cap)
            }
            Ty::Action(action) => Ty::Action(Box::new(ActionTy {
                is_async: action.is_async,
                params: action.params.iter().map(|param| param.subst(env)).collect(),
                result: Ty::subst_result(action.result.as_ref(), env),
            })),
            Ty::Future(Some(inner)) => match inner.subst(env) {
                Ty::Void => Ty::Future(None),
                inner => Ty::Future(Some(Box::new(inner))),
            },
            other => other.clone(),
        }
    }

    /// An action's result after substitution: a parameter inferred as `void`
    /// leaves no result (#1295).
    pub fn subst_result(result: Option<&Ty>, env: &[(ParamId, Ty)]) -> Option<Ty> {
        match result?.subst(env) {
            Ty::Void => None,
            result => Some(result),
        }
    }

    /// Holds a value of object `object` — directly, in a collection, a
    /// successor, a future or a generic argument; an action type does not
    /// (calling it needs one from elsewhere).
    pub fn holds_object(&self, object: ObjectId) -> bool {
        match self {
            Ty::Object(id, args) => *id == object || args.iter().any(|arg| arg.holds_object(object)),
            Ty::Array(inner) | Ty::Successor(inner) | Ty::Varargs(inner) => inner.holds_object(object),
            Ty::Map(key, value) => key.holds_object(object) || value.holds_object(object),
            Ty::Role(_, args) | Ty::Variant(_, args) | Ty::Cap(_, args, _) => args.iter().any(|arg| arg.holds_object(object)),
            Ty::Future(Some(inner)) => inner.holds_object(object),
            _ => false,
        }
    }

    /// The type parameters `self` uses as values (#1295), in order: every
    /// place but the argument of `Future<…>` and the result of an action
    /// type, where a parameter may stand for `void`. A bare argument of an
    /// object is that object's to judge: its own parameter decides
    /// (`Registry::check_key_arguments` follows it).
    pub fn value_params(&self, found: &mut Vec<ParamId>) {
        self.value_params_in(true, found);
    }

    /// The same for an action's declared result: `is T` stands for a result.
    pub fn result_value_params(&self, found: &mut Vec<ParamId>) {
        self.value_params_in(false, found);
    }

    /// `value`: a bare parameter here is a value.
    fn value_params_in(&self, value: bool, found: &mut Vec<ParamId>) {
        match self {
            Ty::Param(param) => {
                if value && !found.contains(param) {
                    found.push(*param);
                }
            }
            Ty::Future(Some(inner)) => inner.value_params_in(false, found),
            Ty::Action(action) => {
                for param in &action.params {
                    param.value_params_in(true, found);
                }
                if let Some(result) = &action.result {
                    result.value_params_in(false, found);
                }
            }
            Ty::Object(_, args) | Ty::Cap(_, args, _) => {
                for arg in args {
                    arg.value_params_in(false, found);
                }
            }
            Ty::Array(inner) | Ty::Successor(inner) | Ty::Varargs(inner) => inner.value_params_in(true, found),
            Ty::Map(key, value) => {
                key.value_params_in(true, found);
                value.value_params_in(true, found);
            }
            Ty::Role(_, args) | Ty::Variant(_, args) => {
                for arg in args {
                    arg.value_params_in(true, found);
                }
            }
            _ => {}
        }
    }

    /// Встречается ли один из параметров `params`.
    pub fn mentions(&self, params: &[ParamId]) -> bool {
        match self {
            Ty::Param(param) => params.contains(param),
            Ty::Array(inner) | Ty::Successor(inner) | Ty::Varargs(inner) => inner.mentions(params),
            Ty::Map(key, value) => key.mentions(params) || value.mentions(params),
            Ty::Object(_, args)
            | Ty::Role(_, args)
            | Ty::Variant(_, args)
            | Ty::Cap(_, args, _) => args.iter().any(|arg| arg.mentions(params)),
            Ty::Action(action) => {
                action.params.iter().any(|param| param.mentions(params))
                    || action.result.as_ref().is_some_and(|result| result.mentions(params))
            }
            Ty::Future(Some(inner)) => inner.mentions(params),
            _ => false,
        }
    }
}
