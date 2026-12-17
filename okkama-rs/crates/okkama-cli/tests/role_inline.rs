//! #1528: short methods of a role's few implementers are inlined at a call in a loop, behind a test of the receiver's
//! type. Results, failures and traces are those of the call: the program runs with inlining, without it
//! (`SPARROW_CORE_NO_INLINE=*`) and in a tiered run, which inlines larger methods too.
mod tree;

const PROGRAM: &str = r#"module app v1.0.0;
import "io/stdout" take Stdout;
role Shape { area(k is int) is int; }
object Square does Shape { has side is int; Square(:side); area(k is int) is int { side * side + k; } }
object Rect does Shape { has a, b is int; Rect(:a, :b); area(k is int) is int { a * b + k; } }
object Strip does Shape {
    has width, every is int;
    Strip(:width, :every);
    area(k is int) is int { if k > 3 { width * k % every; } else { 0 - k; } }
}
role Name { text() is string; size() is int; }
object Short does Name { has name is string; Short(:name); text() is string { name; } size() is int { name.length(); } }
object Long does Name { has name is string; has times is int; Long(:name, :times); text() is string { (0..times).map() -> i { name; }.join("-"); } size() is int { self.text().length(); } }
object Sum { has total is int; Sum(:total); plus(x is int) is ^Sum { ^total = total + x; } total() is int { total; } }
object Work {
    Work();
    areas(shapes is @Shape, n is int) is int {
        let sum = Sum(total: 0);
        for 0..n -> i { sum = sum.plus(shapes[i % shapes.size()].area(i)); }
        sum.total();
    }
    names(names is @Name) is int {
        let sum = Sum(total: 0);
        for names -> name { sum = sum.plus(name.size() * 100 + name.text().length()); }
        sum.total();
    }
}
main() is int {
    let work = Work();
    let out = Stdout();
    let big = 4611686018427387904;
    out.writeln(work.areas([Square(side: 3), Rect(a: 2, b: 5), Strip(width: 7, every: 5)], 1000).string());
    out.writeln(work.areas([Square(side: big), Rect(a: big, b: 2)], 100).string());
    out.writeln(work.names([Short(name: "ab"), Long(name: "xyz", times: 4), Short(name: "")]).string());
    out.writeln(work.areas([Square(side: 1), Strip(width: 7, every: 0)], 100).string());
    0;
}
"#;

fn run(name: &str, settings: &[(&str, &str)]) -> (Option<i32>, String, String) {
    let dir = std::env::temp_dir().join(format!("okkama-role-inline-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("roles.ok"), PROGRAM).unwrap();
    let output = tree::okkama()
        .current_dir(&dir)
        .args(["run", "roles.ok"])
        .envs(settings.iter().copied())
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    (output.status.code(), String::from_utf8_lossy(&output.stdout).into_owned(), String::from_utf8_lossy(&output.stderr).into_owned())
}

#[test]
fn inlined_role_methods_agree_with_called_ones() {
    let inlined = run("inlined", &[]);
    let (code, out, errors) = &inlined;
    let shapes: i64 = (0..1000).map(|k| match k % 3 { 0 => 9 + k, 1 => 10 + k, _ if k > 3 => 7 * k % 5, _ => -k }).sum();
    // 50 squares of 2^62 and 50 times 2^63, plus 0 + 1 + … + 99.
    let expected = format!("{shapes}\n1063382396627932698784214250067014456150\n1717\n");
    assert_eq!(*out, expected, "{errors}");
    assert_eq!(*code, Some(1));
    assert!(errors.starts_with("RuntimeError: Modulo by zero"), "{errors}");
    assert!(errors.contains("  at Strip.area (roles.ok:9:"), "{errors}");
    assert!(errors.contains("  at Work.areas (roles.ok:19:"), "{errors}");
    assert_eq!(run("called", &[("SPARROW_CORE_NO_INLINE", "*")]), inlined);
    assert_eq!(run("tiered", &[("SPARROW_CORE_TIER", "2,2")]), inlined);
    assert_eq!(run("interpreted", &[("SPARROW_CORE_INTERPRET", "1")]), inlined);
}
