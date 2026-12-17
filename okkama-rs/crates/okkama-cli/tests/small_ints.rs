//! #1113: a pure int function also gets a small-int version (no tag checks, no stack maps for its ints); an int
//! leaving the tagged-small range (−2^62..2^62−1), mid-loop or as an argument, restarts the call in the general
//! version, so results, failures and their traces are the general version's. The program runs with the small
//! versions on and off (`SPARROW_CORE_SMALL_INTS=0`), and without the IR's and Sparrow's inlining, so every
//! method is a compiled function of its own.
mod tree;

const PROGRAM: &str = r#"module app v1.0.0;
import "io/stdout" take Stdout;
object M {
    M();
    pow(n is int, acc is int) is int { if n == 0 { acc; } else { self.pow(n - 1, acc * 3); } }
    sum(n is int, acc is int) is int { if n == 0 { acc; } else { self.sum(n - 1, acc + n); } }
    near(x is int) is int { x + 1; }
    neg(x is int) is int { 0 - x - 1; }
    rem(a is int, b is int) is int { a % b; }
    less(a is int, b is int) is bool { a < b; }
}
main() is int {
    let m = M();
    let out = Stdout();
    out.writeln(m.pow(100, 1).string());
    out.writeln(m.pow(10, 1).string());
    out.writeln(m.sum(1000, 4611686018427387000).string());
    out.writeln(m.near(4611686018427387903).string());
    out.writeln(m.near(-4611686018427387905).string());
    out.writeln(m.neg(4611686018427387903).string());
    out.writeln(m.rem(7, -1).string());
    out.writeln(m.rem(-7, 3).string());
    out.writeln(m.rem(100000000000000000000000, 7).string());
    out.writeln(m.less(100000000000000000000000, 7).string());
    out.writeln(m.less(-100000000000000000000000, 7).string());
    out.writeln(m.rem(5, 0).string());
    0;
}
"#;

/// The exact results: 3^100 overflows mid-loop, the sum crosses 2^62 near its end, 2^62 − 1 + 1 and −2^62 − 1 + 1
/// cross the boundary at an argument, −2^62 is still small, `% −1` and a big dividend take the exact paths, a big
/// argument compares, and `% 0` fails with the general version's trace.
const EXPECTED: &str = "515377520732011331036461129765621272702107522001
59049
4611686018427887500
4611686018427387904
-4611686018427387904
-4611686018427387904
0
-1
5
false
true
";

fn run(small: bool) -> (Option<i32>, String, String) {
    run_program(PROGRAM, "ints", small)
}

fn run_program(program: &str, name: &str, small: bool) -> (Option<i32>, String, String) {
    let dir = std::env::temp_dir().join(format!("okkama-small-ints-{name}-{}-{small}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("edge.ok");
    std::fs::write(&file, program).unwrap();
    let output = tree::okkama()
        .current_dir(&dir)
        .args(["run", "edge.ok"])
        .env("OKKAMA_IR_PASSES", "statics,regions,tail-calls,fold,hoist,dce,undef,jumps")
        // Nor does Sparrow inline the small callees into main (#926): each runs as its own compiled code.
        .env("SPARROW_CORE_NO_INLINE", "*")
        .env("SPARROW_CORE_SMALL_INTS", if small { "1" } else { "0" })
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    (output.status.code(), String::from_utf8_lossy(&output.stdout).into_owned(), String::from_utf8_lossy(&output.stderr).into_owned())
}

#[test]
fn small_int_versions_restart_in_the_general_version_past_the_small_range() {
    let small = run(true);
    assert_eq!(small.1, EXPECTED);
    assert_eq!(small.0, Some(1), "{}", small.2);
    assert!(small.2.starts_with("RuntimeError: Modulo by zero"), "{}", small.2);
    assert!(small.2.contains("  at M.rem (edge.ok:9:38)\n  at main (edge.ok:26:17)"), "{}", small.2);
    assert_eq!(run(false), small);
}

/// #1178: functions with floats get small-int versions too. A float loop with an int counter, an int that overflows
/// mid-loop while floats are live (the restart repeats the floats from the entry), and a float that overflows to
/// infinity (a failure at the same instruction and with the same trace as the general version's).
const FLOATS: &str = r#"module app v1.0.0;
import "io/stdout" take Stdout;
object F {
    F();
    escape(cr is float, ci is float, zr is float, zi is float, step is int) is int {
        if step == 200 || zr * zr + zi * zi > 4.0 { step; } else { self.escape(cr, ci, zr * zr - zi * zi + cr, 2.0 * zr * zi + ci, step + 1); }
    }
    grow(x is float, acc is int, n is int) is float {
        if n == 0 || acc < 0 { x; } else { self.grow(x * 1.5 + 0.25, acc * 7, n - 1); }
    }
    blow(x is float, n is int) is float { if n == 0 { x; } else { self.blow(x * x, n - 1); } }
    half(x is float) is float { -x / 2.0; }
}
main() is int {
    let f = F();
    let out = Stdout();
    out.writeln(f.escape(-0.5, 0.25, 0.0, 0.0, 0).string());
    out.writeln(f.escape(0.5, 0.5, 0.0, 0.0, 0).string());
    out.writeln(f.grow(1.0, 1, 30).string());
    out.writeln(f.half(3.0).string());
    out.writeln(f.blow(10.0, 20).string());
    0;
}
"#;

#[test]
fn float_functions_get_small_int_versions_with_the_general_versions_results() {
    let small = run_program(FLOATS, "floats", true);
    assert_eq!(small.0, Some(1), "{}", small.2);
    let lines: Vec<&str> = small.1.lines().collect();
    assert_eq!(lines.len(), 4, "{}", small.1);
    assert_eq!(lines[0], "200", "a point inside the set runs the whole loop");
    assert_eq!(lines[3], "-1.5");
    assert!(small.2.contains("at F.blow"), "the float overflow fails in blow: {}", small.2);
    assert_eq!(run_program(FLOATS, "floats", false), small, "small versions on and off agree");
}

/// #1525: range loops and array reads are in the small-int version. Each program prints what the general version
/// prints: the last element or the sum leaves the small range after 999 turns (the restart repeats them), the
/// elements are big from the start, the array is a view (`append` chain, `slice`) or a trie (`replaced` in a large
/// array; one flattens itself in the middle of the loops that read it, #1526), and the reader is asked for an index or
/// a range it must refuse.
const LOOPS: &str = r#"module app v1.0.0;
import "io/stdout" take Stdout;
object Sum {
    has total is int;
    Sum(:total);
    plus(x is int) is ^Sum { ^total = total + x; }
    total() is int { total; }
}
object L {
    L();
    range(from is int, to is int, start is int) is int {
        let sum = Sum(total: start);
        for from..to -> i { sum = sum.plus(i); }
        sum.total();
    }
    each(a is @int) is int { let sum = Sum(total: 0); for a -> x { sum = sum.plus(x); } sum.total(); }
    indexed(a is @int, to is int) is int { let sum = Sum(total: 0); for 0..to -> i { sum = sum.plus(a[i]); } sum.total(); }
    count(a is @bool, b is @string) is int { let sum = Sum(total: 0); for 0..a.size() -> i { if a[i] { sum = sum.plus(i + b.size()); } } sum.total(); }
    at(a is @int, i is int) is int { a[i + 1 - 1]; }
    from(a is @int, start is int) is int { let sum = Sum(total: 0); for start..a.size() -> i { sum = sum.plus(a[i]); } sum.total(); }
    beside(a is @int, b is @int) is int { let sum = Sum(total: 0); for 0..a.size() -> i { sum = sum.plus(b[i]); } sum.total(); }
    often(a is @int, rounds is int) is int {
        let sum = Sum(total: 0);
        for 0..rounds -> r { for 0..a.size() -> i { sum = sum.plus(a[i]); } }
        sum.total();
    }
}
main() is int {
    let l = L();
    let out = Stdout();
    let big = 4611686018427387903;
    let flat = (0..1000).map() -> n { n * 2; };
    out.writeln(l.range(0, 1000, 0).string(), " ", l.range(-5, 5, 0).string(), " ", l.range(3, 3, 7).string());
    out.writeln(l.range(0, 1000, big - 499499).string(), " ", l.range(0, 1000, big - 499500).string(), " ", l.range(0, 1000, big - 499000).string());
    out.writeln(l.range(big - 3, big, 0).string(), " ", l.range(big - 1, big + 2, 0).string());
    out.writeln(l.each(flat).string(), " ", l.indexed(flat, 1000).string(), " ", l.each([]).string());
    let tail = flat.replaced(999, big + 1);
    out.writeln(l.each(tail).string(), " ", l.indexed(tail, 1000).string(), " ", l.at(tail, 999).string(), " ", l.at(tail, 0).string());
    let bigs = (0..10).map() -> n { big * 1000 + n; };
    out.writeln(l.each(bigs).string(), " ", l.indexed(bigs, 10).string());
    let chain = (0..200).reduce([1, 2, 3]) -> all, n { all + [n]; };
    out.writeln(l.each(chain).string(), " ", l.indexed(chain, 203).string(), " ", l.indexed(chain.slice(100, 203), 103).string());
    let trie = (0..5000).map() -> n { n; }.replaced(7, 1000000).replaced(4999, big + 1).replaced(8, 0);
    out.writeln(l.each(trie).string(), " ", l.indexed(trie, 4999).string(), " ", l.at(trie, 7).string(), " ", l.at(trie, 4999).string());
    out.writeln(l.count([true, false, true], ["a", "b"]).string());
    out.writeln(l.from(flat, 990).string(), " ", l.from(flat, 1000).string(), " ", l.beside([1, 2], flat).string());
    let turning = (0..2000).map() -> n { n; }.replaced(0, 5);
    out.writeln(l.often(turning, 5).string(), " ", l.often(turning, 1).string());
    PROBE
    0;
}
"#;

#[test]
fn range_loops_and_array_reads_in_small_int_versions_agree_with_the_general_version() {
    const OUT: &str = "499500 -5 7
4611686018427387904 4611686018427387903 4611686018427388403
13835058055282163703 13835058055282163709
999000 999000 0
4611686018428384906 4611686018428384906 4611686018427387904 0
46116860184273879030045 46116860184273879030045
19906 19906 15244
4611686018440880390 13492486 1000000 4611686018427387904
6
19890 0 2
9995025 1999005
";
    for (name, probe, failure) in [
        ("past", "out.writeln(l.indexed(flat, 1001).string());", "at L.indexed"),
        ("below", "out.writeln(l.at(flat, -1).string());", "at L.at"),
        ("far", "out.writeln(l.at(flat, big * 4).string());", "at L.at"),
        ("down", "out.writeln(l.range(5, 3, 0).string());", "at L.range"),
        ("negative", "out.writeln(l.from(flat, -1).string());", "at L.from"),
        ("shorter", "out.writeln(l.beside(flat, [1, 2]).string());", "at L.beside"),
        ("trie", "out.writeln(l.indexed(trie, 5001).string());", "at L.indexed"),
    ] {
        let program = LOOPS.replace("PROBE", probe);
        let small = run_program(&program, name, true);
        assert_eq!(run_program(&program, name, false), small, "{name}: small versions on and off agree");
        assert_eq!(small.1, OUT, "{name}: {}", small.2);
        assert_eq!(small.0, Some(1), "{name}: {}", small.2);
        assert!(small.2.contains(failure), "{name}: {}", small.2);
        for edges in ["1", "400"] {
            let tier = format!("1000000,{edges}");
            let entered = run_with(&program, name, &[("SPARROW_CORE_TIER", &tier), ("SPARROW_CORE_PROMOTE_BEHIND", "0")]);
            assert_eq!((entered.0, &entered.1), (small.0, &small.1), "{name}: entered at turn {edges}: {}", entered.2);
            assert!(entered.2.contains(failure), "{name}: {}", entered.2);
        }
    }
}

/// #1527: loops that fill builders, make and read objects and call short methods, a role's among them, are in the
/// small-int version. An int leaves the small range while a builder is half full, in an inlined method, or as a field
/// that was big already; a builder grows past its room, holds floats, flags, strings and objects, and is taken again
/// after a nested one; a loop restarts so often that it is not entered any more; a method fails inside the loop.
const VALUES: &str = r#"module app v1.0.0;
import "io/stdout" take Stdout;
role Shape { area() is int; scaled(by is int) is float; }
object Square does Shape { has side is int; Square(:side); area() is int { side * side; } scaled(by is int) is float { 0.5; } }
object Rect does Shape { has w is int; has h is int; Rect(:w, :h); area() is int { w * h; } scaled(by is int) is float { 1.5; } }
object Share does Shape { has whole is int; has part is int; Share(:whole, :part); area() is int { whole % part; } scaled(by is int) is float { 2.5; } }
object Sum { has total is int; Sum(:total); plus(x is int) is ^Sum { ^total = total + x; } total() is int { total; } }
object Point { has x is int; has y is int; Point(:x, :y); x() is int { x; } y() is int { y; } }
object V {
    V();
    added(a is @int, by is int) is @int { a.map() -> x { x + by; }; }
    odd(a is @int) is @int { a.filter() -> x { x % 2 == 1; }; }
    chained(a is @int, by is int) is int { a.map() -> x { x * by; }.filter() -> x { x % 3 == 0; }.reduce(0) -> all, x { all + x; }; }
    halves(a is @int, f is float) is @float { let i = a.size(); a.map() -> x { if x < i { f; } else { f * 2.0; } }; }
    flags(a is @int) is @bool { a.map() -> x { x % 3 == 0; }; }
    points(a is @int, by is int) is @Point { a.map() -> x { Point(x: x, y: x + by); }; }
    spread(points is @Point) is int { let sum = Sum(total: 0); for points -> p { sum = sum.plus(p.x() - p.y()); } sum.total(); }
    names(a is @int) is @string { a.map() -> x { if x % 2 == 0 { "even"; } else { "odd"; } }; }
    areas(shapes is @Shape, from is int) is int { let sum = Sum(total: from); for shapes -> s { sum = sum.plus(s.area()); } sum.total(); }
    nested(a is @int) is int { let sum = Sum(total: 0); for a -> x { sum = sum.plus(a.map() -> y { y + x; }.size()); } sum.total(); }
}
main() is int {
    let v = V();
    let out = Stdout();
    let big = 4611686018427387903;
    let flat = (0..1000).map() -> n { n; };
    let total = (all is @int) is int { all.reduce(0) -> sum, x { sum + x; }; };
    out.writeln(total(v.added(flat, 1)).string(), " ", total(v.added([], 1)).string(), " ", total(v.added(flat, big - 998)).string(), " ", v.added(flat, big - 998)[999].string());
    out.writeln(total(v.added(flat, big)).string(), " ", total(v.added(flat, big * 2)).string());
    out.writeln(total(v.odd(flat)).string(), " ", total(v.odd(flat.map() -> n { n + big; })).string(), " ", v.odd([2, 4]).size().string());
    out.writeln(v.chained(flat, 2).string(), " ", v.chained(flat, 9223372036854775).string());
    out.writeln(v.halves(flat, 0.25)[999].string(), " ", v.halves(flat, 0.25).size().string(), " ", v.flags(flat)[999].string(), " ", v.flags(flat)[998].string());
    let points = v.points(flat, 7);
    out.writeln(v.spread(points).string(), " ", points[999].y().string(), " ", v.points(flat, big - 10)[999].y().string(), " ", v.spread(v.points(flat, big * 3)).string());
    out.writeln(v.names(flat)[998], " ", v.names(flat)[999], " ", v.names(flat).size().string());
    let shapes is @Shape = flat.map() -> n { if n % 3 == 0 { Square(side: n); } else if n % 3 == 1 { Rect(w: n, h: 2); } else { Share(whole: n, part: 7); } };
    let huge is @Shape = [Square(side: big)];
    let broken is @Shape = [Share(whole: 5, part: 0)];
    out.writeln(v.areas(shapes, 0).string(), " ", v.areas(shapes, big - 1000).string(), " ", v.areas(shapes + huge, 0).string());
    out.writeln(v.nested(flat.slice(0, 50)).string());
    let tail = flat.replaced(999, big);
    out.writeln((0..200).reduce(0) -> all, i { all + v.added(tail, 1)[999]; }.string(), " ", v.added(flat, 1)[999].string());
    out.writeln(v.areas(shapes + broken, 0).string());
    0;
}
"#;

/// Computed apart from Okkama.
const VALUES_OUT: &str = "500500 0 4611686018427387404500 4611686018427387904
4611686018427388402500 9223372036854776305500
250000 2305843009213694201000 0
333666 1538762827024592677575
0.25 1000 true false
-7000 1006 4611686018427388892 -13835058055282163709000
even odd 1000
111610944 4611686018538997847 21267647932558653957237540927742348353
2500
922337203685477580800 1000
";

/// `okkama run` of `program` as it is compiled for use, with `settings` in its environment.
fn run_with(program: &str, name: &str, settings: &[(&str, &str)]) -> (Option<i32>, String, String) {
    let dir = std::env::temp_dir().join(format!("okkama-small-ints-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("edge.ok"), program).unwrap();
    let output = tree::okkama().current_dir(&dir).args(["run", "edge.ok"]).envs(settings.iter().copied()).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    (output.status.code(), String::from_utf8_lossy(&output.stdout).into_owned(), String::from_utf8_lossy(&output.stderr).into_owned())
}

#[test]
fn loops_that_make_values_in_small_int_versions_agree_with_the_general_version() {
    let reference = run_with(VALUES, "values", &[("SPARROW_CORE_SMALL_INTS", "0")]);
    assert_eq!(reference.0, Some(1), "{}", reference.2);
    assert!(reference.2.contains("Modulo by zero") && reference.2.contains("at Share.area"), "{}", reference.2);
    assert_eq!(reference.1, VALUES_OUT, "{}", reference.2);
    for settings in [
        &[][..],
        &[("SPARROW_CORE_SMALL_VALUES", "0")],
        &[("SPARROW_CORE_NO_INLINE", "*")],
        &[("SPARROW_CORE_PLAIN", "*")],
        &[("SPARROW_CORE_SEAL", "late")],
        &[("SPARROW_CORE_RELOADS", "always")],
        &[("SPARROW_CORE_GC_STRESS", "1")],
        &[("SPARROW_CORE_GC_STRESS", "1"), ("SPARROW_CORE_SEAL", "late")],
        &[("SPARROW_CORE_TIER", "2,2")],
        // #1519: each loop is entered from the interpreter: at once, in the middle of its work, where it runs alone, and
        // without a worker. A restart then goes on from what the interpreter left.
        &[("SPARROW_CORE_TIER", "1000000,1")],
        &[("SPARROW_CORE_TIER", "1000000,700"), ("SPARROW_CORE_PROMOTE_BEHIND", "0")],
        &[("SPARROW_CORE_TIER", "1000000,700"), ("SPARROW_CORE_PROMOTE_BEHIND", "0"), ("SPARROW_CORE_GC_STRESS", "1")],
        &[("SPARROW_CORE_TIER", "1000000,1"), ("SPARROW_CORE_GC_STRESS", "1")],
        &[("SPARROW_CORE_TIER", "1000000,30"), ("SPARROW_CORE_PROMOTE_BEHIND", "0"), ("SPARROW_CORE_NO_INLINE", "*")],
        &[("SPARROW_CORE_TIER", "1000000,30"), ("SPARROW_CORE_PROMOTE_BEHIND", "0"), ("SPARROW_CORE_SMALL_INTS", "0")],
    ] {
        assert_eq!(run_with(VALUES, "values", settings), reference, "{settings:?}");
    }
}
