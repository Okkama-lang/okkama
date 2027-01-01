//! THIR — типизированное дерево тел после семантического анализа.
//!
//! Все имена разрешены (локальные — [`LocalId`], поля — индексы, вызовы —
//! конкретные action, конструктор или builtin), у каждого выражения есть тип,
//! операторы выбраны по типам операндов, а неявные границы (погашение `^C`,
//! обёртка роли, тег пустой коллекции) записаны явными узлами [`Coercion`].
//! Lowering переводит THIR в OIR механически: правил языка он не проверяет.

use super::ty::{EnumId, ObjectId, RoleId, Ty};
use crate::source::Span;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct LocalId(pub usize);

#[derive(Clone, Debug)]
pub struct Local {
    pub name: String,
    pub ty: Ty,
    /// Rebind разрешён (тип с successor-действием, §9.2a).
    pub rebindable: bool,
    /// Variadic-привязка: читается только распаковкой `name...`.
    pub variadic: bool,
    /// The declaration shares the selected cap field token (`:name`, without `as`).
    pub cap_shorthand: bool,
    pub span: Span,
    /// The module whose text `span` is in: a default value expanded at a call declares its locals in the
    /// default's module, not the caller's (#1633).
    pub module: usize,
}

/// Чьё тело.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum BodyOwner {
    Entry,
    Method {
        object: ObjectId,
        method: usize,
    },
    Ctor {
        object: ObjectId,
        ctor: usize,
    },
    Default {
        object: ObjectId,
        field: usize,
    },
    Destroy {
        object: ObjectId,
    },
    CapField {
        object: ObjectId,
        cap: usize,
        field: usize,
    },
    /// Анонимное действие (тело внутри [`ExprKind::Closure`]).
    Closure,
    /// `test "name"` корневого модуля (`Registry::tests[index]`).
    Test(usize),
    /// The default value of a parameter, checked where it is declared (`Registry::param_defaults`); never
    /// lowered: a call has its own copy.
    ParamDefault,
}

/// The arguments written at a call: `args` without the expanded default values (`ExprKind::Call::defaulted`).
pub fn written_args<'e>(args: &'e [Expr], defaulted: &'e [usize]) -> impl Iterator<Item = &'e Expr> {
    args.iter().enumerate().filter(|(index, _)| !defaulted.contains(index)).map(|(_, arg)| arg)
}

#[derive(Clone, Debug)]
pub struct Body {
    pub owner: BodyOwner,
    /// Модуль, в чьей области разрешались имена тела.
    pub module: usize,
    pub locals: Vec<Local>,
    pub params: Vec<LocalId>,
    pub block: Block,
    /// The statements the source writes (#1863): where the first thing computed for one stands in its block, and the
    /// statement. A block also has bindings the compiler makes, such as those of a pattern.
    pub statements: Vec<(Span, Span)>,
    /// Значение последнего оператора — результат тела (не successor, не
    /// конструктор и не `void`).
    pub returns_value: bool,
    /// An async body: its scope exits may await async destroys (#154).
    pub is_async: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    Let {
        local: LocalId,
        value: Expr,
        /// `once let` (#491): the value is kept in a hidden slot of `self`.
        once: bool,
    },
    Expr(Expr),
    /// `stmt if condition` (постфиксное условие, `next if`, `last if`).
    Guarded {
        condition: Expr,
        stmt: Box<Stmt>,
    },
    Return(Option<Expr>),
    Confirm {
        condition: Expr,
        fallback: Option<Fallback>,
    },
    Throw(Expr),
    /// Bare `throw;` в теле `catch`.
    Rethrow,
    /// Связывание поля строящегося объекта (`field = v`, `self.field = v`).
    BindField {
        field: usize,
        value: Expr,
    },
    /// `^field = v` в successor-действии.
    StageField {
        field: usize,
        value: Expr,
    },
    Rebind {
        local: LocalId,
        value: Expr,
    },
    Defer(Expr),
    Next,
    Last(Option<Expr>),
}

#[derive(Clone, Debug)]
pub enum Fallback {
    Throw(Expr),
    Panic(Expr),
}

/// Источник обхода `for`/функциональных операций.
#[derive(Clone, Debug)]
pub enum Source {
    Range {
        start: Box<Expr>,
        end: Box<Expr>,
        inclusive: bool,
    },
    Array(Box<Expr>),
    Map(Box<Expr>),
    /// Variadic-привязка, обходимая без материализации.
    Varargs(LocalId),
    /// Значение `collections/iteration.Iterating<T>` (после границы роли).
    Iterating(Box<Expr>),
    /// Значение `collections/iteration.Batching<T>`: обход пачками (#465).
    Batching(Box<Expr>),
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    /// `None` — выражение значения не даёт (void-вызов, `if` без `else`).
    pub ty: Option<Ty>,
    /// Управление не возвращается (`return`, `panic`, бесконечный `loop`).
    pub diverges: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Constant {
    /// Каноническая десятичная запись.
    Int(String),
    /// Биты binary64.
    Float(u64),
    Str(String),
    Char(char),
    Bool(bool),
    Byte(u8),
}

/// Значение `const` модуля (#153), вычисленное при компиляции.
#[derive(Clone, Debug)]
pub enum ConstValue {
    Scalar(Constant),
    /// Несократимая дробь: числитель и знаменатель десятичной записью.
    Rat(String, String),
    Enum(EnumId, usize),
    Array(Vec<ConstValue>),
    /// Записи в порядке ключей.
    Map(Vec<(ConstValue, ConstValue)>),
}

/// Неявная граница типа (§12.1, §8.4).
#[derive(Clone, Debug, PartialEq)]
pub enum Coercion {
    /// `^C` → `C`: погашение обязательства successor.
    Take,
    /// #790: `Future<^C>` → `Future<C>` at an argument, field or result: the successor obligation is handed on
    /// with the Future (flow treats it as a transfer). Never at a typed `let`.
    Handoff,
    /// Объект или builtin → роль, которую он делает.
    RoleWrap,
    /// Роль → роль: подмножество действий, проверка во время исполнения.
    RoleNarrow { message: String },
    /// `[]`/`[:]` получает тип границы.
    Retag,
    /// Значение → `any`.
    Box,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum NumericKind {
    Int,
    Byte,
    Float,
    Rat,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ArithOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BitOp {
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Ushr,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CompareOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CompareOp {
    pub fn is_equality(self) -> bool {
        matches!(self, CompareOp::Eq | CompareOp::Ne)
    }
}

/// Категория сравнения операндов одного типа.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CompareKind {
    Int,
    Byte,
    Float,
    Rat,
    Bool,
    Char,
    Str,
    Enum,
    /// Глубокое типизированное равенство (`val.eq`): коллекции, объекты, параметры типа.
    Value,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    /// Унарный минус; у `byte` результат — `int`.
    Negate(NumericKind),
    /// `~` над `int` или `byte`.
    BitNot {
        byte: bool,
    },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    /// Арифметика; `Byte` — оба операнда `byte`, результат `int` (`/` — `rat`).
    Arith(NumericKind, ArithOp),
    /// Битовые операции над словом `int` (signed-64) или `byte`.
    Bits {
        byte: bool,
        op: BitOp,
    },
    Concat,
    /// `a + b` над массивами одного типа: склейка (цепочка — одна инструкция).
    ArrayConcat,
    /// `a - b` над массивами: элементы `a`, не равные ни одному элементу `b`.
    ArrayDifference,
    /// `a + b` над словарями одного типа; при повторе ключа побеждает правый.
    MapMerge,
    /// `a - b` над словарями: записи `a`, ключей которых нет в `b`.
    MapDifference,
    Compare(CompareKind, CompareOp),
}

/// Явное приведение `T(x)`, `x.T()` и элементы `@T(...)` (§6.6.1).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CastTarget {
    Int,
    Byte,
    Float,
    Rat,
    Str,
    /// `char(code)`: проверенное скалярное значение Unicode (#231).
    Char,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    VariantNew {
        case: usize,
        values: Vec<Expr>,
    },
    VariantTag(Box<Expr>),
    VariantGet {
        value: Box<Expr>,
        field: usize,
    },
    Constant(Constant),
    /// Массив или словарь `const` (#153): индекс в `Registry::consts`;
    /// значение строится один раз и разделяется без копий.
    Global(usize),
    Local(LocalId),
    SelfValue,
    /// Поле receiver в action/destroy (исходное значение, D04).
    Field(usize),
    /// Текущее значение поля строящегося объекта или staged-поля successor.
    PendingField(usize),
    EnumCase {
        ty: EnumId,
        case: usize,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// `&&` (`and = true`) и `||` с коротким замыканием.
    Logical {
        and: bool,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Coerce {
        coercion: Coercion,
        value: Box<Expr>,
    },
    /// Явное приведение; `position` — номер операнда `@T(...)`.
    Cast {
        target: CastTarget,
        value: Box<Expr>,
        position: Option<usize>,
    },
    /// `rat(n, d)`.
    RatNew {
        numerator: Box<Expr>,
        denominator: Box<Expr>,
    },
    If {
        condition: Box<Expr>,
        then_block: Block,
        else_block: Option<Block>,
    },
    Match(Box<Match>),
    Loop(Block),
    /// `for source -> binding { body }`; в позиции значения — значение
    /// последней итерации или `last value` (§9.10).
    For {
        source: Source,
        binding: LocalId,
        body: Block,
    },
    Try(Box<Try>),
    Block(Block),
    Panic(Box<Expr>),
    /// `args` are in parameter order. `order`, when present, is the order
    /// they are evaluated in (#1434): named arguments as written, then
    /// left-out defaults in declaration order; `None` is parameter order.
    Call {
        callee: Callee,
        args: Vec<Expr>,
        order: Option<Box<[usize]>>,
        /// The `args` nobody wrote at this call: the default values of the parameters it leaves out, by index,
        /// ascending. Their text (every span in them) is the declaration's, maybe in another module's file
        /// (#1642), so what reads source places walks [`written_args`], and each default once, where it is
        /// declared (`Registry::param_defaults`).
        defaulted: Box<[usize]>,
    },
    Array(Vec<ArrayPart>),
    Map(Vec<MapEntry>),
    Range {
        start: Box<Expr>,
        end: Box<Expr>,
        inclusive: bool,
    },
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
        fallback: Option<Box<Expr>>,
    },
    Functional(Box<Functional>),
    ArrayCast {
        element: CastTarget,
        parts: Vec<CastPart>,
    },
    /// Новый массив из распаковки `xs...` (массив или variadic-привязка).
    Unpack(Box<Expr>),
    /// The first value of a range, or its exclusive end (`end`), for `value in range` (#1568).
    RangeBound {
        range: Box<Expr>,
        end: bool,
    },
    /// Variadic-хвост вызова: отдельные значения и необязательная распаковка.
    Pack {
        items: Vec<Expr>,
        spread: Option<Box<Expr>>,
    },
    Await(Box<Expr>),
    Spawn(Box<Expr>),
    /// Анонимное действие: тело и захваченные локальные внешнего тела.
    Closure {
        body: Box<Body>,
        captures: Vec<(LocalId, LocalId)>,
    },
    /// Контекстная возможность `test`.
    TestCapability,
    /// Bound action ограниченной ссылки роли.
    BoundRoleAction {
        receiver: Box<Expr>,
        role: RoleId,
        slot: usize,
    },
    /// `receiver.action` без вызова (§8.10.1).
    BoundAction {
        receiver: Box<Expr>,
        object: ObjectId,
        method: usize,
    },
    /// Вызов action-значения.
    CallValue {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// `sink <- source`: значение — исходный sink.
    StreamWrite {
        sink: Box<Expr>,
        source: Box<Expr>,
        unpack: bool,
    },
    /// `owner::Cap`.
    CapSelect {
        owner: Box<Expr>,
        object: ObjectId,
        cap: usize,
    },
    /// `cap::field`.
    CapRead {
        cap: Box<Expr>,
        object: ObjectId,
        index: usize,
        field: usize,
    },
    /// `Owner::field` в теле внешнего cap.
    OwnerField(usize),
    /// Код после известного ухода управления (проверен, не исполняется).
    Unreachable,
}

#[derive(Clone, Debug)]
pub enum ArrayPart {
    Value(Expr),
    /// A validated outer-array span, streamed into one builder (#1599).
    Selected { object: Expr, start: Expr, end: Expr, scalar: bool },
    Range {
        start: Expr,
        end: Expr,
        inclusive: bool,
    },
    /// `xs...` (#1600): the elements of an array, or of a variadic binding,
    /// in order, one level deep. The expression is the `Unpack`, an array.
    Spread(Expr),
    /// `part if guard` (#1569): the guard runs first; when it is false the
    /// part is neither evaluated nor in the array. Never nested.
    Guarded {
        guard: Expr,
        part: Box<ArrayPart>,
    },
}

impl ArrayPart {
    /// Its expressions in the order they run: a guard first. Not recursive
    /// (guards do not nest): a recursive walk here, inlined into the THIR
    /// walkers, kept fat LTO busy for over half an hour (#1608).
    pub fn exprs(&self) -> impl Iterator<Item = &Expr> {
        let (guard, part) = match self {
            ArrayPart::Guarded { guard, part } => (Some(guard), &**part),
            part => (None, part),
        };
        let (first, second) = match part {
            ArrayPart::Value(value) | ArrayPart::Spread(value) => (Some(value), None),
            ArrayPart::Range { start, end, .. } => (Some(start), Some(end)),
            ArrayPart::Selected { object, start, .. } => (Some(object), Some(start)),
            ArrayPart::Guarded { .. } => (None, None),
        };
        let third = if let ArrayPart::Selected { end, .. } = part { Some(end) } else { None };
        guard.into_iter().chain(first).chain(second).chain(third)
    }
}

/// `key: value` of a map literal, or `key: value if guard` (#1569): the guard
/// runs first; when it is false neither key nor value is evaluated.
#[derive(Clone, Debug)]
pub struct MapEntry {
    pub guard: Option<Expr>,
    pub key: Expr,
    pub value: Expr,
}

impl MapEntry {
    /// Its expressions in the order they run: guard, key, value.
    pub fn exprs(&self) -> impl Iterator<Item = &Expr> {
        self.guard.iter().chain([&self.key, &self.value])
    }
}

#[derive(Clone, Debug)]
pub enum CastPart {
    One(Expr),
    Spread(Expr),
}

#[derive(Clone, Debug)]
pub enum Callee {
    Method {
        receiver: Box<Expr>,
        object: ObjectId,
        method: usize,
    },
    Role {
        receiver: Box<Expr>,
        role: RoleId,
        slot: usize,
    },
    /// Конструктор; `given` — переданные поля shorthand (по возрастанию индекса).
    Ctor {
        object: ObjectId,
        type_args: Vec<Ty>,
        ctor: usize,
        given: Vec<usize>,
    },
    Native(usize),
    Builtin {
        receiver: Box<Expr>,
        op: Builtin,
    },
    /// `test.ok`, `is`, `isnt`, `fail`, `skip`, `close`, `text`, `bytes`, `case` and the parser's
    /// `case#end` (the actions of `check/call.rs` `test_call`).
    Test(String),
}

/// Builtin-действия значений (§6.6).
#[derive(Clone, Debug, PartialEq)]
pub enum Builtin {
    ArraySize,
    ArraySlice,
    ArrayJoin,
    ArrayItem,
    ArrayFirst,
    ArrayLast,
    ArrayCursor,
    /// `@T.ordering()` по `compare.Comparing<T>` элементов.
    ArrayOrdering,
    /// `contains(x)` и `index_of(x)` (`Maybe<int>`) по `==` элементов (#211).
    ArrayContains(CompareKind),
    ArrayIndexOf(CompareKind),
    /// `reversed()`, `take(n)`, `drop(n)` (#211).
    ArrayReversed,
    ArrayTake,
    ArrayDrop,
    /// `replaced(index, value)`: a copy with one element replaced (#250).
    ArrayReplaced,
    /// `removed_at(index)`: a copy without one element (#251).
    ArrayRemovedAt,
    StrLength,
    StrEmpty,
    StrSlice,
    StrSplit,
    StrReplace,
    StrReplaceFirst,
    StrTrim,
    StrChomp,
    /// Поиск подстроки (#210): `contains`, `starts_with`, `ends_with`,
    /// `find`/`find_last` (`Maybe<int>`, индекс code point).
    StrContains,
    StrStartsWith,
    StrEndsWith,
    StrFind,
    StrFindLast,
    StrTrimStart,
    StrTrimEnd,
    /// Unicode-регистр (#210).
    StrLower,
    StrUpper,
    StrRepeat,
    StrFormat,
    /// `characters()`: `@char` строки (#231).
    StrCharacters,
    /// `c.code()`: code point символа (#231).
    CharCode,
    /// `less`, `less_or_equal` строк: тот же порядок по code point, что у
    /// `order()` (#281).
    StrCompare(CompareOp),
    MapSize,
    MapHas,
    MapKeys,
    MapValues,
    /// `less`/`greater`/... одной категории.
    Compare(CompareKind, CompareOp),
    /// `order(other)` → `compare.Order`.
    Order(CompareKind),
    Abs,
    Sign,
    Sqrt,
    Pow,
    /// `bit_count`, `rotate_left`, ... (`byte` — над словом 8 бит).
    Bits {
        name: String,
        byte: bool,
    },
    /// `x.int()`, `x.string()`, ... без аргументов.
    Convert(CastTarget),
    Numerator,
    Denominator,
    /// An elementary function or `min`/`max`/`clamp` (#192): the call of the
    /// named runtime intrinsic on the receiver and the arguments.
    Math(String),
    FutureCancel,
    FutureDone,
    FutureCancelled,
}

#[derive(Clone, Debug)]
pub struct Match {
    pub subject: Expr,
    pub arms: Vec<MatchArm>,
    pub else_block: Option<Block>,
    /// Образцы-константы покрывают все значения: последний case без проверки.
    pub exhaustive: bool,
    /// A variant match (#288): its subject is the variant, and lowering
    /// follows this decision tree.
    pub tree: Option<Box<VariantTree>>,
}

/// `case p1, p2 { body }`: the arm runs when any of its patterns matches.
/// A variant arm's bindings are `let`s at the head of `body`, reading the
/// payloads its pattern proved.
#[derive(Clone, Debug)]
pub struct MatchArm {
    pub pats: Vec<Pat>,
    /// `case p if cond` (#1242): the arm's binding `let`s again, then `cond`
    /// as the block's value. It runs after a pattern matched; when false,
    /// matching goes on with the next rows. The bindings only read payloads,
    /// so nothing moves before the guard holds.
    pub guard: Option<Block>,
    pub body: Block,
}

impl MatchArm {
    /// The guard's condition, without the binding `let`s before it.
    pub fn condition(&self) -> Option<&Expr> {
        self.guard.as_ref().and_then(|guard| match guard.stmts.last().map(|stmt| &stmt.kind) {
            Some(StmtKind::Expr(value)) => Some(value),
            _ => None,
        })
    }

    /// The value patterns of a scalar match, compared with `==`.
    pub fn values(&self) -> impl Iterator<Item = &Expr> {
        self.pats.iter().filter_map(|pat| match &pat.kind {
            PatKind::Value(value) => Some(value),
            _ => None,
        })
    }
}

/// A typed pattern (#288).
#[derive(Clone, Debug)]
pub struct Pat {
    pub kind: PatKind,
    pub ty: Ty,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum PatKind {
    /// `_`.
    Wild,
    /// A name: the arm's `let` of that local reads the value here.
    Bind(LocalId),
    /// `Enum.case(p, …)`: case `case` of `Enum<args>`, one pattern per payload field.
    Case {
        id: EnumId,
        args: Vec<Ty>,
        case: usize,
        fields: Vec<Pat>,
    },
    /// Structural array matching (#1601); rest is the split position among fixed fields.
    Array { fields: Vec<Pat>, rest: Option<usize> },
    /// A value a scalar match compares with `==`.
    Value(Expr),
    /// An interval of an int, a char or a byte (#1603): `lo <= x` when `lo` is given, and `x < hi` (`x <= hi` when
    /// `inclusive`) when `hi` is; both bounds are constants of the subject's type, compared directly.
    Interval {
        lo: Option<Expr>,
        hi: Option<Expr>,
        inclusive: bool,
    },
    /// A pattern already reported.
    Error,
}

/// The decision tree of a variant match: row `i` of the tree is pattern
/// `i` of the arms in order, and `rows[i]` its arm.
#[derive(Clone, Debug)]
pub struct VariantTree {
    pub tree: super::patterns::Tree<Ty>,
    pub rows: Vec<usize>,
}

#[derive(Clone, Debug)]
pub enum CatchType {
    Object(ObjectId, Vec<Ty>),
    Role(RoleId, Vec<Ty>),
    /// Error enum (`enum Name is Error`): ловятся все его варианты.
    Variant(EnumId),
}

#[derive(Clone, Debug)]
pub struct Catch {
    pub local: LocalId,
    /// Тип привязки: тип единственной альтернативы, иначе роль `Error`.
    pub ty: CatchType,
    /// Альтернативы в порядке исходника; первая совпавшая выбирает этот catch.
    pub alternatives: Vec<CatchAlt>,
    pub body: Block,
    pub span: Span,
}

/// Альтернатива catch: тип и, для error enum, допустимые варианты.
#[derive(Clone, Debug)]
pub struct CatchAlt {
    pub ty: CatchType,
    pub cases: Option<Vec<usize>>,
}

#[derive(Clone, Debug)]
pub struct Try {
    pub body: Block,
    pub catches: Vec<Catch>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FunctionalOp {
    Map,
    Filter,
    Reduce,
    /// #1571: seed from the first element, then traverse the remaining source.
    ReduceFirst,
    AllAdjacent,
    /// `any`, `all`, `find` (#150): stop at the first decisive item.
    Any,
    All,
    Find,
}

#[derive(Clone, Debug)]
pub struct Functional {
    pub op: FunctionalOp,
    pub source: Source,
    pub initial: Option<Expr>,
    /// Аккумулятор (reduce), затем элемент (или ключ и значение словаря).
    /// #1571: ReduceFirst/AllAdjacent bind the seed to bindings[0] before
    /// traversal; AllAdjacent only binds bindings[1] on subsequent steps.
    pub bindings: Vec<LocalId>,
    pub body: Block,
    /// `any`/`all`/`find`: the value at the first decisive item (it may read
    /// the item's binding); `initial` is then the value when none decides.
    pub found: Option<Box<Expr>>,
}

/// Does `body` read the receiver of the action it is written in — `self`, a
/// field or a nested anonymous action that does? An
/// anonymous action captures `self` only then (#53): unreferenced values are
/// not retained. The walk names every form, so a new one must decide here.
pub fn uses_receiver(body: &Body) -> bool {
    block_uses_receiver(&body.block)
}

fn block_uses_receiver(block: &Block) -> bool {
    block.stmts.iter().any(stmt_uses_receiver)
}

fn stmt_uses_receiver(stmt: &Stmt) -> bool {
    match &stmt.kind {
        StmtKind::Let { value, .. } | StmtKind::Rebind { value, .. } => expr_uses_receiver(value),
        StmtKind::Expr(value) | StmtKind::Throw(value) | StmtKind::Defer(value) => expr_uses_receiver(value),
        StmtKind::Guarded { condition, stmt } => expr_uses_receiver(condition) || stmt_uses_receiver(stmt),
        StmtKind::Return(value) | StmtKind::Last(value) => value.as_ref().is_some_and(expr_uses_receiver),
        StmtKind::Confirm { condition, fallback } => {
            expr_uses_receiver(condition)
                || fallback.as_ref().is_some_and(|fallback| match fallback {
                    Fallback::Throw(value) | Fallback::Panic(value) => expr_uses_receiver(value),
                })
        }
        // Fields of the object being built or succeeded belong to the receiver.
        StmtKind::BindField { .. } | StmtKind::StageField { .. } => true,
        StmtKind::Rethrow | StmtKind::Next => false,
    }
}

fn source_uses_receiver(source: &Source) -> bool {
    match source {
        Source::Range { start, end, .. } => expr_uses_receiver(start) || expr_uses_receiver(end),
        Source::Array(value) | Source::Map(value) | Source::Iterating(value) | Source::Batching(value) => {
            expr_uses_receiver(value)
        }
        Source::Varargs(_) => false,
    }
}

pub(crate) fn expr_uses_receiver(expr: &Expr) -> bool {
    let any = |values: &[Expr]| values.iter().any(expr_uses_receiver);
    match &expr.kind {
        ExprKind::SelfValue | ExprKind::Field(_) | ExprKind::PendingField(_) | ExprKind::OwnerField(_) => true,
        ExprKind::Constant(_) | ExprKind::Global(_)
        | ExprKind::Local(_)
        | ExprKind::EnumCase { .. }
        | ExprKind::TestCapability
        | ExprKind::Unreachable => false,
        ExprKind::VariantNew { values, .. } => any(values),
        ExprKind::VariantTag(value)
        | ExprKind::VariantGet { value, .. }
        | ExprKind::Unary { operand: value, .. }
        | ExprKind::Coerce { value, .. }
        | ExprKind::Cast { value, .. }
        | ExprKind::Panic(value)
        | ExprKind::Unpack(value)
        | ExprKind::RangeBound { range: value, .. }
        | ExprKind::Await(value)
        | ExprKind::Spawn(value) => expr_uses_receiver(value),
        ExprKind::Binary { left, right, .. }
        | ExprKind::Logical { left, right, .. }
        | ExprKind::RatNew { numerator: left, denominator: right }
        | ExprKind::Range { start: left, end: right, .. }
        | ExprKind::StreamWrite { sink: left, source: right, .. } => expr_uses_receiver(left) || expr_uses_receiver(right),
        ExprKind::If { condition, then_block, else_block } => {
            expr_uses_receiver(condition)
                || block_uses_receiver(then_block)
                || else_block.as_ref().is_some_and(block_uses_receiver)
        }
        ExprKind::Match(found) => {
            expr_uses_receiver(&found.subject)
                || found.arms.iter().any(|arm| {
                    arm.values().any(expr_uses_receiver)
                        || arm.guard.as_ref().is_some_and(block_uses_receiver)
                        || block_uses_receiver(&arm.body)
                })
                || found.else_block.as_ref().is_some_and(block_uses_receiver)
        }
        ExprKind::Loop(block) | ExprKind::Block(block) => block_uses_receiver(block),
        ExprKind::For { source, body, .. } => source_uses_receiver(source) || block_uses_receiver(body),
        ExprKind::Try(found) => {
            block_uses_receiver(&found.body) || found.catches.iter().any(|catch| block_uses_receiver(&catch.body))
        }
        ExprKind::Call { callee, args, .. } => {
            any(args)
                || match callee {
                    Callee::Method { receiver, .. } | Callee::Role { receiver, .. } | Callee::Builtin { receiver, .. } => {
                        expr_uses_receiver(receiver)
                    }
                    Callee::Ctor { .. } | Callee::Native(_) | Callee::Test(_) => false,
                }
        }
        ExprKind::Array(parts) => parts.iter().flat_map(ArrayPart::exprs).any(expr_uses_receiver),
        ExprKind::Map(entries) => entries.iter().flat_map(MapEntry::exprs).any(expr_uses_receiver),
        ExprKind::Index { object, index, fallback } => {
            expr_uses_receiver(object) || expr_uses_receiver(index) || fallback.as_deref().is_some_and(expr_uses_receiver)
        }
        ExprKind::Functional(found) => {
            source_uses_receiver(&found.source)
                || found.initial.as_ref().is_some_and(expr_uses_receiver)
                || found.found.as_deref().is_some_and(expr_uses_receiver)
                || block_uses_receiver(&found.body)
        }
        ExprKind::ArrayCast { parts, .. } => parts.iter().any(|part| match part {
            CastPart::One(value) | CastPart::Spread(value) => expr_uses_receiver(value),
        }),
        ExprKind::Pack { items, spread } => any(items) || spread.as_deref().is_some_and(expr_uses_receiver),
        // A nested anonymous action takes `self` from this one.
        ExprKind::Closure { body, .. } => uses_receiver(body),
        ExprKind::BoundRoleAction { receiver, .. } | ExprKind::BoundAction { receiver, .. } => expr_uses_receiver(receiver),
        ExprKind::CallValue { callee, args } => expr_uses_receiver(callee) || any(args),
        ExprKind::CapSelect { owner, .. } => expr_uses_receiver(owner),
        ExprKind::CapRead { cap, .. } => expr_uses_receiver(cap),
    }
}

/// Is `acc`, a `reduce` accumulator, used in `body` only as the value the
/// block returns — alone, or as the left end of `acc + ...` (#243)? Then
/// lowering keeps it in a builder: growing it by one element is amortized
/// O(1), and nothing else can hold an intermediate accumulator. A map accumulator
/// grows by literal entries only. With `reads`, a map accumulator may also be
/// read (#1698): `acc[k]`, `acc.has(k)` and `acc.size()` give a value of their
/// own and keep nothing of the map.
pub fn linear_accumulator(body: &Block, acc: LocalId, map: bool, reads: bool) -> bool {
    let mut allowed = 0;
    let counted = Mentions { local: acc, map_reads: !(map && reads) };
    linear_block(body, acc, map, &mut allowed) && counted.block(body) == allowed
}

/// The parts of `left op right op ...` for an associative `op`, left to right.
pub fn flatten_concat<'e>(op: BinaryOp, expr: &'e Expr, parts: &mut Vec<&'e Expr>) {
    match &expr.kind {
        ExprKind::Binary { op: inner, left, right } if *inner == op => {
            flatten_concat(op, left, parts);
            flatten_concat(op, right, parts);
        }
        _ => parts.push(expr),
    }
}

/// The block's value is the accumulator (see `linear_accumulator`); counts
/// the mentions of `acc` it accounts for.
fn linear_block(block: &Block, acc: LocalId, map: bool, allowed: &mut usize) -> bool {
    match block.stmts.last().map(|stmt| &stmt.kind) {
        Some(StmtKind::Expr(value)) => linear_value(value, acc, map, allowed),
        // `throw`, `return`, `panic`: the block does not produce a value.
        Some(StmtKind::Throw(_) | StmtKind::Return(_) | StmtKind::Rethrow) => true,
        _ => false,
    }
}

fn linear_value(expr: &Expr, acc: LocalId, map: bool, allowed: &mut usize) -> bool {
    match &expr.kind {
        ExprKind::Local(local) if *local == acc => {
            *allowed += 1;
            true
        }
        ExprKind::Binary { op, .. } if *op == if map { BinaryOp::MapMerge } else { BinaryOp::ArrayConcat } => {
            let mut parts = Vec::new();
            flatten_concat(*op, expr, &mut parts);
            let starts_with_acc = matches!(&parts[0].kind, ExprKind::Local(local) if *local == acc);
            // A map grows by literal entries: a builder has no merge. A
            // guarded entry (#1569) keeps the literal whole, and so does one
            // that may repeat a key (#1697): the literal fails then (#954),
            // while a builder would take the later value. One entry repeats
            // nothing, and the checker has compared constant keys.
            let distinct = |entries: &[MapEntry]| {
                entries.len() <= 1 || entries.iter().all(|entry| matches!(entry.key.kind, ExprKind::Constant(_)))
            };
            let literals = !map
                || parts[1..].iter().all(|part| {
                    matches!(&part.kind, ExprKind::Map(entries)
                        if entries.iter().all(|entry| entry.guard.is_none()) && distinct(entries))
                });
            if starts_with_acc && literals {
                *allowed += 1;
            }
            starts_with_acc && literals
        }
        ExprKind::If { then_block, else_block: Some(else_block), .. } => {
            linear_block(then_block, acc, map, allowed) && linear_block(else_block, acc, map, allowed)
        }
        ExprKind::Match(found) if found.else_block.is_some() || found.exhaustive => {
            found.arms.iter().all(|arm| linear_block(&arm.body, acc, map, allowed))
                && found.else_block.as_ref().is_none_or(|block| linear_block(block, acc, map, allowed))
        }
        ExprKind::Block(block) => linear_block(block, acc, map, allowed),
        ExprKind::Panic(_) | ExprKind::Unreachable => true,
        _ => false,
    }
}

/// A call's arguments in the order they are evaluated (#1434): `order`
/// of [`ExprKind::Call`], or as listed.
pub fn evaluation_order<'a>(args: &'a [Expr], order: Option<&'a [usize]>) -> impl Iterator<Item = (usize, &'a Expr)> + 'a {
    let indices: Box<dyn Iterator<Item = usize> + 'a> = match order {
        Some(order) => Box::new(order.iter().copied()),
        None => Box::new(0..args.len()),
    };
    indices.map(move |index| (index, &args[index]))
}

/// How many times `body` names `local`: reads, rebinds and captures by an
/// anonymous action. Lowering keeps a `reduce` accumulator in a builder only
/// when every mention is one it can rewrite (#243). The walk names every
/// form, so a new one must decide here.
struct Mentions {
    local: LocalId,
    /// Count the map reads of `local` too: `local[k]`, `local.has(k)` and
    /// `local.size()`.
    map_reads: bool,
}

pub fn expr_mentions(expr: &Expr, local: LocalId) -> usize {
    Mentions { local, map_reads: true }.expr(expr)
}

impl Mentions {
    fn block(&self, block: &Block) -> usize {
        block.stmts.iter().map(|stmt| self.stmt(stmt)).sum()
    }

    /// The object of a map read: nothing when it is `local` and reads do not count.
    fn read(&self, object: &Expr) -> usize {
        if !self.map_reads && matches!(object.kind, ExprKind::Local(found) if found == self.local) { 0 } else { self.expr(object) }
    }

    fn stmt(&self, stmt: &Stmt) -> usize {
        let local = self.local;
        let one = |value: &Expr| self.expr(value);
        match &stmt.kind {
            StmtKind::Let { value, .. }
            | StmtKind::Expr(value)
            | StmtKind::Throw(value)
            | StmtKind::BindField { value, .. }
            | StmtKind::StageField { value, .. } => one(value),
            // Runs when the block ends, after the accumulator has grown.
            StmtKind::Defer(value) => expr_mentions(value, local),
            StmtKind::Rebind { local: target, value } => usize::from(*target == local) + one(value),
            StmtKind::Guarded { condition, stmt } => one(condition) + self.stmt(stmt),
            StmtKind::Return(value) | StmtKind::Last(value) => value.as_ref().map_or(0, one),
            StmtKind::Confirm { condition, fallback } => {
                one(condition)
                    + fallback.as_ref().map_or(0, |fallback| match fallback {
                        Fallback::Throw(value) | Fallback::Panic(value) => one(value),
                    })
            }
            StmtKind::Rethrow | StmtKind::Next => 0,
        }
    }

    fn source(&self, source: &Source) -> usize {
        match source {
            Source::Range { start, end, .. } => self.expr(start) + self.expr(end),
            Source::Array(value) | Source::Map(value) | Source::Iterating(value) | Source::Batching(value) => {
                self.expr(value)
            }
            Source::Varargs(varargs) => usize::from(*varargs == self.local),
        }
    }

    fn expr(&self, expr: &Expr) -> usize {
        let local = self.local;
        let one = |value: &Expr| self.expr(value);
        let all = |values: &[Expr]| values.iter().map(|value| self.expr(value)).sum::<usize>();
        let block = |block: &Block| self.block(block);
        match &expr.kind {
            ExprKind::Local(found) => usize::from(*found == local),
            ExprKind::Constant(_) | ExprKind::Global(_)
            | ExprKind::SelfValue
            | ExprKind::Field(_)
            | ExprKind::PendingField(_)
            | ExprKind::OwnerField(_)
            | ExprKind::EnumCase { .. }
            | ExprKind::TestCapability
            | ExprKind::Unreachable => 0,
            ExprKind::VariantNew { values, .. } => all(values),
            ExprKind::VariantTag(value)
            | ExprKind::VariantGet { value, .. }
            | ExprKind::Unary { operand: value, .. }
            | ExprKind::Coerce { value, .. }
            | ExprKind::Cast { value, .. }
            | ExprKind::Panic(value)
            | ExprKind::Unpack(value)
            | ExprKind::RangeBound { range: value, .. }
            | ExprKind::Await(value) => one(value),
            // May run later than the block.
            ExprKind::Spawn(value) => expr_mentions(value, local),
            ExprKind::Binary { left, right, .. }
            | ExprKind::Logical { left, right, .. }
            | ExprKind::RatNew { numerator: left, denominator: right }
            | ExprKind::Range { start: left, end: right, .. }
            | ExprKind::StreamWrite { sink: left, source: right, .. } => one(left) + one(right),
            ExprKind::If { condition, then_block, else_block } => {
                one(condition) + block(then_block) + else_block.as_ref().map_or(0, block)
            }
            ExprKind::Match(found) => {
                one(&found.subject)
                    + found
                        .arms
                        .iter()
                        .map(|arm| arm.values().map(one).sum::<usize>() + arm.guard.as_ref().map_or(0, block) + block(&arm.body))
                        .sum::<usize>()
                    + found.else_block.as_ref().map_or(0, block)
            }
            ExprKind::Loop(body) | ExprKind::Block(body) => block(body),
            ExprKind::For { source, body, .. } => self.source(source) + block(body),
            ExprKind::Try(found) => block(&found.body) + found.catches.iter().map(|catch| block(&catch.body)).sum::<usize>(),
            ExprKind::Call { callee, args, .. } => {
                all(args)
                    + match callee {
                        Callee::Builtin { receiver, op: Builtin::MapHas | Builtin::MapSize } => self.read(receiver),
                        Callee::Method { receiver, .. } | Callee::Role { receiver, .. } | Callee::Builtin { receiver, .. } => {
                            one(receiver)
                        }
                        Callee::Ctor { .. } | Callee::Native(_) | Callee::Test(_) => 0,
                    }
            }
            ExprKind::Array(parts) => parts.iter().flat_map(ArrayPart::exprs).map(one).sum(),
            ExprKind::Map(entries) => entries.iter().flat_map(MapEntry::exprs).map(one).sum(),
            ExprKind::Index { object, index, fallback } => self.read(object) + one(index) + fallback.as_deref().map_or(0, one),
            ExprKind::Functional(found) => {
                self.source(&found.source)
                    + found.initial.as_ref().map_or(0, one)
                    + found.found.as_deref().map_or(0, one)
                    + block(&found.body)
            }
            ExprKind::ArrayCast { parts, .. } => parts
                .iter()
                .map(|part| match part {
                    CastPart::One(value) | CastPart::Spread(value) => one(value),
                })
                .sum(),
            ExprKind::Pack { items, spread } => all(items) + spread.as_deref().map_or(0, one),
            // An anonymous action names an outer local only through a capture.
            ExprKind::Closure { captures, .. } => captures.iter().filter(|(outer, _)| *outer == local).count(),
            ExprKind::BoundRoleAction { receiver, .. } | ExprKind::BoundAction { receiver, .. } => one(receiver),
            ExprKind::CallValue { callee, args } => one(callee) + all(args),
            ExprKind::CapSelect { owner, .. } => one(owner),
            ExprKind::CapRead { cap, .. } => one(cap),
        }
    }
}

/// The span of the first expression of `block`, in source order, that
/// `test` accepts; anonymous actions are their own bodies and are not
/// entered. The walk names every form.
pub fn first_expr(block: &Block, test: &dyn Fn(&Expr) -> bool) -> Option<Span> {
    let mut found = None;
    each_block_expr(block, &mut |expr| {
        if found.is_none() {
            found = first_in(expr, test);
        }
    });
    found
}

/// Whether an expression of `stmt` (nested blocks included, anonymous
/// actions not) passes `test`.
pub fn stmt_contains(stmt: &Stmt, test: &dyn Fn(&Expr) -> bool) -> bool {
    let mut found = false;
    each_stmt_expr(stmt, &mut |expr| found = found || first_in(expr, test).is_some());
    found
}

pub fn first_in(expr: &Expr, test: &dyn Fn(&Expr) -> bool) -> Option<Span> {
    if test(expr) {
        return Some(expr.span);
    }
    let mut found = None;
    each_child(expr, &mut |child| {
        if found.is_none() {
            found = first_in(child, test);
        }
    });
    found
}

/// The expressions directly inside the statements of `block`.
pub(crate) fn each_block_expr<'e>(block: &'e Block, visit: &mut dyn FnMut(&'e Expr)) {
    for stmt in &block.stmts {
        each_stmt_expr(stmt, visit);
    }
}

fn each_stmt_expr<'e>(stmt: &'e Stmt, visit: &mut dyn FnMut(&'e Expr)) {
    match &stmt.kind {
        StmtKind::Let { value, .. }
        | StmtKind::Expr(value)
        | StmtKind::Throw(value)
        | StmtKind::Defer(value)
        | StmtKind::BindField { value, .. }
        | StmtKind::StageField { value, .. }
        | StmtKind::Rebind { value, .. } => visit(value),
        StmtKind::Guarded { condition, stmt } => {
            visit(condition);
            each_stmt_expr(stmt, visit);
        }
        StmtKind::Return(value) | StmtKind::Last(value) => {
            if let Some(value) = value {
                visit(value);
            }
        }
        StmtKind::Confirm { condition, fallback } => {
            visit(condition);
            if let Some(Fallback::Throw(value) | Fallback::Panic(value)) = fallback {
                visit(value);
            }
        }
        StmtKind::Rethrow | StmtKind::Next => {}
    }
}

pub(crate) fn each_source_expr<'e>(source: &'e Source, visit: &mut dyn FnMut(&'e Expr)) {
    match source {
        Source::Range { start, end, .. } => {
            visit(start);
            visit(end);
        }
        Source::Array(value) | Source::Map(value) | Source::Iterating(value) | Source::Batching(value) => visit(value),
        Source::Varargs(_) => {}
    }
}

/// The direct sub-expressions of `expr` (statements of nested blocks
/// included), except the body of an anonymous action.
pub(crate) fn each_child<'e>(expr: &'e Expr, visit: &mut dyn FnMut(&'e Expr)) {
    match &expr.kind {
        ExprKind::Local(_)
        | ExprKind::Constant(_) | ExprKind::Global(_)
        | ExprKind::SelfValue
        | ExprKind::Field(_)
        | ExprKind::PendingField(_)
        | ExprKind::OwnerField(_)
        | ExprKind::EnumCase { .. }
        | ExprKind::TestCapability
        | ExprKind::Unreachable
        | ExprKind::Closure { .. } => {}
        ExprKind::VariantNew { values, .. } => values.iter().for_each(&mut *visit),
        ExprKind::VariantTag(value)
        | ExprKind::VariantGet { value, .. }
        | ExprKind::Unary { operand: value, .. }
        | ExprKind::Coerce { value, .. }
        | ExprKind::Cast { value, .. }
        | ExprKind::Panic(value)
        | ExprKind::Unpack(value)
        | ExprKind::RangeBound { range: value, .. }
        | ExprKind::Await(value)
        | ExprKind::Spawn(value) => visit(value),
        ExprKind::Binary { left, right, .. }
        | ExprKind::Logical { left, right, .. }
        | ExprKind::RatNew { numerator: left, denominator: right }
        | ExprKind::Range { start: left, end: right, .. }
        | ExprKind::StreamWrite { sink: left, source: right, .. } => {
            visit(left);
            visit(right);
        }
        ExprKind::If { condition, then_block, else_block } => {
            visit(condition);
            each_block_expr(then_block, visit);
            if let Some(block) = else_block {
                each_block_expr(block, visit);
            }
        }
        ExprKind::Match(found) => {
            visit(&found.subject);
            for arm in &found.arms {
                arm.values().for_each(&mut *visit);
                if let Some(guard) = &arm.guard {
                    each_block_expr(guard, visit);
                }
                each_block_expr(&arm.body, visit);
            }
            if let Some(block) = &found.else_block {
                each_block_expr(block, visit);
            }
        }
        ExprKind::Loop(block) | ExprKind::Block(block) => each_block_expr(block, visit),
        ExprKind::For { source, body, .. } => {
            each_source_expr(source, visit);
            each_block_expr(body, visit);
        }
        ExprKind::Try(found) => {
            each_block_expr(&found.body, visit);
            for catch in &found.catches {
                each_block_expr(&catch.body, visit);
            }
        }
        ExprKind::Call { callee, args, .. } => {
            match callee {
                Callee::Method { receiver, .. } | Callee::Role { receiver, .. } | Callee::Builtin { receiver, .. } => {
                    visit(receiver)
                }
                Callee::Ctor { .. } | Callee::Native(_) | Callee::Test(_) => {}
            }
            args.iter().for_each(&mut *visit);
        }
        ExprKind::Array(parts) => {
            for part in parts {
                part.exprs().for_each(&mut *visit);
            }
        }
        ExprKind::Map(entries) => {
            for entry in entries {
                entry.exprs().for_each(&mut *visit);
            }
        }
        ExprKind::Index { object, index, fallback } => {
            visit(object);
            visit(index);
            if let Some(fallback) = fallback {
                visit(fallback);
            }
        }
        ExprKind::Functional(found) => {
            each_source_expr(&found.source, visit);
            if let Some(initial) = &found.initial {
                visit(initial);
            }
            if let Some(value) = &found.found {
                visit(value);
            }
            each_block_expr(&found.body, visit);
        }
        ExprKind::ArrayCast { parts, .. } => {
            for part in parts {
                match part {
                    CastPart::One(value) | CastPart::Spread(value) => visit(value),
                }
            }
        }
        ExprKind::Pack { items, spread } => {
            items.iter().for_each(&mut *visit);
            if let Some(spread) = spread {
                visit(spread);
            }
        }
        ExprKind::BoundRoleAction { receiver, .. } | ExprKind::BoundAction { receiver, .. } => visit(receiver),
        ExprKind::CallValue { callee, args } => {
            visit(callee);
            args.iter().for_each(&mut *visit);
        }
        ExprKind::CapSelect { owner, .. } => visit(owner),
        ExprKind::CapRead { cap, .. } => visit(cap),
    }
}

/// Whether any constructor publishes `self` before construction finishes (§11.4).
/// Lowering (`lowering/ctx.rs`) uses this rule to select the hidden pending field.
pub(crate) fn escapes_self(bodies: &[Body], object: ObjectId) -> bool {
    bodies.iter().any(|body| {
        matches!(body.owner, BodyOwner::Ctor { object: owner, .. } if owner == object)
            && first_expr(&body.block, &|expr| matches!(expr.kind, ExprKind::SelfValue)).is_some()
    })
}
