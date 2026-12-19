//! #1526: what the comparisons of a small-int version (#1113) already prove about its ints.
//!
//! Every int register of that version holds a value of the small range, so `l < r` on the taken edge says that `l`
//! is below the range's maximum and `r` above its minimum: `l + 1` and `r - 1` stay small and need no check. That is
//! a `for`'s counter, and the two ends of a search. A counter that started at 0 or more and is below an array's
//! length needs no bounds check either.
//!
//! A forward must-analysis over the bytecode: a fact holds at an instruction when it holds on every way there.
use okkama_sparrow::{Cmp, Constant, Function, Instruction as I, Register, Target, written};

/// A function above these sizes gets no facts (its checks stay): the analysis copies a state per leader.
const MAX_CODE: usize = 4096;
const MAX_REGISTERS: usize = 512;

/// Per instruction: the checks that cannot fail.
#[derive(Default)]
pub(super) struct Facts {
    /// The `int.add` or `int.sub` stays in the small range.
    small: Vec<bool>,
    /// The `array.get`'s index is inside the array.
    inside: Vec<bool>,
}

impl Facts {
    pub(super) fn stays_small(&self, pc: usize) -> bool {
        self.small.get(pc).copied().unwrap_or(false)
    }
    pub(super) fn stays_inside(&self, pc: usize) -> bool {
        self.inside.get(pc).copied().unwrap_or(false)
    }
}

/// What is known of one register.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Known {
    /// Below the small range's maximum.
    below: bool,
    /// Above the small range's minimum.
    above: bool,
    /// Zero or more.
    natural: bool,
    /// Exactly 1.
    one: bool,
    /// The length of the array in this register.
    length_of: Option<u32>,
    /// Less than the length of the array in this register (not that it is natural).
    under: Option<u32>,
}

impl Known {
    fn meet(self, other: Known) -> Known {
        Known {
            below: self.below && other.below,
            above: self.above && other.above,
            natural: self.natural && other.natural,
            one: self.one && other.one,
            length_of: self.length_of.filter(|_| self.length_of == other.length_of),
            under: self.under.filter(|_| self.under == other.under),
        }
    }
}

type State = Vec<Known>;

/// `register` gets a new value: nothing said of it, or through it, holds any longer.
fn define(state: &mut State, register: Register, known: Known) {
    let index = register.0;
    for other in state.iter_mut() {
        other.length_of = other.length_of.filter(|&array| array != index);
        other.under = other.under.filter(|&array| array != index);
    }
    // A value described by the register it replaces (`a = a[0]`) describes nothing.
    let known = Known {
        length_of: known.length_of.filter(|&array| array != index),
        under: known.under.filter(|&array| array != index),
        ..known
    };
    state[index as usize] = known;
}

/// The moves of an edge, which happen at once.
fn moves(state: &State, target: &Target) -> State {
    let mut next = state.clone();
    let sources: Vec<Known> = target.moves.iter().map(|(_, source)| state[source.0 as usize]).collect();
    for (dst, _) in &target.moves {
        define(&mut next, *dst, Known::default());
    }
    let replaced = |array: u32| target.moves.iter().any(|(dst, _)| dst.0 == array);
    for ((dst, _), known) in target.moves.iter().zip(sources) {
        next[dst.0 as usize] = Known {
            length_of: known.length_of.filter(|&array| !replaced(array)),
            under: known.under.filter(|&array| !replaced(array)),
            ..known
        };
    }
    next
}

/// The comparison whose outcome `condition` holds at the branch `pc`, looked for in the branch's own block: `(op,
/// left, right, negated)`. Its operands still hold what it compared.
fn compared(source: &Function, leaders: &[bool], pc: usize, condition: Register) -> Option<(Cmp, Register, Register, bool)> {
    let (mut wanted, mut negated) = (condition, false);
    let mut at = pc;
    while !leaders[at] {
        at -= 1;
        let changed = written(source, at);
        if !changed.contains(&wanted) {
            continue;
        }
        match &source.code[at] {
            I::Move { source, .. } => wanted = *source,
            I::BoolNot { operand, .. } => {
                wanted = *operand;
                negated = !negated;
            }
            I::IntCmp { op, left, right, .. } => {
                let kept = (at..pc).all(|between| {
                    let changed = written(source, between);
                    !changed.contains(left) && !changed.contains(right)
                });
                return kept.then_some((*op, *left, *right, negated));
            }
            _ => return None,
        }
    }
    None
}

/// What the edge of a branch on `l op r` (its outcome `holds`) says.
fn learn(state: &mut State, op: Cmp, left: Register, right: Register, holds: bool) {
    let (less, more) = match (op, holds) {
        (Cmp::Lt, true) | (Cmp::Ge, false) => (left, right),
        (Cmp::Gt, true) | (Cmp::Le, false) => (right, left),
        _ => return,
    };
    let array = state[more.0 as usize].length_of;
    let less = &mut state[less.0 as usize];
    less.below = true;
    if array.is_some() {
        less.under = array;
    }
    state[more.0 as usize].above = true;
}

/// The effect of a straight-line instruction.
fn step(state: &mut State, source: &Function, pc: usize) {
    let of = |state: &State, register: &Register| state[register.0 as usize];
    let (dst, known) = match &source.code[pc] {
        I::Const { dst, value: Constant::Int(text) } => {
            let n = text.parse::<i64>().unwrap_or(crate::word::SMALL_MIN);
            let known = Known {
                below: n < crate::word::SMALL_MAX,
                above: n > crate::word::SMALL_MIN,
                natural: n >= 0,
                one: n == 1,
                ..Known::default()
            };
            (dst.0, known)
        }
        I::Move { dst, source } => (dst.0, of(state, source)),
        // A length is at most 2^32 - 1.
        I::ArrayLen { dst, array } => {
            (dst.0, Known { below: true, above: true, natural: true, length_of: Some(array.0), ..Known::default() })
        }
        I::IntAdd { dst, left, right } => {
            let (l, r) = (of(state, left), of(state, right));
            let natural = l.natural && r.natural;
            (dst.0, Known { natural, above: natural || l.one || r.one, ..Known::default() })
        }
        I::IntSub { dst, right, .. } => (dst.0, Known { below: of(state, right).one, ..Known::default() }),
        _ => {
            for register in written(source, pc) {
                define(state, register, Known::default());
            }
            return;
        }
    };
    define(state, dst, known);
}

/// The facts of `source`, every int register of which holds a small int (a small-int version); `leaders` are the
/// instructions that start a block.
pub(super) fn facts(source: &Function, leaders: &[bool]) -> Facts {
    let count = source.code.len();
    if count == 0 || count > MAX_CODE || source.registers.len() > MAX_REGISTERS {
        return Facts::default();
    }
    let mut entry: Vec<Option<State>> = vec![None; count];
    entry[0] = Some(vec![Known::default(); source.registers.len()]);
    let mut work = vec![0usize];
    while let Some(leader) = work.pop() {
        let Some(mut state) = entry[leader].clone() else { continue };
        let mut arrive = |target: usize, state: State| {
            let merged = match &entry[target] {
                Some(old) => old.iter().zip(&state).map(|(a, b)| a.meet(*b)).collect(),
                None => state,
            };
            if entry[target].as_ref() != Some(&merged) {
                entry[target] = Some(merged);
                work.push(target);
            }
        };
        let mut pc = leader;
        loop {
            match &source.code[pc] {
                I::Jump { target } => {
                    arrive(target.pc as usize, moves(&state, target));
                    break;
                }
                I::Branch { condition, then_target, else_target } => {
                    let compared = compared(source, leaders, pc, *condition);
                    for (target, taken) in [(then_target, true), (else_target, false)] {
                        let mut state = state.clone();
                        if let Some((op, left, right, negated)) = compared {
                            learn(&mut state, op, left, right, taken != negated);
                        }
                        arrive(target.pc as usize, moves(&state, target));
                    }
                    break;
                }
                instruction if instruction.is_terminator() => break,
                _ => step(&mut state, source, pc),
            }
            pc += 1;
            if pc == count {
                break;
            }
            if leaders[pc] {
                arrive(pc, state);
                break;
            }
        }
    }
    let mut facts = Facts { small: vec![false; count], inside: vec![false; count] };
    for (leader, start) in entry.iter_mut().enumerate() {
        let Some(mut state) = start.take() else { continue };
        let mut pc = leader;
        loop {
            let of = |register: &Register| state[register.0 as usize];
            match &source.code[pc] {
                I::IntAdd { left, right, .. } => {
                    facts.small[pc] = (of(left).below && of(right).one) || (of(right).below && of(left).one);
                }
                I::IntSub { left, right, .. } => facts.small[pc] = of(left).above && of(right).one,
                I::ArrayGet { array, index, .. } => {
                    facts.inside[pc] = of(index).natural && of(index).under == Some(array.0);
                }
                _ => {}
            }
            if source.code[pc].is_terminator() {
                break;
            }
            step(&mut state, source, pc);
            pc += 1;
            if pc == count || leaders[pc] {
                break;
            }
        }
    }
    facts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `for 0..a.size() -> i { total = total + a[i]; }`, the counter from r3. Registers: r0 and r1 arrays, r2 an int
    /// parameter, r3 the counter, r4 the total, r5 the length, r6 the test, r7 one, r8 the element.
    const LOOP: &str = r#"sparrow 21
module "facts" "1.0.0"
type t0 int
type t1 bool
type t2 array t0
function f0 "sum" {
    registers [t2, t2, t0, t0, t0, t0, t1, t0, t0]
    params [r0, r1, r2]
    result t0
    0: const r3, int 0
    1: const r4, int 0
    2: const r7, int 1
    3: arr.len r5, r0
    4: int.cmp lt, r6, r3, r5
    5: br r6, @6, @10
    6: arr.get r8, r0, r3
    7: int.add r4, r4, r8
    8: int.add r3, r3, r7
    9: jmp @4
    10: ret r4
}
"#;

    /// The instructions of LOOP, with `changes` made, whose checks go: `(arithmetic, array reads)`.
    fn proven(changes: &[(&str, &str)]) -> (Vec<usize>, Vec<usize>) {
        let mut text = LOOP.to_string();
        for (from, to) in changes {
            assert!(text.contains(from), "{from}");
            text = text.replace(from, to);
        }
        let program = okkama_sparrow::assemble(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        let source = &program.functions[0];
        let facts = facts(source, &super::super::leaders(source));
        let all = |of: &dyn Fn(usize) -> bool| (0..source.code.len()).filter(|&pc| of(pc)).collect();
        (all(&|pc| facts.stays_small(pc)), all(&|pc| facts.stays_inside(pc)))
    }

    #[test]
    fn a_counter_below_a_length_needs_neither_check_and_the_total_keeps_its_own() {
        assert_eq!(proven(&[]), (vec![8], vec![6]));
        // The same test the other way round, and negated.
        assert_eq!(proven(&[("int.cmp lt, r6, r3, r5", "int.cmp gt, r6, r5, r3")]), (vec![8], vec![6]));
        let negated = [("int.cmp lt, r6, r3, r5", "int.cmp ge, r6, r3, r5"), ("br r6, @6, @10", "br r6, @10, @6")];
        assert_eq!(proven(&negated), (vec![8], vec![6]));
    }

    #[test]
    fn what_is_not_proven_stays_checked() {
        // `i <= length`: i + 1 may be anything but i is not inside.
        assert_eq!(proven(&[("int.cmp lt", "int.cmp le")]), (vec![], vec![]));
        assert_eq!(proven(&[("int.cmp lt", "int.cmp ne")]), (vec![], vec![]));
        // The branches the wrong way round.
        assert_eq!(proven(&[("br r6, @6, @10", "br r6, @10, @6")]), (vec![], vec![]));
        // A counter that may start below zero.
        assert_eq!(proven(&[("0: const r3, int 0", "0: const r3, int -1")]), (vec![8], vec![]));
        assert_eq!(proven(&[("0: const r3, int 0", "0: move r3, r2")]), (vec![8], vec![]));
        // Another array than the one measured.
        assert_eq!(proven(&[("arr.get r8, r0, r3", "arr.get r8, r1, r3")]), (vec![8], vec![]));
        // A limit that is no length.
        assert_eq!(proven(&[("arr.len r5, r0", "move r5, r2")]), (vec![8], vec![]));
        // A step that is not one.
        assert_eq!(proven(&[("const r7, int 1", "const r7, int 2")]), (vec![], vec![6]));
        assert_eq!(proven(&[("const r7, int 1", "move r7, r2")]), (vec![], vec![]));
    }

    #[test]
    fn a_changed_register_loses_what_was_known_of_it() {
        // The array, the length or the counter changes between the test and its use.
        let code = |middle: &str| {
            let tail = format!("    6: {middle}\n    7: arr.get r8, r0, r3\n    8: int.add r4, r4, r8\n    9: int.add r3, r3, r7\n    10: jmp @4\n    11: ret r4\n}}\n");
            let start = LOOP.find("    6: arr.get").unwrap();
            vec![(LOOP[start..].to_string(), tail), ("br r6, @6, @10".to_string(), "br r6, @6, @11".to_string())]
        };
        let proven = |middle: &str| {
            let changes = code(middle);
            super::tests::proven(&changes.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>())
        };
        assert_eq!(proven("move r2, r3"), (vec![9], vec![7]), "an unrelated register");
        assert_eq!(proven("move r0, r1"), (vec![9], vec![]), "the array");
        assert_eq!(proven("move r3, r2"), (vec![], vec![]), "the counter");
        assert_eq!(proven("int.add r3, r3, r7").1, Vec::<usize>::new(), "the counter one further");
    }

    #[test]
    fn the_moves_of_an_edge_happen_at_once() {
        // The two arrays swap at the back edge: the length is the other one's from then on.
        assert_eq!(proven(&[("9: jmp @4", "9: jmp @4(r0 <- r1, r1 <- r0)")]), (vec![8], vec![]));
        // The counter goes through another register.
        assert_eq!(proven(&[("int.add r3, r3, r7", "int.add r2, r3, r7"), ("9: jmp @4", "9: jmp @4(r3 <- r2)")]), (vec![8], vec![6]));
    }
}
