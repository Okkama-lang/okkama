//! Variant patterns (#288): usefulness after Maranget, "Warnings for pattern
//! matching" (JFP 2007) — exhaustiveness with witnesses and redundancy — and
//! the decision tree a variant `match` lowers through (Maranget, "Compiling
//! pattern matching to good decision trees", 2008).
//!
//! Both run in analysis under one [`Budget`]: a match too large to check is a
//! semantic error (`Match is too complex to check; …`), never a crash, and
//! lowering only follows the tree it is given.
//!
//! The algorithms see a pattern as a case with one pattern per payload field
//! or a wildcard; what a column's type allows comes from a [`Signature`], so
//! the unit tests below run them over a toy type system.

use crate::source::Span;

/// A pattern as the algorithms see it.
#[derive(Clone, Debug, PartialEq)]
pub enum Pattern {
    /// `_`, a binding, or a pattern already reported as invalid.
    Wild,
    /// A case of the column's enum, one pattern per payload field.
    Case {
        case: usize,
        fields: Vec<Pattern>,
        span: Span,
    },
}

impl Pattern {
    /// Does the pattern test anything below its own case?
    pub fn nested(&self) -> bool {
        match self {
            Pattern::Wild => false,
            Pattern::Case { fields, .. } => fields.iter().any(|field| matches!(field, Pattern::Case { .. })),
        }
    }
}

/// What the algorithms ask of a column's type.
pub trait Signature {
    type Ty: Clone;
    /// How many cases `ty` has; `None` for a type patterns do not take apart.
    fn cases(&self, ty: &Self::Ty) -> Option<usize>;
    /// The payload field types of `case` of `ty`.
    fn fields(&self, ty: &Self::Ty, case: usize) -> Vec<Self::Ty>;
}

/// The budget ran out: the match is reported, not checked.
#[derive(Debug, PartialEq, Eq)]
pub struct TooComplex;

/// Steps of the usefulness walk and nodes of the decision tree one match may
/// take. Ordinary matches need a few dozen of each.
#[derive(Debug)]
pub struct Budget {
    steps: usize,
    nodes: usize,
}

impl Budget {
    pub const STEPS: usize = 200_000;
    pub const NODES: usize = 20_000;

    pub fn new() -> Self {
        Self::with(Self::STEPS, Self::NODES)
    }

    pub fn with(steps: usize, nodes: usize) -> Self {
        Budget { steps, nodes }
    }

    fn step(&mut self) -> Result<(), TooComplex> {
        self.steps = self.steps.checked_sub(1).ok_or(TooComplex)?;
        Ok(())
    }

    fn node(&mut self) -> Result<(), TooComplex> {
        self.nodes = self.nodes.checked_sub(1).ok_or(TooComplex)?;
        Ok(())
    }
}

impl Default for Budget {
    fn default() -> Self {
        Self::new()
    }
}

/// At most this many witnesses are collected; a message names them and
/// marks that more exist.
pub const WITNESSES: usize = 5;

/// What the usefulness walk finds in a match's rows (one pattern per row).
#[derive(Debug, PartialEq)]
pub struct Report {
    /// Rows no value reaches: every value they match an earlier row matches.
    pub redundant: Vec<usize>,
    /// Values no row matches, as patterns (at most [`WITNESSES`] + 1).
    pub missing: Vec<Pattern>,
    /// The rows without a reported pattern cover every value on their own.
    pub covered: bool,
}

static WILD: Pattern = Pattern::Wild;

type Row<'p> = Vec<&'p Pattern>;

/// The distinct cases in the first column, in order of first appearance.
fn heads(rows: &[Row]) -> Vec<usize> {
    let mut heads = Vec::new();
    for row in rows {
        if let Pattern::Case { case, .. } = row[0]
            && !heads.contains(case)
        {
            heads.push(*case);
        }
    }
    heads
}

/// The rows a value of `case` in the first column can still match, with that
/// column replaced by the case's fields.
fn specialize<'p>(rows: &[Row<'p>], case: usize, arity: usize) -> Vec<Row<'p>> {
    rows.iter()
        .filter_map(|row| {
            let mut out: Row<'p> = match row[0] {
                Pattern::Wild => vec![&WILD; arity],
                Pattern::Case { case: head, fields, .. } if *head == case => fields.iter().collect(),
                Pattern::Case { .. } => return None,
            };
            out.extend_from_slice(&row[1..]);
            Some(out)
        })
        .collect()
}

/// The rows a value of a case missing from the first column can match.
fn default<'p>(rows: &[Row<'p>]) -> Vec<Row<'p>> {
    rows.iter().filter(|row| matches!(row[0], Pattern::Wild)).map(|row| row[1..].to_vec()).collect()
}

/// Is there a value `q` matches that no row of `rows` does?
fn useful<S: Signature>(
    sig: &S,
    rows: &[Row],
    tys: &[S::Ty],
    q: &[&Pattern],
    budget: &mut Budget,
) -> Result<bool, TooComplex> {
    budget.step()?;
    let Some((ty, rest)) = tys.split_first() else {
        return Ok(rows.is_empty());
    };
    let column = |case: usize, fields: Row, budget: &mut Budget| {
        let mut types = sig.fields(ty, case);
        let arity = types.len();
        types.extend_from_slice(rest);
        let mut next = fields;
        next.extend_from_slice(&q[1..]);
        useful(sig, &specialize(rows, case, arity), &types, &next, budget)
    };
    match q[0] {
        Pattern::Case { case, fields, .. } => column(*case, fields.iter().collect(), budget),
        Pattern::Wild => {
            let heads = heads(rows);
            match sig.cases(ty) {
                Some(count) if heads.len() == count => {
                    for case in 0..count {
                        let arity = sig.fields(ty, case).len();
                        if column(case, vec![&WILD; arity], budget)? {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                }
                _ => useful(sig, &default(rows), rest, &q[1..], budget),
            }
        }
    }
}

/// The values no row of `rows` matches, as rows of patterns, in declaration
/// order of the cases. A case no row names stands for itself (`Maybe.none`);
/// a column that names no case at all gives `_`.
fn missing<S: Signature>(
    sig: &S,
    rows: &[Row],
    tys: &[S::Ty],
    budget: &mut Budget,
) -> Result<Vec<Vec<Pattern>>, TooComplex> {
    budget.step()?;
    let Some((ty, rest)) = tys.split_first() else {
        return Ok(if rows.is_empty() { vec![Vec::new()] } else { Vec::new() });
    };
    let heads = heads(rows);
    let prefix = |first: Pattern, tails: &[Vec<Pattern>], out: &mut Vec<Vec<Pattern>>| {
        for tail in tails {
            if out.len() > WITNESSES {
                return;
            }
            let mut row = vec![first.clone()];
            row.extend_from_slice(tail);
            out.push(row);
        }
    };
    let mut out = Vec::new();
    let Some(count) = sig.cases(ty).filter(|_| !heads.is_empty()) else {
        let tails = missing(sig, &default(rows), rest, budget)?;
        prefix(Pattern::Wild, &tails, &mut out);
        return Ok(out);
    };
    let tails = if heads.len() == count { Vec::new() } else { missing(sig, &default(rows), rest, budget)? };
    for case in 0..count {
        if out.len() > WITNESSES {
            break;
        }
        let mut types = sig.fields(ty, case);
        let arity = types.len();
        if !heads.contains(&case) {
            let first = Pattern::Case { case, fields: vec![Pattern::Wild; arity], span: Span::empty(0) };
            prefix(first, &tails, &mut out);
            continue;
        }
        types.extend_from_slice(rest);
        for witness in missing(sig, &specialize(rows, case, arity), &types, budget)? {
            let first = Pattern::Case { case, fields: witness[..arity].to_vec(), span: Span::empty(0) };
            prefix(first, &[witness[arity..].to_vec()], &mut out);
        }
    }
    Ok(out)
}

/// Exhaustiveness and redundancy of a one-column match over `ty`.
///
/// A row holding a pattern already reported (`reported[i]`, its bad part a
/// wildcard) counts toward exhaustiveness, so it adds no `missing`, but it
/// covers nothing for redundancy or `covered`, so it hides no later row and
/// makes no `else` look unreachable.
pub fn check<S: Signature>(
    sig: &S,
    ty: &S::Ty,
    rows: &[Pattern],
    reported: &[bool],
    budget: &mut Budget,
) -> Result<Report, TooComplex> {
    let tys = [ty.clone()];
    let mut redundant = Vec::new();
    let mut clean: Vec<Row> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if reported[index] {
            continue;
        }
        if !useful(sig, &clean, &tys, &[row], budget)? {
            redundant.push(index);
        }
        clean.push(vec![row]);
    }
    let covered = !useful(sig, &clean, &tys, &[&WILD], budget)?;
    let all: Vec<Row> = rows.iter().map(|row| vec![row]).collect();
    let missing = missing(sig, &all, &tys, budget)?.into_iter().map(|mut row| row.remove(0)).collect();
    Ok(Report { redundant, missing, covered })
}

/// A node of the decision tree.
#[derive(Clone, Debug, PartialEq)]
pub enum Decision {
    /// Row `0` matched: its arm runs.
    Leaf(usize),
    /// No row matched: the `else` branch runs.
    Fail,
    /// Test the case of `occurrence`. Branches are tried in order; the last
    /// one is taken untested when there is no `default` (the cases are
    /// complete), and `default` takes every case no branch names.
    Switch {
        occurrence: usize,
        branches: Vec<Branch>,
        default: Option<Box<Decision>>,
    },
}

/// One case of a [`Decision::Switch`].
#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub case: usize,
    /// The pattern that first names this case here.
    pub span: Span,
    /// The first row naming this case here (its arm gives the branch's span).
    pub row: usize,
    pub then: Decision,
}

/// A value a pattern tests: the subject (`parent: None`) or payload field
/// `field` of case `case` of another occurrence.
#[derive(Clone, Debug, PartialEq)]
pub struct Occurrence<T> {
    pub parent: Option<(usize, usize, usize)>,
    pub ty: T,
}

/// The decision tree of a match and the values it tests; occurrence `0` is
/// the subject.
#[derive(Clone, Debug, PartialEq)]
pub struct Tree<T> {
    pub decision: Decision,
    pub occurrences: Vec<Occurrence<T>>,
}

impl<T> Tree<T> {
    /// How many leaves lead to each row (the `else` is `Fail`, counted last).
    pub fn leaves(&self, rows: usize) -> Vec<usize> {
        fn walk(decision: &Decision, counts: &mut [usize]) {
            match decision {
                Decision::Leaf(row) => counts[*row] += 1,
                Decision::Fail => *counts.last_mut().expect("a slot for the else") += 1,
                Decision::Switch { branches, default, .. } => {
                    for branch in branches {
                        walk(&branch.then, counts);
                    }
                    if let Some(default) = default {
                        walk(default, counts);
                    }
                }
            }
        }
        let mut counts = vec![0; rows + 1];
        walk(&self.decision, &mut counts);
        counts
    }
}

/// Tests a row still makes: occurrence and its (non-wildcard) pattern, left to
/// right.
type Tests<'p> = Vec<(usize, &'p Pattern)>;

struct Builder<'s, S: Signature> {
    sig: &'s S,
    occurrences: Vec<Occurrence<S::Ty>>,
    budget: &'s mut Budget,
}

impl<S: Signature> Builder<'_, S> {
    fn occurrence(&mut self, parent: usize, case: usize, field: usize, ty: S::Ty) -> usize {
        let key = Some((parent, case, field));
        if let Some(found) = self.occurrences.iter().position(|occurrence| occurrence.parent == key) {
            return found;
        }
        self.occurrences.push(Occurrence { parent: key, ty });
        self.occurrences.len() - 1
    }

    /// Rows in source order; the first whose tests all hold wins. The column
    /// tested is the first test of the first row, so an occurrence is tested
    /// once on any path and a payload is read only under the case it belongs to.
    fn compile(&mut self, rows: Vec<(Tests, usize)>) -> Result<Decision, TooComplex> {
        self.budget.node()?;
        let Some((first, row)) = rows.first() else {
            return Ok(Decision::Fail);
        };
        let Some(&(occurrence, _)) = first.first() else {
            return Ok(Decision::Leaf(*row));
        };
        let mut heads: Vec<(usize, Span, usize)> = Vec::new();
        for (tests, row) in &rows {
            if let Some((_, Pattern::Case { case, span, .. })) = tests.iter().find(|(at, _)| *at == occurrence)
                && !heads.iter().any(|(seen, _, _)| seen == case)
            {
                heads.push((*case, *span, *row));
            }
        }
        let ty = self.occurrences[occurrence].ty.clone();
        let complete = self.sig.cases(&ty).is_some_and(|count| heads.len() == count);
        let mut branches = Vec::new();
        for (case, span, row) in heads {
            let types = self.sig.fields(&ty, case);
            let mut taken = Vec::new();
            for (tests, row) in &rows {
                match tests.iter().position(|(at, _)| *at == occurrence) {
                    None => taken.push((tests.clone(), *row)),
                    Some(at) => {
                        let Pattern::Case { case: head, fields, .. } = tests[at].1 else {
                            unreachable!("tests hold cases only")
                        };
                        if *head != case {
                            continue;
                        }
                        let mut next = tests[..at].to_vec();
                        for (field, pattern) in fields.iter().enumerate() {
                            if matches!(pattern, Pattern::Case { .. }) {
                                next.push((self.occurrence(occurrence, case, field, types[field].clone()), pattern));
                            }
                        }
                        next.extend_from_slice(&tests[at + 1..]);
                        taken.push((next, *row));
                    }
                }
            }
            let then = self.compile(taken)?;
            branches.push(Branch { case, span, row, then });
        }
        let default = if complete {
            None
        } else {
            let rest = rows.iter().filter(|(tests, _)| tests.iter().all(|(at, _)| *at != occurrence)).cloned().collect();
            Some(Box::new(self.compile(rest)?))
        };
        Ok(Decision::Switch { occurrence, branches, default })
    }
}

/// The decision tree of a one-column match over `ty`; row `i` is `rows[i]`.
pub fn decide<S: Signature>(sig: &S, ty: &S::Ty, rows: &[Pattern], budget: &mut Budget) -> Result<Tree<S::Ty>, TooComplex> {
    let mut builder = Builder {
        sig,
        occurrences: vec![Occurrence { parent: None, ty: ty.clone() }],
        budget,
    };
    let rows = rows
        .iter()
        .enumerate()
        .map(|(index, pattern)| {
            let tests = match pattern {
                Pattern::Wild => Vec::new(),
                Pattern::Case { .. } => vec![(0, pattern)],
            };
            (tests, index)
        })
        .collect();
    let decision = builder.compile(rows)?;
    Ok(Tree { decision, occurrences: builder.occurrences })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A toy type system: `Bool = (no, yes)`, `Opt<T> = (none, some(T))`,
    /// `Pair<A, B> = (both(A, B))`, `List = (nil, cons(Bool, List))` and an
    /// opaque `Int`.
    #[derive(Clone, Debug, PartialEq)]
    enum T {
        Int,
        Bool,
        Opt(Box<T>),
        Pair(Box<T>, Box<T>),
        List,
    }

    struct Toy;

    impl Signature for Toy {
        type Ty = T;
        fn cases(&self, ty: &T) -> Option<usize> {
            match ty {
                T::Int => None,
                T::Bool | T::Opt(_) | T::List => Some(2),
                T::Pair(..) => Some(1),
            }
        }
        fn fields(&self, ty: &T, case: usize) -> Vec<T> {
            match (ty, case) {
                (T::Opt(inner), 1) => vec![(**inner).clone()],
                (T::Pair(a, b), 0) => vec![(**a).clone(), (**b).clone()],
                (T::List, 1) => vec![T::Bool, T::List],
                _ => Vec::new(),
            }
        }
    }

    fn w() -> Pattern {
        Pattern::Wild
    }
    fn c(case: usize, fields: Vec<Pattern>) -> Pattern {
        Pattern::Case { case, fields, span: Span::empty(0) }
    }
    fn no() -> Pattern {
        c(0, vec![])
    }
    fn yes() -> Pattern {
        c(1, vec![])
    }
    fn none() -> Pattern {
        c(0, vec![])
    }
    fn some(p: Pattern) -> Pattern {
        c(1, vec![p])
    }
    fn both(a: Pattern, b: Pattern) -> Pattern {
        c(0, vec![a, b])
    }
    fn nil() -> Pattern {
        c(0, vec![])
    }
    fn cons(a: Pattern, b: Pattern) -> Pattern {
        c(1, vec![a, b])
    }
    fn opt(t: T) -> T {
        T::Opt(Box::new(t))
    }
    fn pair(a: T, b: T) -> T {
        T::Pair(Box::new(a), Box::new(b))
    }

    fn report(ty: &T, rows: &[Pattern]) -> Report {
        check(&Toy, ty, rows, &vec![false; rows.len()], &mut Budget::new()).expect("within budget")
    }

    #[test]
    fn a_flat_match_over_every_case_is_exhaustive() {
        let ty = opt(T::Int);
        assert_eq!(report(&ty, &[none(), some(w())]), Report { redundant: vec![], missing: vec![], covered: true });
        assert_eq!(report(&ty, &[some(w())]).missing, vec![none()]);
    }

    /// The design's example: `Pair.both(Maybe.some(x), y)` alone misses
    /// `Pair.both(Maybe.none, _)`.
    #[test]
    fn a_nested_gap_is_named_by_its_witness() {
        let ty = pair(opt(T::Int), T::Int);
        assert_eq!(report(&ty, &[both(some(w()), w())]).missing, vec![both(none(), w())]);
        let ty = pair(opt(T::Bool), opt(T::Bool));
        let found = report(&ty, &[both(some(yes()), w()), both(w(), none())]).missing;
        assert_eq!(found, vec![both(none(), some(w())), both(some(no()), some(w()))]);
        assert!(report(&ty, &[both(some(yes()), w()), both(w(), none()), both(w(), some(w()))]).missing.is_empty());
    }

    #[test]
    fn a_row_covered_by_earlier_rows_together_is_redundant() {
        let ty = opt(T::Bool);
        // Two rows together cover `some(_)`; neither alone does.
        assert_eq!(report(&ty, &[some(yes()), some(no()), some(w()), none()]).redundant, vec![2]);
        // A more specific row after a general one, and a plain duplicate.
        assert_eq!(report(&ty, &[some(w()), some(yes()), none(), none()]).redundant, vec![1, 3]);
        // A general row after a specific one is still useful.
        assert_eq!(report(&ty, &[some(yes()), some(w()), none()]).redundant, Vec::<usize>::new());
    }

    #[test]
    fn a_recursive_type_is_checked_to_the_depth_its_patterns_reach() {
        let rows = [nil(), cons(yes(), w()), cons(no(), nil()), cons(no(), cons(w(), w()))];
        assert_eq!(report(&T::List, &rows), Report { redundant: vec![], missing: vec![], covered: true });
        let found = report(&T::List, &rows[..3]).missing;
        assert_eq!(found, vec![cons(no(), cons(w(), w()))]);
    }

    #[test]
    fn a_match_past_the_budget_is_too_complex() {
        let ty = pair(opt(T::Bool), opt(T::Bool));
        let rows = [both(some(yes()), w()), both(w(), none())];
        assert_eq!(check(&Toy, &ty, &rows, &[false; 2], &mut Budget::with(3, 100)), Err(TooComplex));
        assert_eq!(decide(&Toy, &ty, &rows, &mut Budget::with(100, 2)).map(|_| ()), Err(TooComplex));
        assert!(check(&Toy, &ty, &rows, &[false; 2], &mut Budget::with(1000, 100)).is_ok());
    }

    /// A reported row closes no gap for `else` and hides no later row, but
    /// is not reported missing either.
    #[test]
    fn a_reported_row_neither_covers_nor_leaves_a_gap() {
        let ty = opt(T::Bool);
        let rows = [some(w()), some(yes()), none()];
        let found = check(&Toy, &ty, &rows, &[true, false, false], &mut Budget::new()).unwrap();
        assert_eq!(found, Report { redundant: vec![], missing: vec![], covered: false });
        let found = check(&Toy, &ty, &rows, &[false; 3], &mut Budget::new()).unwrap();
        assert_eq!(found, Report { redundant: vec![1], missing: vec![], covered: true });
    }

    // ----- decision trees -----

    /// A value of the toy types.
    #[derive(Clone, Debug)]
    struct V(usize, Vec<V>);

    fn values(ty: &T, depth: usize) -> Vec<V> {
        let Some(count) = Toy.cases(ty) else {
            return vec![V(0, vec![])];
        };
        let mut out = Vec::new();
        for case in 0..count {
            let fields = Toy.fields(ty, case);
            if depth == 0 && !fields.is_empty() {
                continue;
            }
            let mut combos = vec![Vec::new()];
            for field in &fields {
                let mut next = Vec::new();
                for combo in &combos {
                    for value in values(field, depth.saturating_sub(1)) {
                        let mut combo: Vec<V> = combo.clone();
                        combo.push(value);
                        next.push(combo);
                    }
                }
                combos = next;
            }
            out.extend(combos.into_iter().map(|fields| V(case, fields)));
        }
        out
    }

    fn matches(pattern: &Pattern, value: &V) -> bool {
        match pattern {
            Pattern::Wild => true,
            Pattern::Case { case, fields, .. } => {
                *case == value.0 && fields.iter().zip(&value.1).all(|(p, v)| matches(p, v))
            }
        }
    }

    /// Runs the tree on `value`: the row it picks and the occurrences it
    /// tested, each at most once and only under its parent's proven case.
    fn run(tree: &Tree<T>, value: &V) -> Option<usize> {
        let mut known: Vec<Option<V>> = vec![None; tree.occurrences.len()];
        known[0] = Some(value.clone());
        let mut tested = vec![false; tree.occurrences.len()];
        let mut node = &tree.decision;
        loop {
            match node {
                Decision::Leaf(row) => return Some(*row),
                Decision::Fail => return None,
                Decision::Switch { occurrence, branches, default } => {
                    assert!(!tested[*occurrence], "occurrence {occurrence} tested twice on one path");
                    tested[*occurrence] = true;
                    if known[*occurrence].is_none() {
                        let (parent, case, field) = tree.occurrences[*occurrence].parent.expect("a payload");
                        let parent_value = known[parent].clone().expect("the parent was read first");
                        assert_eq!(parent_value.0, case, "a payload read under another case");
                        known[*occurrence] = Some(parent_value.1[field].clone());
                    }
                    let tag = known[*occurrence].as_ref().expect("read").0;
                    let last = branches.len() - 1;
                    node = match branches.iter().enumerate().find(|(index, branch)| {
                        branch.case == tag || (default.is_none() && *index == last)
                    }) {
                        Some((_, branch)) => {
                            assert_eq!(branch.case, tag, "the untested last branch took another case");
                            &branch.then
                        }
                        None => default.as_deref().expect("a default for unnamed cases"),
                    };
                }
            }
        }
    }

    fn agrees(ty: &T, rows: &[Pattern], depth: usize) {
        let tree = decide(&Toy, ty, rows, &mut Budget::new()).expect("within budget");
        for value in values(ty, depth) {
            let expected = rows.iter().position(|row| matches(row, &value));
            assert_eq!(run(&tree, &value), expected, "{value:?} with {rows:?}");
        }
    }

    #[test]
    fn a_flat_tree_tests_cases_in_row_order_and_skips_the_last_test() {
        let tree = decide(&Toy, &opt(T::Int), &[some(w()), none()], &mut Budget::new()).unwrap();
        let Decision::Switch { occurrence: 0, branches, default: None } = &tree.decision else {
            panic!("{tree:?}")
        };
        let cases: Vec<_> = branches.iter().map(|branch| (branch.case, branch.row, branch.then.clone())).collect();
        assert_eq!(cases, vec![(1, 0, Decision::Leaf(0)), (0, 1, Decision::Leaf(1))]);
        assert_eq!(tree.occurrences.len(), 1, "a flat tree reads no payload");
        // Not complete: the rest goes to the else.
        let tree = decide(&Toy, &opt(T::Int), &[some(w())], &mut Budget::new()).unwrap();
        let Decision::Switch { default: Some(default), .. } = &tree.decision else { panic!("{tree:?}") };
        assert_eq!(**default, Decision::Fail);
    }

    #[test]
    fn a_tree_picks_the_first_matching_row_for_every_value() {
        let ty = pair(opt(T::Bool), opt(T::Bool));
        agrees(&ty, &[both(some(yes()), w()), both(w(), none()), both(none(), w()), both(w(), w())], 3);
        agrees(&ty, &[both(w(), some(no())), both(some(w()), w())], 3);
        let rows = [cons(no(), cons(yes(), nil())), cons(w(), nil()), nil(), cons(yes(), w())];
        agrees(&T::List, &rows, 4);
        let ty = opt(opt(opt(T::Bool)));
        agrees(&ty, &[some(some(some(yes()))), some(none()), some(some(w())), w()], 4);
    }

    #[test]
    fn leaves_count_rows_reached_from_several_paths() {
        let ty = pair(opt(T::Bool), opt(T::Bool));
        let rows = [both(some(yes()), w()), both(w(), none()), both(w(), w())];
        let tree = decide(&Toy, &ty, &rows, &mut Budget::new()).unwrap();
        let leaves = tree.leaves(rows.len());
        assert_eq!(leaves[0], 1);
        assert!(leaves[1] >= 2 && leaves[2] >= 2, "{leaves:?}");
        assert_eq!(leaves[3], 0, "exhaustive: no path to the else");
    }
}
