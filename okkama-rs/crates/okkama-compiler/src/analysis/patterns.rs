//! Variant patterns (#288): usefulness after Maranget, "Warnings for pattern
//! matching" (JFP 2007) — exhaustiveness with witnesses and redundancy — and
//! the decision tree a variant `match` lowers through (Maranget, "Compiling
//! pattern matching to good decision trees", 2008).
//!
//! Both run in analysis under one [`Budget`]: a match too large to check is a
//! semantic error (`Match is too complex to check; …`), never a crash, and
//! lowering only follows the tree it is given.
//!
//! The algorithms see a pattern as a case with one pattern per payload field,
//! a literal, or a wildcard; what a column's type allows comes from a
//! [`Signature`], so the unit tests below run them over a toy type system.
//!
//! #1241: a column whose type has no finite set of cases (int, string, char)
//! takes literals; only a wildcard covers it, and its witness is `_`. A bool or
//! a payload-free enum is a column of cases without fields. #1242: a guarded
//! row may fail after its patterns matched, so it covers nothing; the tree
//! tries its guard and goes on with the rows after it ([`Decision::Guard`]).

use crate::analysis::thir::Constant;
use crate::source::Span;
use okkama_runtime_core::IntValue;
use okkama_runtime_core::integer;
use std::cmp::Ordering;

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
    /// A literal of a column without a finite set of cases: the one value
    /// equal to it by the scalar `==` (#1241).
    Lit { value: Constant, span: Span },
    /// The values from `lo` to `hi`, both included, of an int, char (by code point) or byte column (#1603); a
    /// missing bound is open on that side.
    Range { lo: Bound, hi: Bound, span: Span },
}

/// Length constructors for structural arrays (#1601). Cases below `limit` are exact lengths;
/// the final case represents every longer array, whose tested prefix/suffix positions no longer overlap.
/// The caller chooses a limit above twice the greatest fixed width in the match.
pub fn array_constructors(fields: Vec<Vec<Pattern>>, rest: Option<usize>, limit: usize, span: Span) -> Result<Vec<Pattern>, TooComplex> {
    let fixed = fields.len();
    let lengths = if rest.is_some() { (fixed..=limit).collect::<Vec<_>>() } else { vec![fixed] };
    let mut out = Vec::new();
    for length in lengths {
        let mut combinations = vec![Vec::new()];
        for choices in &fields {
            let mut next = Vec::new();
            for prefix in combinations {
                for field in choices {
                    if next.len() >= 4096 { return Err(TooComplex); }
                    let mut row = prefix.clone(); row.push(field.clone()); next.push(row);
                }
            }
            combinations = next;
        }
        for mut fields in combinations {
            if let Some(at) = rest {
                fields.splice(at..at, std::iter::repeat_n(Pattern::Wild, length - fixed));
            }
            if out.len() >= 4096 { return Err(TooComplex); }
            out.push(Pattern::Case { case: length, fields, span });
        }
    }
    Ok(out)
}

/// A bound of an interval; `None` is open on its side.
pub type Bound = Option<IntValue>;

/// The values of a column patterns test by interval (#1603): any int, a byte, or a char's Unicode scalar value,
/// which leaves out the surrogates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Domain {
    Int,
    Byte,
    Char,
}

impl Domain {
    fn pieces(self) -> Vec<(Bound, Bound)> {
        let int = |value: i64| Some(IntValue::from_i64(value));
        match self {
            Domain::Int => vec![(None, None)],
            Domain::Byte => vec![(int(0), int(255))],
            Domain::Char => vec![(int(0), int(0xD7FF)), (int(0xE000), int(0x10FFFF))],
        }
    }
}

/// The number a literal of an int, a char or a byte stands for in its domain.
pub fn point(value: &Constant) -> Option<IntValue> {
    match value {
        Constant::Int(text) => IntValue::parse(text),
        Constant::Char(ch) => Some(IntValue::from_i64(i64::from(u32::from(*ch)))),
        Constant::Byte(byte) => Some(IntValue::from_i64(i64::from(*byte))),
        _ => None,
    }
}

fn less(left: &IntValue, right: &IntValue) -> bool {
    integer::compare(left, right) == Ordering::Less
}

fn next(value: &IntValue) -> IntValue {
    integer::add(value, &IntValue::from_i64(1))
}

fn before(value: &IntValue) -> IntValue {
    integer::subtract(value, &IntValue::from_i64(1))
}

/// The interval a pattern tests in a domain column: a range, or a literal as one value.
fn interval(pattern: &Pattern) -> Option<(Bound, Bound)> {
    match pattern {
        Pattern::Range { lo, hi, .. } => Some((lo.clone(), hi.clone())),
        Pattern::Lit { value, .. } => point(value).map(|value| (Some(value.clone()), Some(value))),
        _ => None,
    }
}

/// Does `outer` hold every value of `inner`?
fn holds(outer: &(Bound, Bound), inner: &(Bound, Bound)) -> bool {
    let low = match (&outer.0, &inner.0) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(outer), Some(inner)) => !less(inner, outer),
    };
    let high = match (&outer.1, &inner.1) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(outer), Some(inner)) => !less(outer, inner),
    };
    low && high
}

/// The domain cut at every bound of `heads` into pieces each head holds whole or not at all, in order. Bounds are
/// compared, never enumerated: the pieces are at most twice the heads plus the domain's own.
pub fn segments(domain: Domain, heads: &[(Bound, Bound)]) -> Vec<(Bound, Bound)> {
    let mut cuts: Vec<IntValue> =
        heads.iter().flat_map(|(lo, hi)| lo.iter().cloned().chain(hi.iter().map(next))).collect();
    cuts.sort_by(integer::compare);
    cuts.dedup();
    let mut out = Vec::new();
    for (low, high) in domain.pieces() {
        let mut start = low;
        for cut in &cuts {
            let after = start.as_ref().is_none_or(|start| less(start, cut));
            let within = high.as_ref().is_none_or(|high| !less(high, cut));
            if after && within {
                out.push((start.clone(), Some(before(cut))));
                start = Some(cut.clone());
            }
        }
        out.push((start, high));
    }
    out
}

/// Does no value of `domain` lie between `lo` and `hi`, both included (#1603)? An empty or reversed interval.
pub fn empty_in(domain: Domain, lo: &Bound, hi: &Bound) -> bool {
    !domain.pieces().iter().any(|(low, high)| {
        let below = match (low, hi) {
            (Some(low), Some(hi)) => !less(hi, low),
            _ => true,
        };
        let above = match (lo, high) {
            (Some(lo), Some(high)) => !less(high, lo),
            _ => true,
        };
        below && above && match (lo, hi) {
            (Some(lo), Some(hi)) => !less(hi, lo),
            _ => true,
        }
    })
}

/// Do two patterns of a domain column share a value (#1603)? A wildcard shares every value; cases are not intervals.
pub fn overlap(left: &Pattern, right: &Pattern) -> bool {
    if matches!(left, Pattern::Wild) || matches!(right, Pattern::Wild) {
        return true;
    }
    let (Some((a_lo, a_hi)), Some((b_lo, b_hi))) = (interval(left), interval(right)) else {
        return false;
    };
    let below = |lo: &Bound, hi: &Bound| match (lo, hi) {
        (Some(lo), Some(hi)) => !less(hi, lo),
        _ => true,
    };
    below(&a_lo, &b_hi) && below(&b_lo, &a_hi)
}

/// Does every piece lie in one of `heads`?
fn covers(pieces: &[(Bound, Bound)], heads: &[(Bound, Bound)]) -> bool {
    pieces.iter().all(|piece| heads.iter().any(|head| holds(head, piece)))
}

impl Pattern {
    /// Does the pattern test anything below its own case?
    pub fn nested(&self) -> bool {
        match self {
            Pattern::Wild | Pattern::Lit { .. } | Pattern::Range { .. } => false,
            Pattern::Case { fields, .. } => fields.iter().any(|field| !matches!(field, Pattern::Wild)),
        }
    }

    /// Does the pattern test an interval anywhere (#1603)?
    pub fn ranged(&self) -> bool {
        match self {
            Pattern::Range { .. } => true,
            Pattern::Case { fields, .. } => fields.iter().any(Pattern::ranged),
            Pattern::Wild | Pattern::Lit { .. } => false,
        }
    }
}

/// What a branch of a [`Decision::Switch`] tests for.
#[derive(Clone, Debug, PartialEq)]
pub enum Head {
    /// A case of the column's type (a variant's tag, a bool, an enum case).
    Case(usize),
    /// A literal, compared with `==`.
    Lit(Constant),
    /// The values from the first bound to the second, both included (#1603).
    Range(Bound, Bound),
}

/// What the algorithms ask of a column's type.
pub trait Signature {
    type Ty: Clone;
    /// How many cases `ty` has; `None` for a type patterns do not take apart.
    fn cases(&self, ty: &Self::Ty) -> Option<usize>;
    /// The payload field types of `case` of `ty`.
    fn fields(&self, ty: &Self::Ty, case: usize) -> Vec<Self::Ty>;
    /// The values of `ty` when patterns may test it by interval (#1603).
    fn domain(&self, _ty: &Self::Ty) -> Option<Domain> {
        None
    }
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
    /// All the rows together cover every value.
    pub exhaustive: bool,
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
                Pattern::Case { .. } | Pattern::Lit { .. } | Pattern::Range { .. } => return None,
            };
            out.extend_from_slice(&row[1..]);
            Some(out)
        })
        .collect()
}

/// The rows the literal `value` in the first column can still match, without
/// that column.
fn specialize_lit<'p>(rows: &[Row<'p>], value: &Constant) -> Vec<Row<'p>> {
    rows.iter()
        .filter(|row| match row[0] {
            Pattern::Wild => true,
            Pattern::Lit { value: seen, .. } => seen == value,
            Pattern::Case { .. } | Pattern::Range { .. } => false,
        })
        .map(|row| row[1..].to_vec())
        .collect()
}

/// The intervals the first column tests.
fn intervals_of(rows: &[Row]) -> Vec<(Bound, Bound)> {
    rows.iter().filter_map(|row| interval(row[0])).collect()
}

/// Does the first column test an interval (#1603)?
fn ranged(rows: &[Row]) -> bool {
    rows.iter().any(|row| matches!(row[0], Pattern::Range { .. }))
}

/// The rows a value of `piece` in the first column can still match, without that column; `piece` lies whole in or
/// out of every interval of the column.
fn specialize_piece<'p>(rows: &[Row<'p>], piece: &(Bound, Bound)) -> Vec<Row<'p>> {
    rows.iter()
        .filter(|row| match row[0] {
            Pattern::Wild => true,
            pattern => interval(pattern).is_some_and(|head| holds(&head, piece)),
        })
        .map(|row| row[1..].to_vec())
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
    // A row of wildcards matches every value. Without this cut, arms that
    // each test a pair of adjacent fields of a wide case cost 2^n steps.
    if rows.iter().any(|row| row.iter().all(|pattern| matches!(pattern, Pattern::Wild))) {
        return Ok(false);
    }
    let column = |case: usize, fields: Row, budget: &mut Budget| {
        let mut types = sig.fields(ty, case);
        let arity = types.len();
        types.extend_from_slice(rest);
        let mut next = fields;
        next.extend_from_slice(&q[1..]);
        useful(sig, &specialize(rows, case, arity), &types, &next, budget)
    };
    // #1603: a column tested by interval is split into pieces no interval cuts.
    if let Some(domain) = sig.domain(ty)
        && (matches!(q[0], Pattern::Range { .. }) || ranged(rows))
    {
        let heads = intervals_of(rows);
        let target = interval(q[0]);
        let mut cuts = heads.clone();
        cuts.extend(target.clone());
        let pieces = segments(domain, &cuts);
        let tried: Vec<&(Bound, Bound)> = match &target {
            Some(target) => pieces.iter().filter(|piece| holds(target, piece)).collect(),
            None if covers(&pieces, &heads) => pieces.iter().collect(),
            None => return useful(sig, &default(rows), rest, &q[1..], budget),
        };
        for piece in tried {
            if useful(sig, &specialize_piece(rows, piece), rest, &q[1..], budget)? {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    match q[0] {
        Pattern::Case { case, fields, .. } => column(*case, fields.iter().collect(), budget),
        Pattern::Lit { value, .. } => useful(sig, &specialize_lit(rows, value), rest, &q[1..], budget),
        Pattern::Range { .. } => unreachable!("an interval tests a column with a domain"),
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

/// Values no row of `rows` matches, as rows of patterns (Maranget's
/// algorithm I): at least one when there is any. A column whose cases are all
/// named is split by case; otherwise only the rows with a wildcard there
/// matter, and each case no row names stands for itself (`Maybe.none`), or `_`
/// when the column names none. Present cases are not searched further then,
/// which keeps a wide match with an `else`-like gap linear.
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
    // Descend only where a value is missing: the usefulness of wildcards
    // says so without enumerating the covered branches.
    if !useful(sig, rows, tys, &vec![&WILD; tys.len()], budget)? {
        return Ok(Vec::new());
    }
    // #1603: pieces no interval cuts; the first gap stands for the values no row names.
    if let Some(domain) = sig.domain(ty)
        && ranged(rows)
    {
        let heads = intervals_of(rows);
        let pieces = segments(domain, &heads);
        let mut out = Vec::new();
        if covers(&pieces, &heads) {
            for piece in pieces {
                for witness in missing(sig, &specialize_piece(rows, &piece), rest, budget)? {
                    if out.len() > WITNESSES {
                        return Ok(out);
                    }
                    let mut row = vec![Pattern::Range { lo: piece.0.clone(), hi: piece.1.clone(), span: Span::empty(0) }];
                    row.extend(witness);
                    out.push(row);
                }
            }
        } else {
            let gap = pieces.into_iter().find(|piece| !heads.iter().any(|head| holds(head, piece))).expect("a piece no interval holds");
            for tail in missing(sig, &default(rows), rest, budget)? {
                if out.len() > WITNESSES {
                    return Ok(out);
                }
                let mut row = vec![Pattern::Range { lo: gap.0.clone(), hi: gap.1.clone(), span: Span::empty(0) }];
                row.extend(tail);
                out.push(row);
            }
        }
        return Ok(out);
    }
    let heads = heads(rows);
    let mut out = Vec::new();
    match sig.cases(ty) {
        Some(count) if heads.len() == count => {
            for case in 0..count {
                let mut types = sig.fields(ty, case);
                let arity = types.len();
                types.extend_from_slice(rest);
                for witness in missing(sig, &specialize(rows, case, arity), &types, budget)? {
                    if out.len() > WITNESSES {
                        return Ok(out);
                    }
                    let mut row =
                        vec![Pattern::Case { case, fields: witness[..arity].to_vec(), span: Span::empty(0) }];
                    row.extend_from_slice(&witness[arity..]);
                    out.push(row);
                }
            }
        }
        count => {
            let tails = missing(sig, &default(rows), rest, budget)?;
            let firsts: Vec<Pattern> = match count {
                Some(count) if !heads.is_empty() => (0..count)
                    .filter(|case| !heads.contains(case))
                    .map(|case| Pattern::Case {
                        case,
                        fields: vec![Pattern::Wild; sig.fields(ty, case).len()],
                        span: Span::empty(0),
                    })
                    .collect(),
                _ => vec![Pattern::Wild],
            };
            for first in firsts {
                for tail in &tails {
                    if out.len() > WITNESSES {
                        return Ok(out);
                    }
                    let mut row = vec![first.clone()];
                    row.extend_from_slice(tail);
                    out.push(row);
                }
            }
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
///
/// A guarded row (`guarded[i]`, #1242) may fail after its patterns matched:
/// it is redundant when earlier rows cover it, but it covers nothing, for
/// exhaustiveness either.
///
/// `witnesses`: name the missing values (a match without `else`); they are
/// searched only when the rows do not cover every value. A flat match (no
/// row tests below its case) is checked by its cases alone, in linear time
/// and outside the budget: the same answers, for any number of cases.
pub fn check<S: Signature>(
    sig: &S,
    ty: &S::Ty,
    rows: &[Pattern],
    reported: &[bool],
    guarded: &[bool],
    witnesses: bool,
    budget: &mut Budget,
) -> Result<Report, TooComplex> {
    if !rows.iter().any(|row| row.nested() || row.ranged()) {
        return Ok(check_flat(sig, ty, rows, reported, guarded, witnesses));
    }
    check_rows(sig, ty, rows, reported, guarded, witnesses, budget)
}

/// [`check`] by the usefulness walk, flat or not.
fn check_rows<S: Signature>(
    sig: &S,
    ty: &S::Ty,
    rows: &[Pattern],
    reported: &[bool],
    guarded: &[bool],
    witnesses: bool,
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
        if !guarded[index] {
            clean.push(vec![row]);
        }
    }
    let covered = !useful(sig, &clean, &tys, &[&WILD], budget)?;
    let all: Vec<Row> = rows.iter().zip(guarded).filter(|(_, guarded)| !**guarded).map(|(row, _)| vec![row]).collect();
    let exhaustive = covered || !useful(sig, &all, &tys, &[&WILD], budget)?;
    let missing = if exhaustive || !witnesses {
        Vec::new()
    } else {
        missing(sig, &all, &tys, budget)?.into_iter().map(|mut row| row.remove(0)).collect()
    };
    Ok(Report { redundant, missing, covered, exhaustive })
}

/// [`check`] of rows that test their case or literal only: a row is
/// redundant when an earlier clean unguarded row named its case or literal
/// (or was `_`).
fn check_flat<S: Signature>(
    sig: &S,
    ty: &S::Ty,
    rows: &[Pattern],
    reported: &[bool],
    guarded: &[bool],
    witnesses: bool,
) -> Report {
    let count = sig.cases(ty).unwrap_or(0);
    let mut clean = vec![false; count];
    let mut all = vec![false; count];
    let mut literals = std::collections::HashSet::new();
    let (mut clean_wild, mut all_wild) = (false, false);
    let mut redundant = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let case = match row {
            Pattern::Case { case, .. } => Some(*case),
            Pattern::Wild | Pattern::Lit { .. } | Pattern::Range { .. } => None,
        };
        let literal = match row {
            Pattern::Lit { value, .. } => Some(value),
            _ => None,
        };
        if !reported[index] {
            let seen = match (case, literal) {
                (Some(case), _) => clean[case],
                (None, Some(value)) => literals.contains(value),
                (None, None) => count > 0 && clean.iter().all(|seen| *seen),
            };
            if clean_wild || seen {
                redundant.push(index);
            }
            if !guarded[index] {
                match (case, literal) {
                    (Some(case), _) => clean[case] = true,
                    (None, Some(value)) => {
                        literals.insert(value);
                    }
                    (None, None) => clean_wild = true,
                }
            }
        }
        if !guarded[index] {
            match (case, literal) {
                (Some(case), _) => all[case] = true,
                (None, Some(_)) => {}
                (None, None) => all_wild = true,
            }
        }
    }
    let covered = clean_wild || (count > 0 && clean.iter().all(|seen| *seen));
    let exhaustive = all_wild || (count > 0 && all.iter().all(|seen| *seen));
    let missing = if exhaustive || !witnesses {
        Vec::new()
    } else if !all.iter().any(|seen| *seen) {
        // No unguarded row names a case: the walk's witness is `_`.
        vec![Pattern::Wild]
    } else {
        (0..count)
            .filter(|case| !all[*case])
            .take(WITNESSES + 1)
            .map(|case| Pattern::Case {
                case,
                fields: vec![Pattern::Wild; sig.fields(ty, case).len()],
                span: Span::empty(0),
            })
            .collect()
    };
    Report { redundant, missing, covered, exhaustive }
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
    /// The subtree `Tree::shared[0]`, which several paths reach with the same
    /// rows and tests left. It is built (and lowered) once; it tests only
    /// occurrences no path to it tested, and the cases of their parents are
    /// proven on every such path.
    Shared(usize),
    /// Row `row` matched and has a guard (#1242): its arm runs when the guard
    /// holds; otherwise `fail` decides among the rows after it.
    Guard { row: usize, fail: Box<Decision> },
}

/// One case or literal of a [`Decision::Switch`].
#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub head: Head,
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
    /// Subtrees several paths reach ([`Decision::Shared`]).
    pub shared: Vec<Decision>,
}

impl<T> Tree<T> {
    /// How many places lead to each row (the `else` is `Fail`, counted last):
    /// the leaves of the tree, each shared subtree counted once.
    pub fn leaves(&self, rows: usize) -> Vec<usize> {
        fn walk(decision: &Decision, counts: &mut [usize]) {
            match decision {
                Decision::Leaf(row) => counts[*row] += 1,
                Decision::Fail => *counts.last_mut().expect("a slot for the else") += 1,
                Decision::Shared(_) => {}
                Decision::Guard { row, fail } => {
                    counts[*row] += 1;
                    walk(fail, counts);
                }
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
        for shared in &self.shared {
            walk(shared, &mut counts);
        }
        counts
    }
}

/// Tests a row still makes: occurrence and its (non-wildcard) pattern, left to
/// right.
type Tests<'p> = Vec<(usize, &'p Pattern)>;

/// A node while the tree is built: children are node numbers, so equal
/// subtrees are one node.
enum Node {
    Leaf(usize),
    Fail,
    Switch {
        occurrence: usize,
        branches: Vec<(Head, Span, usize, usize)>,
        default: Option<usize>,
    },
    Guard {
        row: usize,
        fail: usize,
    },
}

/// The rows and tests left at a node, by row and pattern identity.
type Key = Vec<(usize, Vec<(usize, usize)>)>;

struct Builder<'s, S: Signature> {
    sig: &'s S,
    guarded: &'s [bool],
    occurrences: Vec<Occurrence<S::Ty>>,
    budget: &'s mut Budget,
    nodes: Vec<Node>,
    seen: std::collections::HashMap<Key, usize>,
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
    /// Rows and tests met before give the node built then.
    fn compile(&mut self, rows: Vec<(Tests, usize)>) -> Result<usize, TooComplex> {
        let key: Key = rows
            .iter()
            .map(|(tests, row)| (*row, tests.iter().map(|(at, pattern)| (*at, *pattern as *const Pattern as usize)).collect()))
            .collect();
        if let Some(&node) = self.seen.get(&key) {
            return Ok(node);
        }
        self.budget.node()?;
        let node = self.build(rows)?;
        self.nodes.push(node);
        let id = self.nodes.len() - 1;
        self.seen.insert(key, id);
        Ok(id)
    }

    fn build(&mut self, rows: Vec<(Tests, usize)>) -> Result<Node, TooComplex> {
        let Some((first, row)) = rows.first() else {
            return Ok(Node::Fail);
        };
        let Some(&(occurrence, _)) = first.first() else {
            if self.guarded[*row] {
                let row = *row;
                let fail = self.compile(rows[1..].to_vec())?;
                return Ok(Node::Guard { row, fail });
            }
            return Ok(Node::Leaf(*row));
        };
        let ty = self.occurrences[occurrence].ty.clone();
        if let Some(domain) = self.sig.domain(&ty)
            && rows.iter().any(|(tests, _)| tests.iter().any(|(at, pattern)| *at == occurrence && matches!(pattern, Pattern::Range { .. })))
        {
            return self.build_pieces(rows, occurrence, domain);
        }
        let mut heads: Vec<(Head, Span, usize)> = Vec::new();
        for (tests, row) in &rows {
            let head = match tests.iter().find(|(at, _)| *at == occurrence) {
                Some((_, Pattern::Case { case, span, .. })) => (Head::Case(*case), *span),
                Some((_, Pattern::Lit { value, span })) => (Head::Lit(value.clone()), *span),
                _ => continue,
            };
            if !heads.iter().any(|(seen, _, _)| *seen == head.0) {
                heads.push((head.0, head.1, *row));
            }
        }
        let cases = heads.iter().filter(|(head, _, _)| matches!(head, Head::Case(_))).count();
        let complete = cases > 0 && self.sig.cases(&ty).is_some_and(|count| cases == count);
        let mut branches = Vec::new();
        for (head, span, row) in heads {
            let types = match head {
                Head::Case(case) => self.sig.fields(&ty, case),
                Head::Lit(_) | Head::Range(..) => Vec::new(),
            };
            let mut taken = Vec::new();
            for (tests, row) in &rows {
                match tests.iter().position(|(at, _)| *at == occurrence) {
                    None => taken.push((tests.clone(), *row)),
                    Some(at) => {
                        let mut next = tests[..at].to_vec();
                        match (&head, tests[at].1) {
                            (Head::Case(case), Pattern::Case { case: seen, fields, .. }) if seen == case => {
                                for (field, pattern) in fields.iter().enumerate() {
                                    if !matches!(pattern, Pattern::Wild) {
                                        next.push((self.occurrence(occurrence, *case, field, types[field].clone()), pattern));
                                    }
                                }
                            }
                            (Head::Lit(value), Pattern::Lit { value: seen, .. }) if seen == value => {}
                            _ => continue,
                        }
                        next.extend_from_slice(&tests[at + 1..]);
                        taken.push((next, *row));
                    }
                }
            }
            let then = self.compile(taken)?;
            branches.push((head, span, row, then));
        }
        let default = if complete {
            None
        } else {
            let rest = rows.iter().filter(|(tests, _)| tests.iter().all(|(at, _)| *at != occurrence)).cloned().collect();
            Some(self.compile(rest)?)
        };
        Ok(Node::Switch { occurrence, branches, default })
    }

    /// A switch on an occurrence tested by interval (#1603): one branch per piece of the domain no interval cuts,
    /// adjacent pieces that lead to the same node joined, each taking the rows whose interval holds it; a piece no
    /// interval holds goes to the default.
    fn build_pieces(&mut self, rows: Vec<(Tests, usize)>, occurrence: usize, domain: Domain) -> Result<Node, TooComplex> {
        let tested: Vec<((Bound, Bound), Span, usize)> = rows
            .iter()
            .filter_map(|(tests, row)| {
                let (_, pattern) = tests.iter().find(|(at, _)| *at == occurrence)?;
                let span = match pattern {
                    Pattern::Range { span, .. } | Pattern::Lit { span, .. } | Pattern::Case { span, .. } => *span,
                    Pattern::Wild => Span::empty(0),
                };
                Some((interval(pattern)?, span, *row))
            })
            .collect();
        let heads: Vec<(Bound, Bound)> = tested.iter().map(|(head, _, _)| head.clone()).collect();
        let pieces = segments(domain, &heads);
        let complete = covers(&pieces, &heads);
        let mut branches: Vec<(Head, Span, usize, usize)> = Vec::new();
        for piece in pieces {
            let Some((_, span, first)) = tested.iter().find(|(head, _, _)| holds(head, &piece)) else {
                continue;
            };
            let mut taken = Vec::new();
            for (tests, row) in &rows {
                match tests.iter().position(|(at, _)| *at == occurrence) {
                    None => taken.push((tests.clone(), *row)),
                    Some(at) if interval(tests[at].1).is_some_and(|head| holds(&head, &piece)) => {
                        let mut next = tests[..at].to_vec();
                        next.extend_from_slice(&tests[at + 1..]);
                        taken.push((next, *row));
                    }
                    Some(_) => {}
                }
            }
            let then = self.compile(taken)?;
            if let Some((Head::Range(_, high), _, _, last)) = branches.last_mut()
                && *last == then
                && let (Some(end), Some(start)) = (high.as_ref(), piece.0.as_ref())
                && next(end) == *start
            {
                *high = piece.1;
                continue;
            }
            branches.push((Head::Range(piece.0, piece.1), *span, *first, then));
        }
        let default = if complete {
            None
        } else {
            let rest = rows.iter().filter(|(tests, _)| tests.iter().all(|(at, _)| *at != occurrence)).cloned().collect();
            Some(self.compile(rest)?)
        };
        Ok(Node::Switch { occurrence, branches, default })
    }

    /// The tree of node `root`: a switch reached from more than one place
    /// becomes a shared subtree.
    fn tree(&self, root: usize) -> (Decision, Vec<Decision>) {
        let mut uses = vec![0usize; self.nodes.len()];
        for node in &self.nodes {
            match node {
                Node::Switch { branches, default, .. } => {
                    for &(_, _, _, then) in branches {
                        uses[then] += 1;
                    }
                    if let Some(default) = default {
                        uses[*default] += 1;
                    }
                }
                Node::Guard { fail, .. } => uses[*fail] += 1,
                Node::Leaf(_) | Node::Fail => {}
            }
        }
        let mut slots = vec![None; self.nodes.len()];
        let mut shared = Vec::new();
        for (id, node) in self.nodes.iter().enumerate() {
            if uses[id] > 1 && matches!(node, Node::Switch { .. } | Node::Guard { .. }) {
                slots[id] = Some(shared.len());
                shared.push(Decision::Fail);
            }
        }
        let decision = self.decision(root, &slots, true);
        for (id, slot) in slots.iter().enumerate() {
            if let Some(slot) = slot {
                shared[*slot] = self.decision(id, &slots, true);
            }
        }
        (decision, shared)
    }

    fn decision(&self, id: usize, slots: &[Option<usize>], top: bool) -> Decision {
        if let (false, Some(slot)) = (top, slots[id]) {
            return Decision::Shared(slot);
        }
        match &self.nodes[id] {
            Node::Leaf(row) => Decision::Leaf(*row),
            Node::Fail => Decision::Fail,
            Node::Switch { occurrence, branches, default } => Decision::Switch {
                occurrence: *occurrence,
                branches: branches
                    .iter()
                    .map(|(head, span, row, then)| Branch {
                        head: head.clone(),
                        span: *span,
                        row: *row,
                        then: self.decision(*then, slots, false),
                    })
                    .collect(),
                default: default.map(|default| Box::new(self.decision(default, slots, false))),
            },
            Node::Guard { row, fail } => Decision::Guard { row: *row, fail: Box::new(self.decision(*fail, slots, false)) },
        }
    }
}

/// The decision tree of a one-column match over `ty`; row `i` is `rows[i]`,
/// guarded when `guarded[i]`.
///
/// A flat match of cases gets its one switch directly, outside the budget:
/// each case in order of first appearance goes to the first row naming it or
/// `_`, through the guards of the rows before that one.
pub fn decide<S: Signature>(
    sig: &S,
    ty: &S::Ty,
    rows: &[Pattern],
    guarded: &[bool],
    budget: &mut Budget,
) -> Result<Tree<S::Ty>, TooComplex> {
    if !rows.iter().any(|row| row.nested() || matches!(row, Pattern::Lit { .. } | Pattern::Range { .. })) {
        let occurrences = vec![Occurrence { parent: None, ty: ty.clone() }];
        return Ok(Tree { decision: decide_flat(sig, ty, rows, guarded), occurrences, shared: Vec::new() });
    }
    decide_rows(sig, ty, rows, guarded, budget)
}

fn decide_flat<S: Signature>(sig: &S, ty: &S::Ty, rows: &[Pattern], guarded: &[bool]) -> Decision {
    // The rows `case` (or any case, when `None`) reaches in order, through
    // their guards, up to the first without one.
    let chain = |case: Option<usize>| {
        let mut reached = Vec::new();
        for (row, pattern) in rows.iter().enumerate() {
            let named = match pattern {
                Pattern::Wild => true,
                Pattern::Case { case: seen, .. } => Some(*seen) == case,
                Pattern::Lit { .. } | Pattern::Range { .. } => unreachable!("a flat tree of cases"),
            };
            if named {
                reached.push(row);
                if !guarded[row] {
                    break;
                }
            }
        }
        let last = reached.last().copied().filter(|row| !guarded[*row]);
        let mut decision = last.map_or(Decision::Fail, Decision::Leaf);
        for &row in reached.iter().rev().skip(usize::from(last.is_some())) {
            decision = Decision::Guard { row, fail: Box::new(decision) };
        }
        decision
    };
    let wild = rows.iter().enumerate().position(|(row, pattern)| matches!(pattern, Pattern::Wild) && !guarded[row]);
    if wild == Some(0) || rows.is_empty() {
        return chain(None);
    }
    let count = sig.cases(ty).unwrap_or(0);
    let mut named = vec![false; count];
    let mut branches = Vec::new();
    for (row, pattern) in rows[..wild.unwrap_or(rows.len())].iter().enumerate() {
        let Pattern::Case { case, span, .. } = pattern else {
            continue;
        };
        if !named[*case] {
            named[*case] = true;
            branches.push(Branch { head: Head::Case(*case), span: *span, row, then: chain(Some(*case)) });
        }
    }
    if branches.is_empty() {
        return chain(None);
    }
    let complete = named.iter().all(|seen| *seen);
    let default = (!complete).then(|| Box::new(chain(None)));
    Decision::Switch { occurrence: 0, branches, default }
}

/// The decision tree by the general construction, flat or not.
fn decide_rows<S: Signature>(
    sig: &S,
    ty: &S::Ty,
    rows: &[Pattern],
    guarded: &[bool],
    budget: &mut Budget,
) -> Result<Tree<S::Ty>, TooComplex> {
    let mut builder = Builder {
        sig,
        guarded,
        occurrences: vec![Occurrence { parent: None, ty: ty.clone() }],
        budget,
        nodes: Vec::new(),
        seen: std::collections::HashMap::new(),
    };
    let rows = rows
        .iter()
        .enumerate()
        .map(|(index, pattern)| {
            let tests = match pattern {
                Pattern::Wild => Vec::new(),
                Pattern::Case { .. } | Pattern::Lit { .. } | Pattern::Range { .. } => vec![(0, pattern)],
            };
            (tests, index)
        })
        .collect();
    let root = builder.compile(rows)?;
    let (decision, shared) = builder.tree(root);
    Ok(Tree { decision, occurrences: builder.occurrences, shared })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A toy type system: `Bool = (no, yes)`, `Opt<T> = (none, some(T))`,
    /// `Pair<A, B> = (both(A, B))`, `List = (nil, cons(Bool, List))` and an
    /// opaque `Int`.
    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    enum T {
        Int,
        Bool,
        Opt(Box<T>),
        Pair(Box<T>, Box<T>),
        List,
        /// One case with `n` fields of `Opt<Int>`.
        Wide(usize),
        /// `n` payload-free cases.
        Many(usize),
        /// A column tested by interval (#1603).
        Num(Domain),
    }

    struct Toy;

    impl Signature for Toy {
        type Ty = T;
        fn cases(&self, ty: &T) -> Option<usize> {
            match ty {
                T::Int | T::Num(_) => None,
                T::Bool | T::Opt(_) | T::List => Some(2),
                T::Pair(..) | T::Wide(_) => Some(1),
                T::Many(n) => Some(*n),
            }
        }
        fn fields(&self, ty: &T, case: usize) -> Vec<T> {
            match (ty, case) {
                (T::Opt(inner), 1) => vec![(**inner).clone()],
                (T::Pair(a, b), 0) => vec![(**a).clone(), (**b).clone()],
                (T::List, 1) => vec![T::Bool, T::List],
                (T::Wide(n), 0) => vec![opt(T::Int); *n],
                _ => Vec::new(),
            }
        }
        fn domain(&self, ty: &T) -> Option<Domain> {
            match ty {
                T::Num(domain) => Some(*domain),
                _ => None,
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
        check(&Toy, ty, rows, &vec![false; rows.len()], &vec![false; rows.len()], true, &mut Budget::new()).expect("within budget")
    }

    fn bound(value: Option<i64>) -> Bound {
        value.map(IntValue::from_i64)
    }
    fn r(lo: Option<i64>, hi: Option<i64>) -> Pattern {
        Pattern::Range { lo: bound(lo), hi: bound(hi), span: Span::empty(0) }
    }
    fn number(value: i64) -> Pattern {
        Pattern::Lit { value: Constant::Int(value.to_string()), span: Span::empty(0) }
    }

    /// #1603: `..0`, `0` and `1..` cover every int, and a gap is named by its first value.
    #[test]
    fn intervals_and_literals_cover_the_ints_and_name_the_gap() {
        let ty = T::Num(Domain::Int);
        let sign = report(&ty, &[r(None, Some(-1)), number(0), r(Some(1), None)]);
        assert_eq!(sign, Report { redundant: vec![], missing: vec![], covered: true, exhaustive: true });
        let gap = report(&ty, &[r(None, Some(-1)), r(Some(1), None)]);
        assert!(!gap.exhaustive);
        assert_eq!(gap.missing, vec![r(Some(0), Some(0))]);
    }

    /// #1603: a byte is 0 through 255, a char skips the surrogates; neither needs a value outside its domain.
    #[test]
    fn a_domain_is_covered_without_values_outside_it() {
        let byte = T::Num(Domain::Byte);
        assert!(report(&byte, &[r(Some(0), Some(127)), r(Some(128), Some(255))]).exhaustive);
        assert!(report(&byte, &[r(None, Some(127)), r(Some(128), None)]).exhaustive);
        assert_eq!(report(&byte, &[r(Some(0), Some(127)), r(Some(129), None)]).missing, vec![r(Some(128), Some(128))]);
        let char = T::Num(Domain::Char);
        assert!(report(&char, &[r(None, Some(0xD7FF)), r(Some(0xE000), None)]).exhaustive);
        assert!(!report(&char, &[r(None, Some(0xD7FF)), r(Some(0xE001), None)]).exhaustive);
    }

    /// #1603: a row the earlier rows cover together is redundant; a partly overlapped one is not.
    #[test]
    fn an_interval_covered_by_earlier_ones_together_is_redundant() {
        let ty = T::Num(Domain::Int);
        assert_eq!(report(&ty, &[r(Some(0), Some(49)), r(Some(50), Some(99)), r(Some(0), Some(99))]).redundant, vec![2]);
        assert_eq!(report(&ty, &[r(Some(200), Some(299)), number(204)]).redundant, vec![1]);
        assert!(report(&ty, &[r(Some(0), Some(99)), r(Some(50), Some(149))]).redundant.is_empty());
        assert!(report(&ty, &[number(204), r(Some(200), Some(299))]).redundant.is_empty());
        // A wildcard after full coverage is redundant too.
        assert_eq!(report(&ty, &[r(None, Some(0)), r(Some(1), None), w()]).redundant, vec![2]);
    }

    /// #1603: an interval in a payload field is checked with its siblings and its constructor.
    #[test]
    fn a_nested_interval_is_checked_with_its_row() {
        let ty = opt(T::Num(Domain::Int));
        let rows = [some(r(None, Some(-1))), some(r(Some(0), None)), none()];
        assert!(report(&ty, &rows).exhaustive);
        assert_eq!(report(&ty, &rows[1..]).missing, vec![some(r(None, Some(-1)))]);
        let ty = pair(T::Num(Domain::Byte), T::Num(Domain::Byte));
        let rows = [both(r(None, Some(127)), w()), both(w(), r(Some(128), None)), both(r(Some(128), None), r(None, Some(127)))];
        assert!(report(&ty, &rows).exhaustive);
    }

    /// #1603: the domain is cut at the bounds, never enumerated, and an empty interval is found against the domain.
    #[test]
    fn bounds_are_compared_and_never_enumerated() {
        let huge = IntValue::parse("100000000000000000000000000000").expect("a literal");
        let heads = [(Some(integer::subtract(&IntValue::from_i64(0), &huge)), Some(huge.clone())), (Some(huge.clone()), None)];
        assert_eq!(segments(Domain::Int, &heads).len(), 4);
        assert!(empty_in(Domain::Byte, &None, &bound(Some(-1))));
        assert!(empty_in(Domain::Int, &bound(Some(10)), &bound(Some(9))));
        assert!(!empty_in(Domain::Int, &bound(Some(10)), &bound(Some(10))));
        assert!(empty_in(Domain::Char, &bound(Some(0xD800)), &bound(Some(0xDFFF))));
        assert!(!empty_in(Domain::Char, &bound(Some(0xD000)), &bound(Some(0xE000))));
        assert!(empty_in(Domain::Char, &bound(Some(0x110000)), &None));
    }

    #[test]
    fn a_flat_match_over_every_case_is_exhaustive() {
        let ty = opt(T::Int);
        assert_eq!(report(&ty, &[none(), some(w())]), Report { redundant: vec![], missing: vec![], covered: true, exhaustive: true });
        assert_eq!(report(&ty, &[some(w())]).missing, vec![none()]);
    }

    /// The design's example: `Pair.both(Maybe.some(x), y)` alone misses
    /// `Pair.both(Maybe.none, _)`.
    #[test]
    fn a_nested_gap_is_named_by_its_witness() {
        let ty = pair(opt(T::Int), T::Int);
        assert_eq!(report(&ty, &[both(some(w()), w())]).missing, vec![both(none(), w())]);
        let ty = pair(opt(T::Bool), opt(T::Bool));
        // A column with a case no row names is searched no further than that
        // case: one witness, cheaply, though `both(some(no), some(_))` is missing too.
        let found = report(&ty, &[both(some(yes()), w()), both(w(), none())]).missing;
        assert_eq!(found, vec![both(none(), some(w()))]);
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
        assert_eq!(report(&T::List, &rows), Report { redundant: vec![], missing: vec![], covered: true, exhaustive: true });
        let found = report(&T::List, &rows[..3]).missing;
        assert_eq!(found, vec![cons(no(), cons(w(), w()))]);
    }

    #[test]
    fn a_match_past_the_budget_is_too_complex() {
        let ty = pair(opt(T::Bool), opt(T::Bool));
        let rows = [both(some(yes()), w()), both(w(), none())];
        assert_eq!(check(&Toy, &ty, &rows, &[false; 2], &vec![false; rows.len()], true, &mut Budget::with(3, 100)), Err(TooComplex));
        assert_eq!(decide(&Toy, &ty, &rows, &vec![false; rows.len()], &mut Budget::with(100, 2)).map(|_| ()), Err(TooComplex));
        assert!(check(&Toy, &ty, &rows, &[false; 2], &vec![false; rows.len()], true, &mut Budget::with(1000, 100)).is_ok());
    }

    /// A reported row closes no gap for `else` and hides no later row, but
    /// is not reported missing either.
    #[test]
    fn a_reported_row_neither_covers_nor_leaves_a_gap() {
        let ty = opt(T::Bool);
        let rows = [some(w()), some(yes()), none()];
        let found = check(&Toy, &ty, &rows, &[true, false, false], &vec![false; rows.len()], true, &mut Budget::new()).unwrap();
        assert_eq!(found, Report { redundant: vec![], missing: vec![], covered: false, exhaustive: true });
        let found = check(&Toy, &ty, &rows, &[false; 3], &vec![false; rows.len()], true, &mut Budget::new()).unwrap();
        assert_eq!(found, Report { redundant: vec![1], missing: vec![], covered: true, exhaustive: true });
    }

    fn lit(n: usize) -> Pattern {
        Pattern::Lit { value: int(n), span: Span::empty(0) }
    }

    fn report_guarded(ty: &T, rows: &[Pattern], guarded: &[bool]) -> Report {
        check(&Toy, ty, rows, &vec![false; rows.len()], guarded, true, &mut Budget::new()).expect("within budget")
    }

    /// #1241: an int column has no finite set of cases: only a wildcard
    /// covers it and its witness is `_`; a repeated literal, or one after a
    /// wildcard, is redundant, nested or flat.
    #[test]
    fn a_literal_column_is_covered_by_a_wildcard_only() {
        let ty = opt(T::Int);
        let found = report(&ty, &[some(lit(0)), some(lit(1)), none()]);
        assert_eq!((found.missing, found.redundant), (vec![some(w())], vec![]), "another literal is another value");
        assert!(report(&ty, &[some(lit(0)), some(w()), none()]).exhaustive);
        assert_eq!(report(&ty, &[some(lit(0)), some(lit(0)), some(w()), none()]).redundant, vec![1]);
        assert_eq!(report(&ty, &[some(w()), some(lit(1)), none()]).redundant, vec![1]);
        let ty = pair(T::Int, opt(T::Int));
        let found = report(&ty, &[both(lit(0), w()), both(w(), some(lit(1)))]).missing;
        assert_eq!(found, vec![both(w(), none())], "the first gap the walk names");
        // A flat column of literals (a scalar match).
        let found = report(&T::Int, &[lit(0), lit(1), lit(0)]);
        assert_eq!(found, Report { redundant: vec![2], missing: vec![w()], covered: false, exhaustive: false });
        assert_eq!(report(&T::Int, &[lit(0), w(), lit(1)]).redundant, vec![2]);
        // A flat column of cases, as a bool: both values cover it.
        assert!(report(&T::Bool, &[yes(), no()]).exhaustive);
        assert_eq!(report(&T::Bool, &[yes()]).missing, vec![no()]);
    }

    /// #1242: a guarded row may fail, so it covers nothing, but it can be
    /// unreachable itself.
    #[test]
    fn a_guarded_row_covers_nothing_but_can_be_unreachable() {
        let ty = opt(T::Bool);
        let found = report_guarded(&ty, &[some(w()), none()], &[true, false]);
        assert_eq!(found, Report { redundant: vec![], missing: vec![some(w())], covered: false, exhaustive: false });
        let found = report_guarded(&ty, &[some(w()), some(yes()), none()], &[false, true, false]);
        assert_eq!(found.redundant, vec![1], "covered by an unguarded row before it");
        let found = report_guarded(&ty, &[some(yes()), some(yes()), some(no()), none()], &[true, false, false, false]);
        assert_eq!(found, Report { redundant: vec![], missing: vec![], covered: true, exhaustive: true });
        // Nested: the guarded row's cover does not hide a later row.
        let found = report_guarded(&ty, &[some(w()), some(yes()), some(no()), none()], &[true, false, false, false]);
        assert!(found.redundant.is_empty() && found.exhaustive);
        let found = report_guarded(&T::Int, &[lit(0), lit(0), w()], &[true, false, true]);
        assert_eq!((found.redundant, found.exhaustive), (vec![], false));
    }

    // ----- decision trees -----

    /// A value of the toy types.
    #[derive(Clone, Debug)]
    struct V(usize, Vec<V>);

    /// An `Int` is one of 0, 1 and 2; the literals in the tests name 0 and 1.
    fn values(ty: &T, depth: usize) -> Vec<V> {
        let Some(count) = Toy.cases(ty) else {
            return (0..3).map(|n| V(n, vec![])).collect();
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
            Pattern::Lit { value: literal, .. } => *literal == int(value.0),
            Pattern::Range { lo, hi, .. } => {
                let n = IntValue::from_i64(value.0 as i64);
                lo.as_ref().is_none_or(|lo| !less(&n, lo)) && hi.as_ref().is_none_or(|hi| !less(hi, &n))
            }
        }
    }

    fn int(n: usize) -> Constant {
        Constant::Int(n.to_string())
    }

    /// The outcome of row `row`'s guard on `value`: some hold, some fail.
    fn holds(row: usize, value: &V) -> bool {
        fn weight(value: &V) -> usize {
            value.0 + value.1.iter().map(weight).sum::<usize>()
        }
        (row + weight(value)).is_multiple_of(2)
    }

    /// Runs the tree on `value`: the row it picks and the occurrences it
    /// tested, each at most once and only under its parent's proven case;
    /// a guard is tried once per row.
    fn run(tree: &Tree<T>, value: &V) -> Option<usize> {
        let mut tried = Vec::new();
        let mut known: Vec<Option<V>> = vec![None; tree.occurrences.len()];
        known[0] = Some(value.clone());
        let mut tested = vec![false; tree.occurrences.len()];
        let mut node = &tree.decision;
        loop {
            match node {
                Decision::Leaf(row) => return Some(*row),
                Decision::Fail => return None,
                Decision::Shared(index) => node = &tree.shared[*index],
                Decision::Guard { row, fail } => {
                    assert!(!tried.contains(row), "row {row}'s guard tried twice");
                    tried.push(*row);
                    if holds(*row, value) {
                        return Some(*row);
                    }
                    node = fail;
                }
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
                    let head = match &tree.occurrences[*occurrence].ty {
                        T::Int => Head::Lit(int(tag)),
                        _ => Head::Case(tag),
                    };
                    let last = branches.len() - 1;
                    node = match branches.iter().enumerate().find(|(index, branch)| {
                        branch.head == head || (default.is_none() && *index == last)
                    }) {
                        Some((_, branch)) => {
                            assert_eq!(branch.head, head, "the untested last branch took another case");
                            &branch.then
                        }
                        None => default.as_deref().expect("a default for unnamed cases"),
                    };
                }
            }
        }
    }

    fn agrees(ty: &T, rows: &[Pattern], depth: usize) {
        agrees_guarded(ty, rows, &vec![false; rows.len()], depth);
    }

    /// The tree picks the first row that matches and whose guard, if any, holds.
    fn agrees_guarded(ty: &T, rows: &[Pattern], guarded: &[bool], depth: usize) {
        let tree = decide(&Toy, ty, rows, guarded, &mut Budget::new()).expect("within budget");
        for value in values(ty, depth) {
            let expected = (0..rows.len()).find(|&row| matches(&rows[row], &value) && (!guarded[row] || holds(row, &value)));
            assert_eq!(run(&tree, &value), expected, "{value:?} with {rows:?} guarded {guarded:?}");
        }
    }

    #[test]
    fn a_flat_tree_tests_cases_in_row_order_and_skips_the_last_test() {
        let tree = decide(&Toy, &opt(T::Int), &[some(w()), none()], &[false; 2], &mut Budget::new()).unwrap();
        let Decision::Switch { occurrence: 0, branches, default: None } = &tree.decision else {
            panic!("{tree:?}")
        };
        let cases: Vec<_> = branches.iter().map(|branch| (branch.head.clone(), branch.row, branch.then.clone())).collect();
        assert_eq!(cases, vec![(Head::Case(1), 0, Decision::Leaf(0)), (Head::Case(0), 1, Decision::Leaf(1))]);
        assert_eq!(tree.occurrences.len(), 1, "a flat tree reads no payload");
        // Not complete: the rest goes to the else.
        let tree = decide(&Toy, &opt(T::Int), &[some(w())], &[false; 1], &mut Budget::new()).unwrap();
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

    /// #1241: a literal column is a switch of comparisons with a default:
    /// the tree picks the first matching row for every value.
    #[test]
    fn a_tree_compares_literals_and_keeps_a_default() {
        let ty = pair(opt(T::Int), T::Int);
        agrees(&ty, &[both(some(lit(0)), lit(1)), both(w(), lit(0)), both(none(), w()), both(some(lit(1)), w())], 2);
        agrees(&ty, &[both(some(w()), lit(1)), both(some(lit(0)), w()), both(w(), w())], 2);
        let tree = decide(&Toy, &T::Int, &[lit(0), lit(1)], &[false; 2], &mut Budget::new()).unwrap();
        let Decision::Switch { branches, default: Some(default), .. } = &tree.decision else { panic!("{tree:?}") };
        assert_eq!(branches.iter().map(|branch| branch.head.clone()).collect::<Vec<_>>(), vec![Head::Lit(int(0)), Head::Lit(int(1))]);
        assert_eq!(**default, Decision::Fail);
    }

    /// #1242: a guard is tried after its row's patterns matched; when it
    /// fails the tree goes on with the rows after it, flat or nested.
    #[test]
    fn a_failed_guard_goes_on_with_the_next_rows() {
        let ty = opt(T::Bool);
        for guarded in [[true, false, false], [false, true, false], [true, true, false], [true, true, true]] {
            agrees_guarded(&ty, &[some(yes()), some(w()), none()], &guarded, 2);
            agrees_guarded(&ty, &[some(w()), some(yes()), w()], &guarded, 2);
        }
        let ty = pair(opt(T::Bool), T::Int);
        let rows = [both(some(yes()), lit(0)), both(w(), lit(0)), both(none(), w()), both(w(), w())];
        for mask in 0..16usize {
            let guarded: Vec<bool> = (0..4).map(|row| mask >> row & 1 == 1).collect();
            agrees_guarded(&ty, &rows, &guarded, 2);
        }
        // Flat: the guards of the rows before the one a case reaches, in order.
        let tree = decide(&Toy, &T::Many(2), &[c(0, vec![]), c(0, vec![]), c(1, vec![])], &[true, false, true], &mut Budget::new()).unwrap();
        let Decision::Switch { branches, default: None, .. } = &tree.decision else { panic!("{tree:?}") };
        assert_eq!(branches[0].then, Decision::Guard { row: 0, fail: Box::new(Decision::Leaf(1)) });
        assert_eq!(branches[1].then, Decision::Guard { row: 2, fail: Box::new(Decision::Fail) }, "its failure is the else");
        assert_eq!(tree.leaves(3), vec![1, 1, 1, 1]);
    }

    /// Rows testing two adjacent fields of a wide case: `w(none, none, _, …)`,
    /// `w(_, none, none, _, …)`, … The tree grows like Fibonacci in the width.
    fn adjacent(n: usize) -> Vec<Pattern> {
        (0..n - 1)
            .map(|i| c(0, (0..n).map(|j| if j == i || j == i + 1 { none() } else { w() }).collect()))
            .collect()
    }

    /// The flat path gives the usefulness walk's answers, in linear time and
    /// outside the budget: a match over 20,001 cases checks with no budget.
    #[test]
    fn a_flat_match_is_checked_by_its_cases_alone() {
        let flat = |cases: &[usize]| -> Vec<Pattern> { cases.iter().map(|&case| c(case, vec![])).collect() };
        let ty = T::Many(4);
        for (cases, reported) in [
            (vec![0, 1, 2, 3], vec![false; 4]),
            (vec![2, 0, 2, 1], vec![false; 4]),
            (vec![3, 1], vec![false; 2]),
            (vec![1, 1, 0, 2, 3, 3], vec![false, true, false, false, true, false]),
            (vec![0, 0], vec![true, false]),
            (vec![0, 1, 0, 2], vec![false; 4]),
        ] {
            let rows = flat(&cases);
            // Unguarded, every other row guarded (#1242), every row guarded.
            for guard in [|_: usize| false, |row: usize| row.is_multiple_of(2), |_: usize| true] {
                let guarded: Vec<bool> = (0..rows.len()).map(guard).collect();
                for witnesses in [true, false] {
                    let fast = check(&Toy, &ty, &rows, &reported, &guarded, witnesses, &mut Budget::with(0, 0)).unwrap();
                    let slow = check_rows(&Toy, &ty, &rows, &reported, &guarded, witnesses, &mut Budget::new()).unwrap();
                    assert_eq!(fast, slow, "{cases:?} {reported:?} {guarded:?}");
                }
                let fast = decide(&Toy, &ty, &rows, &guarded, &mut Budget::with(0, 0)).unwrap();
                assert_eq!(fast, decide_rows(&Toy, &ty, &rows, &guarded, &mut Budget::new()).unwrap(), "{cases:?} {guarded:?}");
            }
        }
        let many: Vec<usize> = (0..20_001).collect();
        let rows = flat(&many);
        let found = check(&Toy, &T::Many(20_001), &rows, &vec![false; rows.len()], &vec![false; rows.len()], true, &mut Budget::with(0, 0)).unwrap();
        assert!(found.exhaustive && found.redundant.is_empty());
        let tree = decide(&Toy, &T::Many(20_001), &rows, &vec![false; rows.len()], &mut Budget::with(0, 0)).unwrap();
        let Decision::Switch { branches, default: None, .. } = &tree.decision else { panic!("one complete switch") };
        assert_eq!(branches.len(), 20_001);
        let found = check(&Toy, &T::Many(20_001), &rows[1..], &vec![false; rows.len() - 1], &vec![false; rows.len() - 1], true, &mut Budget::with(0, 0)).unwrap();
        assert_eq!(found.missing, vec![c(0, vec![])]);
    }

    /// Rows testing each adjacent pair of a wide case for `none, none` and
    /// for `some, some` cost the plain walk 2^n steps (5 million at n = 20);
    /// cut at a row of wildcards, and searching witnesses only where one
    /// exists, a few thousand at n = 32.
    #[test]
    fn a_wide_match_is_checked_in_few_steps() {
        let n = 32;
        let mut rows = Vec::new();
        for i in 0..n - 1 {
            rows.push(c(0, (0..n).map(|j| if j == i || j == i + 1 { none() } else { w() }).collect()));
            rows.push(c(0, (0..n).map(|j| if j == i || j == i + 1 { some(w()) } else { w() }).collect()));
        }
        let ty = T::Wide(n);
        for witnesses in [false, true] {
            let mut budget = Budget::with(10_000, 1_000);
            let found = check(&Toy, &ty, &rows, &vec![false; rows.len()], &vec![false; rows.len()], witnesses, &mut budget).unwrap();
            assert!(found.redundant.is_empty() && !found.exhaustive);
            assert_eq!(found.missing.is_empty(), !witnesses);
        }
        // `none, some, none, some, …` is one of the values no row matches.
        let found = report(&ty, &rows).missing;
        let alternating = c(0, (0..n).map(|j| if j % 2 == 0 { none() } else { some(w()) }).collect());
        assert!(found.contains(&alternating), "{found:?}");
    }

    /// Without sharing the tree of `adjacent(20)` has 43,782 nodes and that
    /// of `adjacent(28)` two million; built once per state, it grows linearly.
    #[test]
    fn equal_subtrees_are_built_once() {
        for n in [16, 20, 28] {
            let mut budget = Budget::with(Budget::STEPS, usize::MAX);
            let tree = decide(&Toy, &T::Wide(n), &adjacent(n), &vec![false; n - 1], &mut budget).unwrap();
            let nodes = usize::MAX - budget.nodes;
            assert!(nodes <= 3 * n + 4, "n={n}: {nodes} nodes");
            assert!(!tree.shared.is_empty(), "n={n}: nothing shared");
        }
        for n in [4, 6, 8] {
            agrees(&T::Wide(n), &adjacent(n), 1);
        }
        let rows = [both(some(yes()), w()), both(w(), none()), both(none(), some(no())), both(w(), w())];
        agrees(&pair(opt(T::Bool), opt(T::Bool)), &rows, 3);
    }

    #[test]
    fn leaves_count_rows_reached_from_several_paths() {
        let ty = pair(opt(T::Bool), opt(T::Bool));
        let rows = [both(some(yes()), w()), both(w(), none()), both(w(), w())];
        let tree = decide(&Toy, &ty, &rows, &vec![false; rows.len()], &mut Budget::new()).unwrap();
        // The test of `second` is reached under `first = some(no)` and under
        // `first = none` with the same rows left: one shared subtree.
        assert_eq!(tree.shared.len(), 1, "{tree:?}");
        assert_eq!(tree.leaves(rows.len()), vec![1, 1, 1, 0], "exhaustive: no path to the else");
        let rows = [both(some(yes()), none()), both(w(), some(w())), both(w(), w())];
        let tree = decide(&Toy, &ty, &rows, &vec![false; rows.len()], &mut Budget::new()).unwrap();
        let leaves = tree.leaves(rows.len());
        assert!(leaves[1] >= 2, "a row several different paths reach: {leaves:?}");
    }
}

#[cfg(test)]
mod array_pattern_tests {
    use super::*;

    struct Arrays;
    impl Signature for Arrays {
        type Ty = bool;
        fn cases(&self, array: &bool) -> Option<usize> { Some(if *array { 6 } else { 2 }) }
        fn fields(&self, array: &bool, case: usize) -> Vec<bool> { if *array { vec![false; case] } else { vec![] } }
    }

    #[test]
    fn array_patterns_length_constructors_preserve_element_tests() {
        // #1601: [] plus a nonempty rest is exhaustive; [] plus [true, ...] is not.
        let span = Span::new(0, 0);
        let mut rows = array_constructors(vec![], None, 5, span).unwrap();
        rows.extend(array_constructors(vec![vec![Pattern::Wild]], Some(1), 5, span).unwrap());
        let flags = vec![false; rows.len()];
        assert!(check(&Arrays, &true, &rows, &flags, &flags, false, &mut Budget::new()).unwrap().covered);
        let yes = Pattern::Case { case: 1, fields: vec![], span };
        let mut rows = array_constructors(vec![], None, 5, span).unwrap();
        rows.extend(array_constructors(vec![vec![yes]], Some(0), 5, span).unwrap());
        let flags = vec![false; rows.len()];
        assert!(!check(&Arrays, &true, &rows, &flags, &flags, false, &mut Budget::new()).unwrap().covered);
        let guarded = vec![true; rows.len()];
        assert!(!check(&Arrays, &true, &rows, &flags, &guarded, false, &mut Budget::new()).unwrap().covered);
    }
}
