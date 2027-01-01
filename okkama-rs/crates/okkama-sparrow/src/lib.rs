//! Программа Sparrow — регистровый байткод Okkama (SPB, [`VERSION`]), независимый от
//! компилятора. Кодоген переводит OIR-2 в эту модель, машина Sparrow
//! (`sparrow-core`) исполняет её.
//!
//! Функция — плоский массив инструкций над регистрами кадра; переходы — по
//! индексам инструкций с параллельными присваиваниями регистров
//! ([`Target`]); отказы ловит таблица [`Handler`] диапазонов инструкций.
//! Таблицы типов, объектов, ролей, enum, caps и функций — часть файла: VM не
//! нужен исходник. Бинарная форма — [`encode`]/[`decode`], текстовая
//! (ассемблер) — [`assemble`]/[`disassemble`]; обе однозначны и обратимы.

pub mod layout;
pub mod session;
pub mod stops;

mod asm;
mod codec;
mod liveness;
mod operand;
mod typing;
mod verify;

pub use asm::{AsmError, assemble, assemble_unverified, disassemble};
pub use codec::{CodecError, MAX_FILE_BYTES, VERSION, decode, encode};
pub use liveness::{LiveSets, MAX_LIVENESS_BYTES, live_counts, live_sets, live_weight, written};
pub use okkama_runtime_abi as abi;
pub use operand::{Access, Operand};
pub use typing::{HandleNames, abi_type_matches, native_signature_matches};

use std::fmt;

/// Регистр кадра (читаемый операнд).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Register(pub u32);

/// Регистр-назначение инструкции.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Dst(pub Register);

/// Индексы таблиц программы.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FuncRef(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectRef(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RoleRef(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EnumRef(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapRef(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VariantRef(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeRef(pub u32);

/// Переход: индекс инструкции и параллельные присваивания (назначение,
/// источник) — сначала читаются все источники, затем пишутся назначения.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub pc: u32,
    pub moves: Vec<(Register, Register)>,
}

/// Константа инструкции `const`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Constant {
    /// Каноническая десятичная запись целого любой разрядности.
    Int(String),
    Bool(bool),
    Byte(u8),
    /// Биты конечного binary64.
    Float(u64),
    Char(char),
    Str(String),
}

macro_rules! op_enum {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $code:literal, $text:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($variant),* }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),*];

            pub fn code(self) -> u8 {
                match self { $($name::$variant => $code),* }
            }

            pub fn from_code(code: u8) -> Option<Self> {
                match code { $($code => Some($name::$variant),)* _ => None }
            }

            pub fn name(self) -> &'static str {
                match self { $($name::$variant => $text),* }
            }

            pub fn from_name(name: &str) -> Option<Self> {
                match name { $($text => Some($name::$variant),)* _ => None }
            }
        }
    };
}

op_enum! {
    /// Сравнение (`lt` и т. п.).
    Cmp { Eq = 0, "eq", Ne = 1, "ne", Lt = 2, "lt", Le = 3, "le", Gt = 4, "gt", Ge = 5, "ge" }
}

op_enum! {
    /// Строковая функция `str.fn` (#210, #231): поиск, края, регистр, повтор.
    StrFn {
        Find = 0, "find",
        FindLast = 1, "find_last",
        StartsWith = 2, "starts_with",
        EndsWith = 3, "ends_with",
        TrimStart = 4, "trim_start",
        TrimEnd = 5, "trim_end",
        Lower = 6, "lower",
        Upper = 7, "upper",
        Repeat = 8, "repeat",
        Characters = 9, "characters",
        Format = 10, "format",
    }
}

op_enum! {
    /// Битовое действие над словом `int` или `byte` (§16.2).
    BitOp {
        BitCount = 0, "bit_count",
        LeadingZeros = 1, "leading_zeros",
        TrailingZeros = 2, "trailing_zeros",
        RotateLeft = 3, "rotl",
        RotateRight = 4, "rotr",
        ReverseBits = 5, "reverse_bits",
        SwapBytes = 6, "swap_bytes",
    }
}

impl BitOp {
    /// Результат — число битов (`int`).
    pub fn counts(self) -> bool {
        matches!(self, BitOp::BitCount | BitOp::LeadingZeros | BitOp::TrailingZeros)
    }
}

op_enum! {
    /// Наблюдение и отмена Future (§13.2).
    FutOp { Cancel = 0, "cancel", Done = 1, "done", Cancelled = 2, "cancelled" }
}

op_enum! {
    /// Вид типа в `catch`.
    CatchKind { Object = 0, "object", Role = 1, "role", Variant = 2, "variant" }
}

op_enum! {
    /// Код программной ошибки `trap` (§5.3).
    TrapCode { Confirm = 0, "confirm", Range = 1, "range", Empty = 2, "empty", Unbound = 3, "unbound", Unreachable = 4, "unreachable", Pending = 5, "pending" }
}

macro_rules! instructions {
    ($( $(#[$doc:meta])* $name:ident = $code:literal, $mnemonic:literal { $($field:ident : $ty:ty),* $(,)? } )*) => {
        /// Инструкция Sparrow. Порядок полей — порядок операндов в коде и ассемблере.
        #[derive(Clone, Debug, PartialEq, Eq, Hash)]
        pub enum Instruction {
            $( $(#[$doc])* $name { $($field: $ty),* }, )*
        }

        impl Instruction {
            pub fn opcode(&self) -> u8 {
                match self { $( Instruction::$name { .. } => $code, )* }
            }

            pub fn mnemonic(&self) -> &'static str {
                match self { $( Instruction::$name { .. } => $mnemonic, )* }
            }

            /// Все мнемоники в порядке объявления (не в порядке кодов операций).
            pub const MNEMONICS: &'static [&'static str] = &[$($mnemonic),*];

            /// Код, мнемоника и типы операндов каждой инструкции: то, что
            /// закреплено за версией SPB (#1061, `codec::tests`).
            #[cfg(test)]
            pub(crate) const SIGNATURES: &'static [(u8, &'static str, &'static str)] =
                &[$(($code, $mnemonic, stringify!($($ty),*))),*];

            pub(crate) fn encode_operands(&self, writer: &mut codec::Writer) {
                match self {
                    $( #[allow(unused_variables)] Instruction::$name { $($field),* } => { $( Operand::encode($field, writer); )* } )*
                }
            }

            pub(crate) fn decode_operands(code: u8, reader: &mut codec::Reader<'_>) -> Result<Self, CodecError> {
                match code {
                    $( $code => Ok(Instruction::$name { $($field: <$ty as Operand>::decode(reader)?),* }), )*
                    other => Err(reader.error(format!("unknown opcode {other}"))),
                }
            }

            pub(crate) fn print_operands(&self, out: &mut String) {
                match self {
                    $( #[allow(unused_variables, unused_mut, unused_assignments)] Instruction::$name { $($field),* } => {
                        let mut first = true;
                        $(
                            out.push_str(if first { " " } else { ", " });
                            first = false;
                            Operand::print($field, out);
                        )*
                    } )*
                }
            }

            pub(crate) fn parse_operands(mnemonic: &str, parser: &mut asm::Parser<'_>) -> Result<Self, AsmError> {
                match mnemonic {
                    $( #[allow(unused_mut, unused_variables, unused_assignments)] $mnemonic => {
                        let mut first = true;
                        $(
                            if !first { parser.comma()?; }
                            first = false;
                            let $field = <$ty as Operand>::parse(parser)?;
                        )*
                        Ok(Instruction::$name { $($field),* })
                    } )*
                    other => Err(parser.error_after(format!("unknown instruction `{other}`"))),
                }
            }

            /// Обход операндов: регистры, переходы и ссылки на таблицы.
            pub fn visit(&self, visitor: &mut dyn FnMut(Access<'_>)) {
                match self {
                    $( #[allow(unused_variables)] Instruction::$name { $($field),* } => { $( Operand::visit($field, visitor); )* } )*
                }
            }
        }
    };
}

// Новая инструкция, новый код в `op_enum!` или другой состав операндов — это
// несовместимое изменение формата: `codec::VERSION` растёт вместе с ним, чтобы
// старый рантайм отказал файлу по версии, а не на неизвестном коде (#1061).
// Тест `codec::tests::the_instruction_set_is_pinned_to_the_version` сверяет набор
// с версией.
instructions! {
    /// Константа.
    Const = 1, "const" { dst: Dst, value: Constant }
    /// Копия значения: `succ.take`, `future.handoff`, `retag`, `map.retag`, `cap.make`.
    Move = 2, "move" { dst: Dst, source: Register }
    /// Заглушка значения типа назначения: её переносят (`move`, рёбра, поля `obj.new`/`obj.init`),
    /// а читают только под проверкой связывания — это проверяет верификатор (#1069).
    Undef = 3, "undef" { dst: Dst }

    IntAdd = 10, "int.add" { dst: Dst, left: Register, right: Register }
    IntSub = 11, "int.sub" { dst: Dst, left: Register, right: Register }
    IntMul = 12, "int.mul" { dst: Dst, left: Register, right: Register }
    /// Остаток усечённого деления; делитель 0 — программная ошибка.
    IntMod = 13, "int.mod" { dst: Dst, left: Register, right: Register }
    /// Частное, усечённое к нулю: `(a / b).int()` без дроби (#1686); делитель 0 — программная ошибка.
    IntDiv = 166, "int.div" { dst: Dst, left: Register, right: Register }
    IntAnd = 14, "int.and" { dst: Dst, left: Register, right: Register }
    IntOr = 15, "int.or" { dst: Dst, left: Register, right: Register }
    IntXor = 16, "int.xor" { dst: Dst, left: Register, right: Register }
    IntShl = 17, "int.shl" { dst: Dst, left: Register, right: Register }
    IntShr = 18, "int.shr" { dst: Dst, left: Register, right: Register }
    IntUshr = 19, "int.ushr" { dst: Dst, left: Register, right: Register }
    IntNeg = 20, "int.neg" { dst: Dst, operand: Register }
    IntNot = 21, "int.not" { dst: Dst, operand: Register }
    IntAbs = 22, "int.abs" { dst: Dst, operand: Register }
    /// Знак `int`, `float` или `rat`: −1, 0 или 1.
    Sign = 23, "sign" { dst: Dst, operand: Register }
    IntCmp = 24, "int.cmp" { op: Cmp, dst: Dst, left: Register, right: Register }
    /// `int|float|rat → byte`: вне 0..255 — программная ошибка с префиксом `context`.
    ByteFrom = 25, "byte.from" { dst: Dst, source: Register, context: Option<String> }
    /// Преобразование §16.1; целевой тип — тип регистра назначения.
    Convert = 26, "cvt" { dst: Dst, source: Register }
    Bits = 27, "bits" { op: BitOp, byte: bool, dst: Dst, value: Register, count: Option<Register> }

    ByteAnd = 30, "byte.and" { dst: Dst, left: Register, right: Register }
    ByteOr = 31, "byte.or" { dst: Dst, left: Register, right: Register }
    ByteXor = 32, "byte.xor" { dst: Dst, left: Register, right: Register }
    ByteShl = 33, "byte.shl" { dst: Dst, left: Register, right: Register }
    ByteShr = 34, "byte.shr" { dst: Dst, left: Register, right: Register }
    ByteUshr = 35, "byte.ushr" { dst: Dst, left: Register, right: Register }
    ByteNot = 36, "byte.not" { dst: Dst, operand: Register }
    ByteCmp = 37, "byte.cmp" { op: Cmp, dst: Dst, left: Register, right: Register }
    CharCmp = 38, "char.cmp" { op: Cmp, dst: Dst, left: Register, right: Register }

    BoolNot = 40, "bool.not" { dst: Dst, operand: Register }
    BoolCmp = 41, "bool.cmp" { op: Cmp, dst: Dst, left: Register, right: Register }

    FloatAdd = 50, "float.add" { dst: Dst, left: Register, right: Register }
    FloatSub = 51, "float.sub" { dst: Dst, left: Register, right: Register }
    FloatMul = 52, "float.mul" { dst: Dst, left: Register, right: Register }
    FloatDiv = 53, "float.div" { dst: Dst, left: Register, right: Register }
    FloatMod = 54, "float.mod" { dst: Dst, left: Register, right: Register }
    FloatPow = 55, "float.pow" { dst: Dst, left: Register, right: Register }
    FloatNeg = 56, "float.neg" { dst: Dst, operand: Register }
    FloatAbs = 57, "float.abs" { dst: Dst, operand: Register }
    FloatSqrt = 58, "float.sqrt" { dst: Dst, operand: Register }
    FloatCmp = 59, "float.cmp" { op: Cmp, dst: Dst, left: Register, right: Register }

    /// Дробь из двух `int`; знаменатель 0 — программная ошибка.
    RatNew = 60, "rat.new" { dst: Dst, left: Register, right: Register }
    RatAdd = 61, "rat.add" { dst: Dst, left: Register, right: Register }
    RatSub = 62, "rat.sub" { dst: Dst, left: Register, right: Register }
    RatMul = 63, "rat.mul" { dst: Dst, left: Register, right: Register }
    RatDiv = 64, "rat.div" { dst: Dst, left: Register, right: Register }
    RatMod = 65, "rat.mod" { dst: Dst, left: Register, right: Register }
    RatNeg = 66, "rat.neg" { dst: Dst, operand: Register }
    RatAbs = 67, "rat.abs" { dst: Dst, operand: Register }
    RatCmp = 68, "rat.cmp" { op: Cmp, dst: Dst, left: Register, right: Register }
    /// Числитель или знаменатель (`denominator`) дроби как `int`.
    RatPart = 69, "rat.part" { dst: Dst, value: Register, denominator: bool }

    StrConcat = 70, "str.concat" { dst: Dst, left: Register, right: Register }
    StrCmp = 71, "str.cmp" { op: Cmp, dst: Dst, left: Register, right: Register }
    StrLen = 72, "str.len" { dst: Dst, text: Register }
    StrSlice = 73, "str.slice" { dst: Dst, text: Register, start: Register, end: Register }
    StrSplit = 74, "str.split" { dst: Dst, text: Register, separator: Register }
    StrReplace = 75, "str.replace" { dst: Dst, text: Register, pattern: Register, replacement: Register }
    StrReplaceFirst = 76, "str.replace_first" { dst: Dst, text: Register, pattern: Register, replacement: Register }
    StrTrim = 77, "str.trim" { dst: Dst, text: Register }
    StrChomp = 78, "str.chomp" { dst: Dst, text: Register }
    StrUtf8 = 79, "str.utf8" { dst: Dst, text: Register }
    /// Строковая функция `op` над `args` (первый — строка, #210).
    StrFn = 86, "str.fn" { op: StrFn, dst: Dst, args: Vec<Register> }
    /// Значение `globals[global]` программы (#153).
    GlobalGet = 87, "global.get" { dst: Dst, global: u32 }

    /// Глубокое равенство (§16.3), только `eq`/`ne`.
    ValCmp = 80, "val.cmp" { op: Cmp, dst: Dst, left: Register, right: Register }
    EnumCase = 81, "enum.case" { dst: Dst, ty: EnumRef, case: u32 }
    EnumCmp = 82, "enum.cmp" { op: Cmp, dst: Dst, left: Register, right: Register }
    AnyBox = 83, "any.box" { dst: Dst, source: Register }
    RangeNew = 84, "range.new" { dst: Dst, start: Register, end: Register, inclusive: bool }
    /// `range.start` или (`end`) эксклюзивная верхняя граница.
    RangePart = 85, "range.part" { dst: Dst, range: Register, end: bool }

    ObjNew = 90, "obj.new" { dst: Dst, object: ObjectRef, fields: Vec<Register> }
    /// Связать поле объекта, чей `self` ушёл значением до конца конструктора (§11.3).
    ObjInit = 91, "obj.init" { object: Register, field: u32, value: Register }
    ObjGet = 92, "obj.get" { dst: Dst, object: Register, field: u32 }
    /// Successor: новый объект из полей с заменами.
    ObjNext = 93, "obj.next" { dst: Dst, object: Register, updates: Vec<(u32, Register)> }
    /// Конкретный объект → ссылка роли; объект обязан её делать.
    RoleWrap = 94, "role.wrap" { dst: Dst, source: Register, role: RoleRef }
    /// Ссылка роли → ссылка другой роли; иначе программная ошибка `message`.
    RoleNarrow = 95, "role.narrow" { dst: Dst, source: Register, role: RoleRef, message: String }

    /// Значение варианта (#290): объект случая `case` из полей.
    VariantNew = 151, "variant.new" { dst: Dst, variant: VariantRef, case: u32, fields: Vec<Register> }
    /// Номер активного случая (`int`).
    VariantTag = 152, "variant.tag" { dst: Dst, value: Register }
    /// Поле `field` случая `case`; другой активный случай — программная ошибка.
    VariantGet = 153, "variant.get" { dst: Dst, value: Register, case: u32, field: u32 }
    /// Объект случая → значение варианта.
    VariantOf = 154, "variant.of" { dst: Dst, source: Register, variant: VariantRef }

    ArrayNew = 100, "arr.new" { dst: Dst, elements: Vec<Register> }
    ArrayLen = 101, "arr.len" { dst: Dst, array: Register }
    ArrayGet = 102, "arr.get" { dst: Dst, array: Register, index: Register }
    ArraySlice = 103, "arr.slice" { dst: Dst, array: Register, start: Register, end: Register }
    /// `array.replaced(index, value)` (#250): a copy with one element
    /// replaced; out of bounds is a program error, as for `arr.get`.
    ArrayReplace = 155, "arr.replace" { dst: Dst, array: Register, index: Register, value: Register }
    /// `array.removed_at(index)` (#251): a copy without one element; out of
    /// bounds is a program error, as for `arr.get`.
    ArrayRemove = 156, "arr.remove" { dst: Dst, array: Register, index: Register }
    ArrayJoin = 104, "arr.join" { dst: Dst, array: Register, separator: Register }
    /// `a + b + ...`: один массив под сумму длин частей.
    ArrayConcat = 96, "arr.concat" { dst: Dst, parts: Vec<Register> }
    /// `a - b - ...`: элементы `array`, не равные ни одному элементу `removed`.
    ArrayDiff = 97, "arr.diff" { dst: Dst, array: Register, removed: Vec<Register> }
    BuilderNew = 105, "builder.new" { dst: Dst }
    BuilderPush = 106, "builder.push" { dst: Dst, builder: Register, value: Register }
    BuilderAppend = 107, "builder.append" { dst: Dst, builder: Register, array: Register }
    BuilderRange = 108, "builder.range" { dst: Dst, builder: Register, start: Register, end: Register, inclusive: bool }
    BuilderFinish = 109, "builder.finish" { dst: Dst, builder: Register }

    MapNew = 110, "map.new" { dst: Dst, entries: Vec<(Register, Register)> }
    MapLen = 111, "map.len" { dst: Dst, map: Register }
    MapHas = 112, "map.has" { dst: Dst, map: Register, key: Register }
    MapGet = 113, "map.get" { dst: Dst, map: Register, key: Register }
    MapKeys = 114, "map.keys" { dst: Dst, map: Register }
    MapValues = 115, "map.values" { dst: Dst, map: Register }
    /// `a + b + ...`: записи всех частей; повтор ключа — значение правой части.
    MapMerge = 98, "map.merge" { dst: Dst, parts: Vec<Register> }
    /// `a - b - ...`: записи `map`, ключей которых нет ни в одной из `removed`.
    MapDiff = 99, "map.diff" { dst: Dst, map: Register, removed: Vec<Register> }
    MapBuilderNew = 116, "mbuilder.new" { dst: Dst }
    /// A builder that begins with the entries of `map`, which keeps its own (#1852): large maps share their nodes, so
    /// this takes the same time at any size, and the first `mbuilder.put` beside them copies one path.
    MapBuilderFrom = 167, "mbuilder.from" { dst: Dst, map: Register }
    MapBuilderPut = 117, "mbuilder.put" { dst: Dst, builder: Register, key: Register, value: Register }
    MapBuilderFinish = 118, "mbuilder.finish" { dst: Dst, builder: Register }
    /// Запись `entry` (с 0) литерала словаря со стражами (#1569): ключ, уже
    /// бывший в сборщике, — отказ литерала, как у `map.new` (#954).
    MapBuilderInsert = 165, "mbuilder.insert" { dst: Dst, builder: Register, key: Register, value: Register, entry: u32 }

    /// Прямой вызов; результат async-функции — холодный Future.
    Call = 120, "call" { dst: Option<Dst>, function: FuncRef, args: Vec<Register> }
    /// Значение-функция над захватами.
    Closure = 121, "fn.closure" { dst: Dst, function: FuncRef, captures: Vec<Register> }
    CallFn = 122, "call.fn" { dst: Option<Dst>, callee: Register, args: Vec<Register> }
    /// Слот роли на ссылке роли `role`.
    CallRole = 123, "call.role" { dst: Option<Dst>, receiver: Register, role: RoleRef, slot: u32, args: Vec<Register> }
    /// Поле cap вычисляется заново над владельцем (§8.5).
    CallCap = 124, "call.cap" { dst: Dst, cap: Register, ty: CapRef, field: u32 }
    /// Consume the outcome of a compiler-proven unique temporary Future.
    AwaitTake = 157, "await.take" { dst: Option<Dst>, future: Register }
    Await = 125, "await" { dst: Option<Dst>, future: Register }
    /// Запустить Future сейчас; результат — тот же Future.
    FutSpawn = 126, "fut.spawn" { dst: Dst, future: Register }
    Fut = 127, "fut" { op: FutOp, dst: Option<Dst>, future: Register }
    /// Синхронный action в процессе-воркере (§18.1).
    WorkerSpawn = 128, "worker.spawn" { dst: Dst, entry: Register, args: Vec<Register>, direct: bool }
    WorkerBind = 129, "worker.bind" { dst: Dst, action: Register, entry: Register, fields: Vec<Register> }

    /// Регион владения области (§7).
    RegionEnter = 130, "region.enter" { dst: Dst }
    RegionAdopt = 131, "region.adopt" { region: Register, value: Register }
    RegionTransfer = 132, "region.transfer" { from: Register, to: Register, value: Register }
    RegionTrack = 133, "region.track" { region: Register, value: Register }
    /// Закрыть регион: `destroy` его идентичностей (кроме достижимых из `keep`).
    RegionLeave = 134, "region.leave" { region: Register, keep: Option<Register> }
    /// Закрыть регион на пути отказа; результат — отказ с вторичными отказами destroy.
    RegionUnwind = 135, "region.unwind" { dst: Dst, region: Register, failure: Register }
    /// `region.leave` в async-функции: точка приостановки, async destroy
    /// ожидаются, отмена до конца закрытия не доставляется (#154).
    RegionSettle = 138, "region.settle" { region: Register, keep: Option<Register> }
    /// `region.unwind` в async-функции (#154).
    RegionSettleUnwind = 139, "region.settle_unwind" { dst: Dst, region: Register, failure: Register }
    FailSecondary = 136, "fail.secondary" { dst: Dst, primary: Register, cleanup: Register }
    FailCaused = 137, "fail.caused" { dst: Dst, new: Register, handled: Register }
    /// #909 2b: a static resource (its identity never leaves the scope); no region walk adopts it.
    ResourcePin = 158, "resource.pin" { value: Register }
    /// Destroy a pinned resource at its scope's exit, once; a destroy failure fails the instruction.
    ResourceLeave = 159, "resource.leave" { value: Register }
    /// The same on the failure path; the result is `failure` with the destroy's failure as secondary.
    ResourceUnwind = 160, "resource.unwind" { dst: Dst, value: Register, failure: Register }
    /// #329: `resource.leave` of a static resource with an async destroy: a suspension point like
    /// `region.settle` (the destroy is awaited shielded); a destroy failure fails the instruction.
    ResourceSettle = 161, "resource.settle" { value: Register }
    /// The same on the failure path; the result is `failure` with the destroy's failure as secondary.
    ResourceSettleUnwind = 162, "resource.settle_unwind" { dst: Dst, value: Register, failure: Register }
    /// `builder.new` с местом под `count` элементов (#1171): подсказка ёмкости, когда длина
    /// результата известна заранее (`map` над диапазоном, массивом или словарём). Отрицательное
    /// или большое `count` рантайм ограничивает.
    BuilderSized = 163, "builder.sized" { dst: Dst, count: Register }
    /// `a + b + c …` над строками одной инструкцией (#1177): каждая часть копируется один раз.
    /// Части вычислены слева направо до неё; длинная или цепочечная часть — попарно, как `str.concat`.
    StrConcatN = 164, "str.concat_n" { dst: Dst, parts: Vec<Register> }

    Jump = 140, "jmp" { target: Target }
    Branch = 141, "br" { condition: Register, then_target: Target, else_target: Target }
    Return = 142, "ret" { value: Option<Register> }
    Panic = 143, "panic" { message: Register }
    Trap = 144, "trap" { code: TrapCode, message: String }
    Unreachable = 145, "unreachable" {}
    Throw = 146, "throw" { value: Register }
    Raise = 147, "raise" { failure: Register }
    /// Выбор catch (§6.4): при совпадении пойманное значение пишется в `value`
    /// после присваиваний `handler`, иначе переход в `next`.
    Catch = 148, "catch" { failure: Register, kind: CatchKind, ty: u32, value: Dst, handler: Target, next: Target }
    /// `xs[i] else …`: найденный элемент пишется в `value` на ребре `found`.
    ArrayLookup = 149, "arr.lookup" { array: Register, index: Register, value: Dst, found: Target, missing: Target }
    MapLookup = 150, "map.lookup" { map: Register, key: Register, value: Dst, found: Target, missing: Target }
}

impl Instruction {
    /// Последняя инструкция участка: управление не переходит к следующей.
    pub fn is_terminator(&self) -> bool {
        matches!(
            self,
            Instruction::Jump { .. }
                | Instruction::Branch { .. }
                | Instruction::Return { .. }
                | Instruction::Panic { .. }
                | Instruction::Trap { .. }
                | Instruction::Unreachable {}
                | Instruction::Throw { .. }
                | Instruction::Raise { .. }
                | Instruction::Catch { .. }
                | Instruction::ArrayLookup { .. }
                | Instruction::MapLookup { .. }
        )
    }
}

/// A type-table entry for bytecode lowered from OIR-2; nested types refer to earlier entries.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Int,
    Bool,
    Byte,
    Float,
    Rat,
    Char,
    Str,
    Object(ObjectRef),
    Successor(ObjectRef),
    Role(RoleRef),
    Enum(EnumRef),
    /// Значение варианта: ссылка на объект одного из его случаев (#290).
    Variant(VariantRef),
    Failure,
    Array(TypeRef),
    Never,
    Builder(TypeRef),
    Map(TypeRef, TypeRef),
    MapBuilder(TypeRef, TypeRef),
    Region,
    Handle(u32),
    Any,
    Range,
    Fn { params: Vec<TypeRef>, result: Option<TypeRef> },
    /// `future<R>`; `None` — `future<void>`.
    Future(Option<TypeRef>),
    Cap(CapRef),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumDecl {
    pub name: String,
    pub cases: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleMethod {
    pub name: String,
    pub params: Vec<TypeRef>,
    pub result: Option<TypeRef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleDecl {
    pub name: String,
    /// Системная роль (`Error`).
    pub builtin: bool,
    pub methods: Vec<RoleMethod>,
}

impl RoleDecl {
    pub fn is_error(&self) -> bool {
        self.builtin && self.name == "Error"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Witness {
    pub role: RoleRef,
    pub slots: Vec<FuncRef>,
}

/// Вариант (#290): у каждого случая свой объект раскладки с полями payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantDecl {
    pub name: String,
    pub cases: Vec<(String, ObjectRef)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectDecl {
    pub name: String,
    pub fields: Vec<(String, TypeRef)>,
    pub does: Vec<Witness>,
    pub destroy: Option<FuncRef>,
    /// The fields the object's `order` compares, first to last, when it does nothing else (#1932): a sort may
    /// compare them itself. Empty when `order` has to be called.
    pub order: Vec<OrderKey>,
    /// Системный объект рантайма (`NativeFailure`, `Cancelled`).
    pub builtin: bool,
}

/// One field an object is ordered by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrderKey {
    pub field: u32,
    /// The greatest value comes first.
    pub descending: bool,
}

impl ObjectDecl {
    pub fn is_native_failure(&self) -> bool {
        self.builtin && self.name == "NativeFailure"
    }
}

/// `const` модуля (#153): значение типа `ty` строит `init` (без параметров)
/// при запуске программы, а `global.get` читает его без копии.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalDecl {
    pub ty: TypeRef,
    pub init: FuncRef,
    /// Значение, записанное данными (#506): рантайм строит его при первом
    /// чтении сам, без вызова `init`; `init` тогда только читает global.
    pub data: Option<Data>,
}

/// Значение константы модуля данными (#506): скаляр, массив или словарь из
/// таких же значений; форма совпадает с типом global.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    Scalar(Constant),
    Array(Vec<Data>),
    Map(Vec<(Data, Data)>),
}

impl Data {
    /// Наибольшая вложенность массивов и словарей в данных.
    pub const MAX_DEPTH: usize = 64;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapDecl {
    pub name: String,
    pub owner: ObjectRef,
    pub fields: Vec<(String, FuncRef)>,
}

/// Intrinsic (§14.2): тела нет, его даёт рантайм.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Intrinsic {
    pub name: String,
    pub objects: Vec<ObjectRef>,
    pub helpers: Vec<FuncRef>,
}

/// Диапазон инструкций `[start, end)`, чей отказ переходит в `target`;
/// отказ пишется в `failure` после присваиваний перехода.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handler {
    pub start: u32,
    pub end: u32,
    pub target: Target,
    pub failure: Register,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function {
    pub symbol: String,
    /// `async`: вызов даёт холодный Future, тело исполняется при `await`.
    pub is_async: bool,
    /// `native`: символ provider рантайма; кода нет.
    pub native: Option<String>,
    pub intrinsic: Option<Intrinsic>,
    /// Тип каждого регистра кадра.
    pub registers: Vec<TypeRef>,
    pub params: Vec<Register>,
    /// `None` — void.
    pub result: Option<TypeRef>,
    pub code: Vec<Instruction>,
    /// Упорядочены по `start`, не пересекаются.
    pub handlers: Vec<Handler>,
}

impl Function {
    /// Обработчик отказа инструкции `pc`.
    pub fn handler_at(&self, pc: u32) -> Option<&Handler> {
        let index = self.handlers.partition_point(|handler| handler.start <= pc);
        index
            .checked_sub(1)
            .and_then(|index| self.handlers.get(index))
            .filter(|handler| pc < handler.end)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Program {
    pub module: String,
    pub version: String,
    pub types: Vec<Type>,
    pub enums: Vec<EnumDecl>,
    pub roles: Vec<RoleDecl>,
    pub objects: Vec<ObjectDecl>,
    pub variants: Vec<VariantDecl>,
    pub handles: Vec<String>,
    pub caps: Vec<CapDecl>,
    pub globals: Vec<GlobalDecl>,
    pub functions: Vec<Function>,
    pub entry: Option<FuncRef>,
    /// Тестовый профиль: имя и функция каждого теста корня.
    pub tests: Option<Vec<(String, FuncRef)>>,
    /// Every `...` stub site of the program's source (#1402), whether or not its code was kept: a launch warns
    /// of each before the program runs.
    pub unimplemented: Vec<Unimplemented>,
}

/// A `...` stub site (#1402): the file as the compiler named it and the one-based line.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Unimplemented {
    pub file: String,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyError {
    pub function: Option<String>,
    pub instruction: Option<usize>,
    pub message: String,
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.function, self.instruction) {
            (Some(function), Some(index)) => write!(f, "Sparrow @{function} instruction {index}: {}", self.message),
            (Some(function), None) => write!(f, "Sparrow @{function}: {}", self.message),
            _ => write!(f, "Sparrow program: {}", self.message),
        }
    }
}

impl std::error::Error for VerifyError {}

impl Program {
    /// Проверяет ссылки таблиц, регистры, переходы, обработчики,
    /// инициализацию регистров на всех путях до чтения и типы операндов.
    pub fn verify(&self) -> Result<(), VerifyError> {
        verify::verify(self)
    }

    /// Per object, the fields into which some `obj.new` or `obj.init` may store a stub of `undef`
    /// (#1076): `fields[object][field]`, an empty list for an object without such a field. An
    /// over-approximation of what [`Program::verify`] lets through; a runtime checks reads of these
    /// fields, and only of these, for the stub.
    pub fn stub_fields(&self) -> Vec<Vec<bool>> {
        verify::stub_fields(self)
    }

    /// Структурное равенство типов (одинаковые типы могут стоять в таблице дважды).
    pub fn same_type(&self, a: TypeRef, b: TypeRef) -> bool {
        typing::same(self, a, b)
    }

    pub fn ty(&self, ty: TypeRef) -> Option<&Type> {
        self.types.get(ty.0 as usize)
    }

    pub fn function(&self, function: FuncRef) -> Option<&Function> {
        self.functions.get(function.0 as usize)
    }
}
