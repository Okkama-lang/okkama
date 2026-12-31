use std::collections::HashMap;

use super::*;
use crate::lowering::{self, LoadedModule, ModuleLoader};
use crate::syntax::{self, ParseOptions, prune};

/// Модули из памяти: путь импорта → текст.
struct Memory(HashMap<String, String>);

impl ModuleLoader for Memory {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<LoadedModule>, String> {
        let Some(text) = self.0.get(path) else {
            return Ok(None);
        };
        let source = SourceFile::new(format!("/lib/{path}.ok"), text.clone()).unwrap();
        let program =
            syntax::parse(&source, &ParseOptions::default()).map_err(|_| "syntax".to_string())?;
        Ok(Some(LoadedModule {
            id: source.name().to_string(),
            program: prune::strip_test_items(program),
            source,
        }))
    }

    fn folder(&mut self, folder: &str, _importer: &str) -> Option<std::collections::BTreeMap<String, String>> {
        let inside = self.0.keys().filter_map(|path| path.strip_prefix(folder)?.strip_prefix('/'));
        let files = inside.filter(|name| !name.contains('/')).map(|name| (name.to_string(), format!("/lib/{folder}/{name}.ok")));
        Some(files.collect()).filter(|files: &std::collections::BTreeMap<_, _>| !files.is_empty())
    }

    fn read(&mut self, id: &str) -> Option<String> {
        self.0.get(id.strip_prefix("/lib/")?.strip_suffix(".ok")?).cloned()
    }
}

const LIBRARY: &str = r#"module shop/money v1.0.0;

// Amount of money in cents.
object Money {
    has cents is int;
    Money(cents is int) { self.cents = cents; }

    // Sum of two amounts.
    plus(other is Money) is Money { Money(cents + other.cents()); }
    cents() is int { cents; }
}

enum Currency = (euro, dollar);
"#;

const MAIN: &str = r#"module app v1.0.0;
import "shop/money" take Money, Currency;

// A wallet holding its total.
object Wallet {
    has total is Money;
    // Bind the initial total.
    Wallet(total is Money) { self.total = total; }
    // Add an amount to the total.
    add(amount is Money) is Money {
        let sum = total.plus(amount);
        sum;
    }
}

main() is int {
    let wallet = Wallet(Money(5));
    let _kind = Currency.euro;
    return wallet.add(Money(7)).cents();
}
"#;

fn inspect(text: &str) -> Inspection {
    let source = SourceFile::new("/app/main.ok", text).unwrap();
    let mut loader = Memory(HashMap::from([(
        "shop/money".to_string(),
        LIBRARY.to_string(),
    )]));
    lowering::inspect(&source, &mut loader, false)
}

#[test]
fn doc_model_drives_imported_hover_completion_links_and_unsaved_overloads() {
    let library = "module shop/money;\n\n// Public [Money] and [Money.plus].\nobject Money {\n    // Construct an amount.\n    Money() {}\n    // Integer amount; see [Money].\n    //\n    // ```text\n    // [NotALink]\n    // ```\n    plus(value is int = 1) is int { value; }\n    // Text amount.\n    plus(value is string) is string { value; }\n    // Never publish this.\n    hidden secret() is void {}\n}\n// Never publish this type.\nhidden object Secret { Secret() {} }\n";
    let text = "module app;\nimport \"shop/money\" take Money;\nmain() is int { let m = Money(); let _s = m.plus(\"x\"); m.plus(2); }\n";
    let file = SourceFile::new("/app/main.ok", text).unwrap();
    let mut loader = Memory(HashMap::from([("shop/money".into(), library.into())]));
    let inspection = lowering::inspect(&file, &mut loader, false);
    let integer = at(&inspection, text, "plus(2)", 0, 1);
    assert!(integer.hover.contains("Integer amount"), "{}", integer.hover);
    assert!(integer.hover.contains("value is int = 1"));
    assert!(!integer.hover.contains("Text amount"));
    assert!(integer.hover.contains("[Money](okkama-doc:/shop/money#Money)"));
    let string = at(&inspection, text, "plus(\"x\")", 0, 1);
    assert!(string.hover.contains("Text amount"));
    assert!(!string.hover.contains("Integer amount"));
    assert_eq!(integer.definition.as_ref().unwrap().range.start.line, 11);
    let members = inspection.members.get("Money").unwrap();
    let completions: Vec<_> = members.iter().filter(|member| member.label == "plus").collect();
    assert_eq!(completions.len(), 2);
    assert!(completions[0].documentation.contains("Integer amount"));
    assert!(completions[0].documentation.contains("value is int = 1"));
    assert!(completions[1].documentation.contains("Text amount"));
    assert!(!members.iter().any(|member| member.label == "secret"));
    let imported = at(&inspection, text, "take Money", 0, 6);
    assert!(imported.hover.contains("Construct an amount"));
    assert!(!imported.hover.contains("Never publish"));
    let library_file = SourceFile::new("/lib/shop/money.ok", library).unwrap();
    let doc = crate::doc::document(&library_file, &mut loader).unwrap();
    let item = doc.item("Money").unwrap();
    let member = &item.members[1];
    let expected_hover = crate::doc::render::hover(&doc, item, Some(member));
    assert_eq!(integer.hover, expected_hover);
    assert_eq!(completions[0].documentation, expected_hover);
    let page = crate::doc::render::item_markdown(&doc, item, Some(&[member]));
    let prose = member.doc.as_ref().unwrap().markdown();
    assert!(page.contains(&prose));
    assert!(integer.hover.contains(&prose));
    assert!(integer.hover.contains("```text\n[NotALink]\n```"));
    assert!(page.contains("Integer amount; see [Money](okkama-doc:/shop/money#Money)."));
    loader.0.insert("shop/money".into(), library.replace("Integer amount", "Updated buffer"));
    let updated = lowering::inspect(&file, &mut loader, false);
    let hover = &at(&updated, text, "plus(2)", 0, 1).hover;
    assert!(hover.contains("Updated buffer"), "{hover}");
    assert!(!hover.contains("Integer amount"));
}

#[test]
fn doc_links_use_import_scopes_explicit_modules_and_warning_ranges() {
    let text = "module app;\r\nimport \"shop/money\" as cash;\r\n\r\n// See [cash.Money], [shop/money.Money.plus], [Money], [shop/money.Nope].\r\n//\r\n// ~~~\r\n// [NotALink]\r\n// ~~~\r\n\r\nobject Public {}\r\n";
    let inspection = inspect(text);
    let warnings: Vec<_> = inspection.diagnostics.iter().filter(|d| d.code.as_deref() == Some("unresolved-doc-link")).collect();
    assert_eq!(warnings.len(), 2, "{:?}", inspection.diagnostics);
    for warning in warnings {
        assert_eq!(warning.severity, Severity::Warning);
        let range = LineIndex::new(text);
        let span = Span::new(range.offset(warning.range.start), range.offset(warning.range.end));
        assert!(["[Money]", "[shop/money.Nope]"].contains(&&text[span.range()]));
    }
}

#[test]
fn doc_model_selects_role_and_constructor_overloads_and_filters_hidden_globals() {
    let text = "module app;\nrole Reading {\n    // Integer role action.\n    read(x is int) is int;\n    // Text role action.\n    read(x is string) is string;\n}\nobject Reader does Reading {\n    // Empty reader.\n    Reader() {}\n    // Reader from a number.\n    Reader(x is int) {}\n    read(x is int) is int { x; }\n    read(x is string) is string { x; }\n}\n// Hidden documentation.\nhidden object Secret { Secret() {} }\nmain() is int {\n    let reader is Reading = Reader(1);\n    let _text = reader.read(\"x\");\n    reader.read(2);\n}\n";
    let inspection = inspect(text);
    assert!(inspection.parsed);
    assert!(!inspection.diagnostics.iter().any(|diagnostic| diagnostic.severity == Severity::Error), "{:?}", inspection.diagnostics);
    let integer = &at(&inspection, text, "read(2)", 0, 1).hover;
    assert!(integer.contains("Integer role action"), "{integer}");
    assert!(!integer.contains("Text role action"));
    let string = &at(&inspection, text, "read(\"x\")", 0, 1).hover;
    assert!(string.contains("Text role action"), "{string}");
    assert!(!string.contains("Integer role action"));
    let constructor = &at(&inspection, text, "Reader(1)", 0, 1).hover;
    assert!(constructor.contains("Reader from a number"), "{constructor}");
    assert!(!constructor.contains("Empty reader"));
    let completions = &inspection.members["Reading"];
    assert!(completions[0].documentation.contains("Integer role action"));
    assert!(completions[1].documentation.contains("Text role action"));
    assert!(!inspection.globals.iter().any(|item| item.label == "Secret"));
}

/// Символ на `occurrence`-м вхождении `needle` (смещение `shift` внутри).
fn at<'a>(
    inspection: &'a Inspection,
    text: &str,
    needle: &str,
    occurrence: usize,
    shift: u32,
) -> &'a Symbol {
    let start = text.match_indices(needle).nth(occurrence).unwrap().0 as u32;
    inspection
        .symbol_at(start + shift)
        .unwrap_or_else(|| panic!("no symbol at {needle:?}#{occurrence}"))
}

#[test]
fn line_index_counts_utf16_units() {
    let text = "ab\nжё🙂x\n";
    let lines = LineIndex::new(text);
    let x = text.find('x').unwrap() as u32;
    assert_eq!(
        lines.position(x),
        Position {
            line: 1,
            character: 4
        }
    );
    assert_eq!(
        lines.offset(Position {
            line: 1,
            character: 4
        }),
        x
    );
    assert_eq!(
        lines.offset(Position {
            line: 0,
            character: 99
        }),
        2
    );
    assert_eq!(
        lines.position(text.len() as u32),
        Position {
            line: 2,
            character: 0
        }
    );
}

#[test]
fn doc_comments_are_the_lines_right_above() {
    let source = SourceFile::new(
        "x.ok",
        "// one\n//   two\nobject A {}\n\n// far\n\nobject B {}\n",
    )
    .unwrap();
    assert_eq!(
        doc_comment(&source, source.text().find("object A").unwrap() as u32),
        "one\n  two"
    );
    assert_eq!(
        doc_comment(&source, source.text().find("object B").unwrap() as u32),
        ""
    );
}

#[test]
fn a_clean_program_has_no_diagnostics_and_an_outline() {
    let inspection = inspect(MAIN);
    assert!(inspection.parsed);
    assert!(
        inspection.diagnostics.is_empty(),
        "{:?}",
        inspection.diagnostics
    );
    let names: Vec<&str> = inspection
        .outline
        .iter()
        .map(|item| item.name.as_str())
        .collect();
    assert_eq!(names, ["Wallet", "main"]);
    let members: Vec<&str> = inspection.outline[0]
        .children
        .iter()
        .map(|item| item.name.as_str())
        .collect();
    assert_eq!(members, ["total", "Wallet", "add"]);
}

/// #1267: an index or a key fallback that throws inspects like any expression: no diagnostics, the local has the
/// element's type, and the names inside the thrown value resolve.
#[test]
fn an_index_fallback_that_throws_inspects() {
    let text = r#"module app v1.0.0;

// A lookup that found nothing.
enum Missing is Error = (
    // The key that was not there.
    key(name is string)
);

main() is int {
    let prices = ["apple": 3];
    let wanted = "apple";
    let price = prices[wanted] else throw Missing.key(wanted);
    price;
}
"#;
    let inspection = inspect(text);
    assert!(inspection.parsed);
    assert!(inspection.diagnostics.is_empty(), "{:?}", inspection.diagnostics);
    let price = at(&inspection, text, "price;", 0, 1);
    assert!(price.hover.contains("let price is int"), "{}", price.hover);
    let wanted = at(&inspection, text, "wanted);", 0, 1);
    assert!(wanted.hover.contains("let wanted is string"), "{}", wanted.hover);
}

#[test]
fn locals_hover_with_their_type_and_lead_to_their_binding() {
    let inspection = inspect(MAIN);
    let symbol = at(&inspection, MAIN, "sum;", 0, 1);
    assert!(
        symbol.hover.contains("let sum is Money"),
        "{}",
        symbol.hover
    );
    let definition = symbol.definition.as_ref().unwrap();
    assert_eq!(definition.path, "/app/main.ok");
    assert_eq!(
        definition.range.start,
        Position {
            line: 10,
            character: 12
        }
    );
}

/// #1604: the name of `if let` is a local of the payload type, defined at the name, renamed in its block.
#[test]
fn an_if_let_name_hovers_with_the_payload_type() {
    let text = "module app v1.0.0;\n\nmain() is int {\n    let found is Maybe<string> = Maybe.some(\"a\");\n    if let word = found {\n        let _n = word.length();\n    }\n    0;\n}\n";
    let inspection = inspect(text);
    let symbol = at(&inspection, text, "word.length", 0, 1);
    assert!(symbol.hover.contains("string"), "{}", symbol.hover);
    assert!(symbol.local);
    let definition = symbol.definition.as_ref().unwrap();
    assert_eq!(definition.range.start, Position { line: 4, character: 11 });
}

#[test]
fn methods_of_imported_objects_show_signature_and_doc() {
    let inspection = inspect(MAIN);
    let symbol = at(&inspection, MAIN, "plus", 0, 2);
    assert!(
        symbol.hover.contains("Money.plus(other is Money) is Money"),
        "{}",
        symbol.hover
    );
    assert!(
        symbol.hover.contains("Sum of two amounts."),
        "{}",
        symbol.hover
    );
    let definition = symbol.definition.as_ref().unwrap();
    assert_eq!(definition.path, "/lib/shop/money.ok");
    assert_eq!(
        definition.range.start,
        Position {
            line: 8,
            character: 4
        }
    );
}

#[test]
fn constructors_fields_enum_cases_and_types_resolve() {
    let inspection = inspect(MAIN);
    let ctor = at(&inspection, MAIN, "Money(5)", 0, 1);
    assert!(ctor.hover.contains("Money(cents is int)"), "{}", ctor.hover);
    assert_eq!(ctor.definition.as_ref().unwrap().range.start.line, 5);

    let field = at(&inspection, MAIN, "total.plus", 0, 1);
    assert!(
        field.hover.contains("has total is Money"),
        "{}",
        field.hover
    );
    assert_eq!(
        field.definition.as_ref().unwrap().range.start,
        Position {
            line: 5,
            character: 8
        }
    );

    let case = at(&inspection, MAIN, "euro", 0, 1);
    assert!(case.hover.contains("Currency.euro"), "{}", case.hover);
    assert_eq!(
        case.definition.as_ref().unwrap().range.start,
        Position {
            line: 12,
            character: 17
        }
    );

    let taken = at(&inspection, MAIN, "Money, Currency", 0, 1);
    assert!(taken.hover.contains("object Money"), "{}", taken.hover);
    assert!(
        taken.hover.contains("plus(other is Money) is Money"),
        "{}",
        taken.hover
    );
    assert!(
        taken.hover.contains("Amount of money in cents."),
        "{}",
        taken.hover
    );
    assert_eq!(
        taken.definition.as_ref().unwrap().path,
        "/lib/shop/money.ok"
    );

    let chained = at(&inspection, MAIN, "cents()", 0, 1);
    assert!(
        chained.hover.contains("Money.cents() is int"),
        "{}",
        chained.hover
    );
}

#[test]
fn errors_keep_the_index_and_point_at_their_span() {
    let text = MAIN.replace(
        "let _kind = Currency.euro;",
        "let _kind is string = Currency.euro;",
    );
    let inspection = inspect(&text);
    assert_eq!(
        inspection.diagnostics.len(),
        1,
        "{:?}",
        inspection.diagnostics
    );
    let error = &inspection.diagnostics[0];
    assert_eq!(error.severity, Severity::Error);
    assert_eq!(error.range.start.line, 17);
    assert!(
        at(&inspection, &text, "plus", 0, 1)
            .hover
            .contains("Money.plus")
    );
}

#[test]
fn syntax_errors_are_reported_without_symbols() {
    let inspection = inspect("module app v1.0.0;\nmain() is int { let = 1; }\n");
    assert!(!inspection.parsed);
    assert_eq!(inspection.diagnostics.len(), 1);
    assert_eq!(inspection.diagnostics[0].range.start.line, 1);
    assert!(inspection.symbols.is_empty());
}

#[test]
fn missing_imports_are_reported_on_the_import() {
    let inspection =
        inspect("module app v1.0.0;\nimport \"nowhere\" take X;\nmain() is int { return 0; }\n");
    assert_eq!(
        inspection.diagnostics.len(),
        1,
        "{:?}",
        inspection.diagnostics
    );
    assert_eq!(inspection.diagnostics[0].range.start.line, 1);
}

fn lints(text: &str) -> Vec<(String, u32)> {
    inspect(text)
        .diagnostics
        .iter()
        .filter_map(|found| {
            found
                .code
                .clone()
                .map(|code| (code, found.range.start.line))
        })
        .collect()
}

#[test]
fn lint_reports_unused_imports_lets_hidden_actions_and_unreachable_code() {
    let text = r#"module app v1.0.0;
import "shop/money" take Money, Currency;

object Box {
    has value is int;
    Box(value is int) { self.value = value; }
    get() is int {
        let spare = 1;
        let _kept = 2;
        return value;
        value;
    }
    hidden helper() is int { 1; }
}

main() is int {
    return Box(1).get();
}
"#;
    let found = lints(text);
    assert_eq!(
        found,
        [
            ("unused-import".to_string(), 1),
            ("unused-import".to_string(), 1),
            ("unused-let".to_string(), 7),
            ("unreachable".to_string(), 10),
            ("unused-hidden".to_string(), 12),
            ("missing-docs".to_string(), 3),
            ("missing-docs".to_string(), 5),
            ("missing-docs".to_string(), 6),
        ],
        "{found:?}"
    );
    let diagnostics = inspect(text).diagnostics;
    assert!(
        diagnostics
            .iter()
            .filter(|found| found.code.is_some() && found.code.as_deref() != Some("missing-docs"))
            .all(|found| found.unnecessary)
    );
}

#[test]
fn lint_accepts_used_names_closures_and_snake_case() {
    let text = r#"module app v1.0.0;
import "shop/money" take Money;

object Box {
    has total is Money;
    Box(total is Money) { self.total = total; }
    sum(amounts is @int) is int {
        let base = 1;
        let all is @int = amounts.map() -> amount { amount + base + self.helper(); };
        all.size();
    }
    hidden helper() is int { 1; }
}

main() is int {
    let camelName = 1;
    return Box(Money(camelName)).sum([1]);
}
"#;
    assert_eq!(lints(text), [("snake-case".to_string(), 15), ("missing-docs".to_string(), 3), ("missing-docs".to_string(), 5), ("missing-docs".to_string(), 6)]);
}

#[test]
fn lint_reports_hidden_errors_thrown_by_public_actions() {
    let text = r#"module app v1.0.0;
hidden enum Inner is Error = (broken(code is int));

object Service {
    Service();
    run(n is int) is int {
        confirm n > 0 else throw Inner.broken(n);
        n;
    }
}

main() is int {
    Service().run(1);
}
"#;
    assert_eq!(lints(text), [("hidden-error".to_string(), 6), ("missing-docs".to_string(), 3), ("missing-docs".to_string(), 4), ("missing-docs".to_string(), 5)]);
}

#[test]
fn lint_reports_non_exhaustive_matches_over_plain_enums() {
    let text = r#"module app v1.0.0;
enum Stage = (created, authorized, captured);

main() is int {
    let stage = Stage.created;
    match stage {
        case Stage.created { stage; }
        case Stage.authorized { stage; }
    }
    match stage {
        case Stage.created { stage; }
        else { stage; }
    }
    match stage {
        case Stage.created, Stage.authorized { stage; }
        case Stage.captured { stage; }
    }
    0;
}
"#;
    assert_eq!(lints(text), [("non-exhaustive-match".to_string(), 5), ("missing-docs".to_string(), 1), ("missing-docs".to_string(), 1), ("missing-docs".to_string(), 1), ("missing-docs".to_string(), 1)]);
    let diagnostics = inspect(text).diagnostics;
    assert!(diagnostics[0].message.contains("does not handle captured"));
}

/// `accessor` findings of `text` (in test mode when asked): line, column of the start, end column, message.
fn accessors(text: &str, test_mode: bool) -> Vec<(u32, u32, u32, String)> {
    let source = SourceFile::new("/app/main.ok", text).unwrap();
    let mut loader = Memory(HashMap::from([("shop/money".to_string(), LIBRARY.to_string())]));
    let inspection = lowering::inspect(&source, &mut loader, test_mode);
    let errors: Vec<_> = inspection.diagnostics.iter().filter(|found| found.severity == Severity::Error).collect();
    assert!(errors.is_empty(), "the example must compile: {errors:?}");
    inspection
        .diagnostics
        .iter()
        .filter(|found| found.code.as_deref() == Some("accessor"))
        .map(|found| {
            assert_eq!(found.severity, Severity::Note);
            assert!(!found.unnecessary);
            assert_eq!(found.range.start.line, found.range.end.line);
            (found.range.start.line, found.range.start.character, found.range.end.character, found.message.clone())
        })
        .collect()
}

/// #1195: the words `okkama lint` prints and the playground's `severity`; a note is the third.
#[test]
fn severities_have_their_words() {
    let words = [Severity::Error, Severity::Warning, Severity::Note].map(Severity::as_str);
    assert_eq!(words, ["error", "warning", "note"]);
}

/// #1195 (style guide 1.2): a public action of a public object whose body only returns one of its fields, written
/// bare or through `self`, with `return` or without, documented or not, in a generic object, or returned as a role.
/// One finding per action, on its name.
#[test]
fn lint_reports_accessors() {
    let text = r#"module app v1.0.0;
import "shop/money" take Money;

role Priced {
    cost() is int;
}

object Line does Priced {
    has price, count is int;
    has name is string;
    has money is Money;
    Line(:price, :count, :name, :money);
    price() is int { price; }
    count() is int { self.count; }
    // The line's name.
    name() is string { return name; }
    money() is Money {
        money;
    }
    cost() is int { price * count; }
}

object Holder<T> {
    has item is T;
    Holder(:item);
    item() is T { item; }
}

object Shelf {
    has line is Line;
    Shelf(:line);
    priced() is Priced { line; }
}

main() is int {
    let line = Line(price: 2, count: 3, name: "tea", money: Money(5));
    line.price() + line.count() + line.cost() + Holder(item: 1).item() + Shelf(line: line).priced().cost()
        + line.name().length();
}
"#;
    let found = accessors(text, false);
    let places: Vec<_> = found.iter().map(|(line, start, end, _)| (*line, *start, *end)).collect();
    assert_eq!(places, [(12, 4, 9), (13, 4, 9), (15, 4, 8), (16, 4, 9), (25, 4, 8), (31, 4, 10)], "{found:?}");
    assert_eq!(
        found[0].3,
        "action `price` of `Line` returns its stored field `price`. Does the caller need the promised value, or is it \
         making a decision that belongs to `Line`? A semantic query can legitimately return a stored value (style guide 1.2)"
    );
    assert!(found[1].3.contains("`count` of `Line` returns its stored field `count`"), "{found:?}");
    assert!(found[4].3.contains("`item` of `Holder` returns its stored field `item`"), "{found:?}");
    assert!(found[5].3.contains("`priced` of `Shelf` returns its stored field `line`"), "{found:?}");
}

/// #1634: keyed actions are named as the source spells them, `get(=> "email")`, never by the internal
/// `get$key$N`, in `accessor`, `unused-hidden` and `hidden-error`; a constant key reads as the constant. The
/// finding stays on the action's name, and ordinary overloads keep their plain name.
#[test]
fn lint_names_keyed_actions_as_the_source_spells_them() {
    let text = r#"module app v1.0.0;
const PHONE = "phone";
enum Field = (email, phone);
hidden enum Inner is Error = (broken(code is int));

object User {
    has email, phone is string;
    User(:email, :phone);
    get(=> "email") is string { email; }
    get(=> PHONE) is string { self.phone; }
    hidden probe(=> Field.email) is int { 1; }
    check(=> 7, n is int) is int {
        confirm n > 0 else throw Inner.broken(n);
        n;
    }
    size(n is int) is int { n; }
    size(s is string) is int { s.length(); }
}

main() is int {
    let user = User(email: "a@b", phone: "1");
    user.get(=> "email").length() + user.get(=> "phone").length() + user.check(=> 7, 1) + user.size(1) + user.size("x");
}
"#;
    let found = accessors(text, false);
    let places: Vec<_> = found.iter().map(|(line, start, end, _)| (*line, *start, *end)).collect();
    assert_eq!(places, [(8, 4, 7), (9, 4, 7)], "{found:?}");
    assert!(found[0].3.starts_with("action `get(=> \"email\")` of `User` returns its stored field `email`"), "{found:?}");
    assert!(found[1].3.starts_with("action `get(=> PHONE)` of `User` returns its stored field `phone`"), "{found:?}");
    let source = SourceFile::new("/app/main.ok", text).unwrap();
    let mut loader = Memory(HashMap::from([("shop/money".to_string(), LIBRARY.to_string())]));
    let inspection = lowering::inspect(&source, &mut loader, false);
    let message = |code: &str| {
        let found: Vec<_> = inspection.diagnostics.iter().filter(|found| found.code.as_deref() == Some(code)).collect();
        assert_eq!(found.len(), 1, "{code}: {:?}", inspection.diagnostics);
        (found[0].range.start.line, found[0].range.start.character, found[0].message.clone())
    };
    assert_eq!(message("unused-hidden"), (10, 11, "hidden action `probe(=> Field.email)` of `User` is never called".to_string()));
    let (line, _, hidden_error) = message("hidden-error");
    assert_eq!(line, 12);
    assert!(hidden_error.contains("public action `check(=> 7)` throws hidden error `Inner`"), "{hidden_error}");
    assert!(inspection.diagnostics.iter().all(|found| !found.message.contains("$key$")), "{:?}", inspection.diagnostics);
}

/// #1195: what `accessor` leaves alone. A computed answer, a call on a field, a parameter or a local, an action
/// with parameters, a hidden action, an action of a hidden object, an async action, a successor, a void action,
/// a `once let`, constructors, a cap, `main`, tests, a role's fake (test code), and an action that answers a
/// role the object does (a composite's leaf, a decorator chain's base, a fixed clock: the role asks), and
/// `string() is string`, the language's text conversion.
#[test]
fn lint_accepts_actions_that_are_not_accessors() {
    let text = r#"module app v1.0.0;

role Counter {
    count() is int;
    fake {
        has kept is int = 3;
        count() is int { kept; }
        stored() is int { kept; }
    }
}

role Labelled {
    label() is string;
}

object Tab does Labelled {
    has total is int;
    has label is string;
    Tab(:total, :label);
    doubled() is int { total * 2; }
    text() is string { label.string(); }
    size() is int { label.length(); }
    label() is string { label; }
    string() is string { label; }
    echo(total is int) is int { total; }
    stored(unit is int) is int { total; }
    hidden kept() is int { total; }
    async later() is int { total; }
    ordered(price is int) is ^Tab { ^total = total + price; }
    noted() is void { total; }
    cached() is int {
        once let value = total;
        value;
    }
    first() is int {
        let local = self.kept();
        local;
    }
    logged() is int {
        self.kept();
        total;
    }
    shows Card {
        total is int { total; }
    }
    test "tab" {
        test.is(Tab(total: 1, label: "a").doubled() + Counter.fake().count(), 5);
    }
}

hidden object Secret {
    has code is int;
    Secret(:code);
    code() is int { code; }
}

main() is int {
    let tab = Tab(total: 1, label: "a").ordered(2);
    let card is Tab::Card = tab::Card;
    tab.doubled() + tab.text().length() + tab.size() + tab.label().length() + tab.string().length() + tab.echo(1) + tab.stored(1) + tab.cached() + tab.first()
        + tab.logged() + card::total + Secret(code: 1).code();
}
"#;
    for test_mode in [false, true] {
        assert_eq!(accessors(text, test_mode), [], "test mode {test_mode}");
    }
}

/// Дополнения в позиции после `marker` в `edited` по проверке `MAIN`.
fn complete_after(edited: &str, marker: &str) -> Vec<String> {
    let inspection = inspect(MAIN);
    let offset = (edited.find(marker).unwrap() + marker.len()) as u32;
    let mut labels: Vec<String> = inspection
        .complete(MAIN, edited, offset)
        .into_iter()
        .map(|completion| completion.label)
        .collect();
    labels.sort();
    labels.dedup();
    labels
}

#[test]
fn members_of_locals_and_call_results_complete_while_the_text_does_not_parse() {
    let edited = MAIN.replace("        sum;\n", "        sum.\n");
    assert_eq!(complete_after(&edited, "        sum."), ["cents", "plus"]);
    let chained = MAIN.replace("total.plus(amount);", "total.plus(amount).");
    assert_eq!(
        complete_after(&chained, "total.plus(amount)."),
        ["cents", "plus"]
    );
}

#[test]
fn interpolation_keeps_completions_and_call_boundaries_while_typing() {
    let edited = MAIN.replace("        sum;\n", "        `row: {sum.}`;\n");
    assert_eq!(complete_after(&edited, "{sum."), ["cents", "plus"]);
    let literal = MAIN.replace("        sum;\n", "        `{sum.cents():06}`.\n");
    assert!(complete_after(&literal, "06}`.").iter().any(|name| name == "length"));

    assert_eq!(active_at("`{b.size(label: ").0, "size(label is string) is int");
    assert_eq!(active_at("b.action(`{b.size(width: 2):06}, {3}`, ").1, 1);
    assert_eq!(argument_names_at("b.action(name: `{b.size(width: 2)}`, "), ["zip:"]);
}

#[test]
fn self_enum_strings_and_take_lists_complete() {
    let with_self = MAIN.replace("        sum;\n", "        self.\n");
    assert_eq!(complete_after(&with_self, "self."), ["add", "total"]);
    let with_enum = MAIN.replace("Currency.euro;", "Currency.;");
    assert_eq!(complete_after(&with_enum, "Currency."), ["dollar", "euro"]);
    let with_string = MAIN.replace("        sum;\n", "        \"x\".\n");
    let labels = complete_after(&with_string, "\"x\".");
    assert!(
        labels.contains(&"split".to_string()) && labels.contains(&"length".to_string()),
        "{labels:?}"
    );
    let take = MAIN.replace("take Money, Currency;", "take ");
    assert_eq!(complete_after(&take, "take "), ["Currency", "Money"]);
}

#[test]
fn plain_names_are_locals_fields_types_and_keywords_in_scope() {
    let edited = MAIN.replace("        sum;\n", "        s\n");
    let labels = complete_after(&edited, "        s");
    for expected in ["amount", "sum", "total", "self", "Money", "Wallet", "let"] {
        assert!(
            labels.contains(&expected.to_string()),
            "{expected} missing in {labels:?}"
        );
    }
    assert!(
        !labels.contains(&"wallet".to_string()),
        "main's local leaked: {labels:?}"
    );
}

#[test]
fn signature_help_names_the_active_parameter() {
    let inspection = inspect(MAIN);
    let edited = MAIN.replace("Wallet(Money(5))", "Wallet(Money(5), ");
    let offset = (edited.find("Wallet(Money(5), ").unwrap() + "Wallet(Money(5), ".len()) as u32;
    let (label, params, active) = inspection.signature(MAIN, &edited, offset).unwrap();
    assert_eq!(label, "Wallet(total is Money)");
    assert_eq!(params, ["total is Money"]);
    assert_eq!(active, 1);
}

#[test]
fn freshly_typed_receivers_resolve_by_name_and_through_calls() {
    let typed = MAIN.replace(
        "        sum;\n",
        "        let fresh = amount;\n        amount.\n",
    );
    assert_eq!(complete_after(&typed, "        amount."), ["cents", "plus"]);
    let chain = MAIN.replace("        sum;\n", "        Money(1).plus(amount).\n");
    assert_eq!(complete_after(&chain, "plus(amount)."), ["cents", "plus"]);
    let field = MAIN.replace("        sum;\n", "        total.\n");
    assert_eq!(complete_after(&field, "        total."), ["cents", "plus"]);
}

#[test]
fn std_paths_are_not_unused_imports() {
    // Загрузчик из памяти ищет `std.shop.money` там же, где обычный импорт.
    let text = r#"module app v1.0.0;

main() is int {
    let wallet = std.shop.money.Money(7);
    let kind is std.shop.money.Currency = std.shop.money.Currency.euro;
    return wallet.cents();
}
"#;
    let found = lints(text);
    assert!(
        !found.iter().any(|(code, _)| code == "unused-import"),
        "{found:?}"
    );
    let errors: Vec<_> = inspect(text)
        .diagnostics
        .into_iter()
        .filter(|found| found.code.is_none())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

const NAMED: &str = r#"module app v1.0.0;

object Box {
    Box();
    action(name is string, zip is int) is void {}
    send(subject is string, copies is int = 1, zip is int = 0) is void {}
    size(width is int) is int { width; }
    size(label is string) is int { 0; }
    many(values is ...string) is void {}
}

main() is int {
    let b = Box();
    b.action(name: "x", zip: 1);
    let text = "abc";
    return b.size(width: 1) + text.size();
}
"#;

/// `NAMED`, где вызов `b.action(name: "x", zip: 1)` заменён на `call`; курсор — в конце `call`.
fn named_at(call: &str) -> (Inspection, String, u32) {
    let edited = NAMED.replace("b.action(name: \"x\", zip: 1);", call);
    let offset = (edited.find(call).unwrap() + call.len()) as u32;
    (inspect(NAMED), edited, offset)
}

fn active_at(call: &str) -> (String, usize) {
    let (inspection, edited, offset) = named_at(call);
    let (label, _, active) = inspection.signature(NAMED, &edited, offset).unwrap();
    (label, active)
}

fn argument_names_at(call: &str) -> Vec<String> {
    let (inspection, edited, offset) = named_at(call);
    inspection
        .argument_names(NAMED, &edited, offset)
        .into_iter()
        .map(|found| found.label)
        .collect()
}

#[test]
fn signature_help_follows_argument_names() {
    assert_eq!(active_at("b.action(\"x\", ").1, 1);
    assert_eq!(active_at("b.action(zip: ").1, 1);
    assert_eq!(active_at("b.action(zip: 1, ").1, 0);
    assert_eq!(active_at("b.action(zip: 1, name: \"x\"").1, 0);
    assert_eq!(active_at("b.action(name: \"x\", zi").1, 1);
    // Overloads by type (#1005): the named argument picks the signature before its value is typed.
    assert_eq!(active_at("b.size(label: ").0, "size(label is string) is int");
    assert_eq!(active_at("b.size(width: ").0, "size(width is int) is int");
}

#[test]
fn argument_names_complete_unnamed_parameters() {
    assert_eq!(argument_names_at("b.action("), ["name:", "zip:"]);
    assert_eq!(argument_names_at("b.action(zip: 1, "), ["name:"]);
    assert_eq!(argument_names_at("b.action(zip: 1, na"), ["name:"]);
    let (inspection, edited, offset) = named_at("b.action(");
    let first = inspection.complete(NAMED, &edited, offset).remove(0);
    assert_eq!(
        (first.kind, first.insert.as_str()),
        (CompletionKind::Argument, "name: ")
    );
    assert_eq!(first.detail, "string");
}

#[test]
fn positional_prefix_leaves_only_unbound_names() {
    assert_eq!(argument_names_at("b.action(\"x\", "), ["zip:"]);
    assert_eq!(argument_names_at("b.send(\"x\", "), ["copies:", "zip:"]);
    assert_eq!(argument_names_at("b.send(\"x\", :zip, "), ["copies:"]);
    assert_eq!(active_at("b.send(\"x\", :zip").1, 2);
    assert_eq!(active_at("b.send(\"x\", zip: 2, ").1, 1);
}

#[test]
fn argument_names_are_not_offered_where_names_are_rejected() {
    assert!(argument_names_at("b.action(\"x\", :zip, ").is_empty());
    // Значение аргумента, а не его начало.
    assert!(argument_names_at("b.action(zip: ").is_empty());
    // Variadic-хвост и встроенные действия — только позиционные.
    assert!(argument_names_at("b.many(").is_empty());
    assert!(argument_names_at("\"abc\".size(").is_empty());
    // Объявление параметров, а не вызов.
    let edited = NAMED.replace(
        "    many(values is ...string) is void {}\n",
        "    action(\n",
    );
    let offset = (edited.find("    action(\n").unwrap() + "    action(".len()) as u32;
    assert!(
        inspect(NAMED)
            .argument_names(NAMED, &edited, offset)
            .is_empty()
    );
}

#[test]
fn a_fresh_name_is_not_taken_for_the_checked_name_it_replaced() {
    // `bb` начинается там же, где в проверенном тексте стоял `b`: это не `b`.
    let (inspection, edited, offset) = named_at("bb.");
    let labels: Vec<String> = inspection
        .complete(NAMED, &edited, offset)
        .into_iter()
        .map(|found| found.label)
        .collect();
    assert!(!labels.contains(&"action".to_string()), "{labels:?}");
    assert!(
        inspection
            .signature(NAMED, &named_at("bb.action(").1, named_at("bb.action(").2)
            .is_none()
    );
}

/// A file with two syntax errors: both reach the editor, coded `syntax`,
/// with the outline of the declarations that parsed (#47).
#[test]
fn syntax_errors_are_all_reported_with_the_outline_of_the_rest() {
    let text = "module app v1.0.0;\n\nobject Broken {\n    has a is int;\n    Broken(:a);\n    value() is int { a +; }\n}\n\nobject Kept {\n    has b is int;\n    Kept(:b);\n}\n\nmain() is int {\n    let = 1;\n}\n";
    let inspection = inspect(text);
    let errors: Vec<_> = inspection.diagnostics.iter().filter(|d| d.severity == Severity::Error).collect();
    let lines: Vec<u32> = errors.iter().map(|d| d.range.start.line).collect();
    assert_eq!(lines, [5, 14], "{:?}", inspection.diagnostics);
    assert!(errors.iter().all(|d| d.code.as_deref() == Some("syntax")));
    // The rest are findings of the declaration that parsed (#1641).
    assert!(inspection.diagnostics.iter().all(|d| [5, 14].contains(&d.range.start.line) || (8..12).contains(&d.range.start.line)));
    assert!(!inspection.parsed);
    let names: Vec<&str> = inspection.outline.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["Kept"]);
}

/// Positions in every encoding over the hard cases (#48): Cyrillic, emoji
/// (a UTF-16 surrogate pair), combining marks, tabs, LF and CRLF, the end of
/// the file. Every character boundary round-trips byte → position → byte.
#[test]
fn positions_round_trip_in_every_encoding() {
    use crate::ide::{Encoding, LineIndex, Position};
    let text = "привет\tмир\r\n😀 e\u{301}x\n\r\nlast";
    for encoding in [Encoding::Utf8, Encoding::Utf16, Encoding::Utf32] {
        let lines = LineIndex::with_encoding(text, encoding);
        for (offset, ch) in text.char_indices() {
            if ch == '\r' || ch == '\n' {
                continue;
            }
            let position = lines.position(offset as u32);
            assert_eq!(lines.offset(position) as usize, offset, "{encoding:?} {offset} {position:?}");
        }
        assert_eq!(lines.offset(lines.position(text.len() as u32)) as usize, text.len(), "{encoding:?} EOF");
    }
    // The emoji line: `😀` is 4 UTF-8 bytes, 2 UTF-16 units, 1 scalar.
    let after_emoji = text.find(' ').unwrap() as u32;
    for (encoding, character) in [(Encoding::Utf8, 4), (Encoding::Utf16, 2), (Encoding::Utf32, 1)] {
        assert_eq!(LineIndex::with_encoding(text, encoding).position(after_emoji), Position { line: 1, character });
    }
    // `e` + U+0301: the mark is its own unit in every encoding.
    let x = text.find('x').unwrap() as u32;
    assert_eq!(LineIndex::with_encoding(text, Encoding::Utf16).position(x).character, 5);
    let lines = LineIndex::with_encoding(text, Encoding::Utf16);
    // CRLF: the end of a line is before `\r`, and a column past it stays there.
    let crlf = text.find('\r').unwrap() as u32;
    assert_eq!(lines.position(crlf), Position { line: 0, character: 10 });
    assert_eq!(lines.position(crlf + 1), Position { line: 0, character: 10 });
    assert_eq!(lines.offset(Position { line: 0, character: 99 }), crlf);
    // An empty CRLF line, and lines past the end.
    assert_eq!(lines.offset(Position { line: 2, character: 3 }) as usize, text.find("\n\r\n").unwrap() + 1);
    assert_eq!(lines.offset(Position { line: 9, character: 0 }) as usize, text.len());
    // A column inside a surrogate pair lands after the character.
    assert_eq!(lines.offset(Position { line: 1, character: 1 }) as usize, text.find(' ').unwrap());
}

/// Members after every link of a chain (#225): a field through `self`,
/// indexing, generic builtin results, functional-block bindings and locals
/// typed since the last successful check.
#[test]
fn chains_complete_through_fields_indexing_generics_bindings_and_new_locals() {
    let base = MAIN.replace("        let sum = total.plus(amount);\n", "        let sum = total.plus(amount);\n        let all = [sum, total];\n");
    let complete = |edited: &str, marker: &str| -> Vec<String> {
        let inspection = inspect(&base);
        let offset = (edited.find(marker).unwrap_or_else(|| panic!("{marker}")) + marker.len()) as u32;
        let mut labels: Vec<String> = inspection.complete(&base, edited, offset).into_iter().map(|c| c.label).collect();
        labels.sort();
        labels.dedup();
        labels
    };
    let edit = |line: &str| base.replace("        sum;\n", &format!("        {line}\n"));
    let money = ["cents", "plus"];
    assert_eq!(complete(&edit("self.total."), "self.total."), money);
    assert!(complete(&edit("self.total.cents()."), "self.total.cents().").contains(&"abs".to_string()));
    assert_eq!(complete(&edit("all[0]."), "all[0]."), money);
    assert_eq!(complete(&edit("all.first()."), "all.first()."), money);
    assert_eq!(complete(&edit("all.map() -> m { m. };"), "m { m."), money);
    let fresh = edit("let c = sum.cents();\n        c.");
    assert!(complete(&fresh, "        c.").contains(&"abs".to_string()), "{:?}", complete(&fresh, "        c."));
    let typed = edit("let d is Money = sum;\n        d.");
    assert_eq!(complete(&typed, "        d."), money);
}


#[test]
fn missing_docs_is_a_user_warning_and_ignores_private_implementation() {
    let text = "module app;\nobject Public {\n    Public();\n    hidden helper() is int { 1; }\n}\nhidden object Secret { Secret(); }\nmain() is int { 0; }\n";
    let inspection = inspect(text);
    let found: Vec<_> = inspection.diagnostics.iter().filter(|d| d.code.as_deref() == Some("missing-docs")).collect();
    assert_eq!(found.len(), 2, "{:?}", inspection.diagnostics);
    assert!(found.iter().all(|d| d.severity == Severity::Warning && !d.unnecessary));
    assert_eq!(found[0].range.start.line, 1);
    assert_eq!(found[1].range.start.line, 2);
}

/// #1193: a role's fake is test-only: `missing-docs` reports neither the fake, nor its actions, nor its implicit
/// constructor, documented or not; the role and its signatures still count.
#[test]
fn missing_docs_skips_a_roles_fake() {
    let text = "module carts;\n\n// Where carts are kept.\nrole Carts {\n    // Keeps a cart.\n    keep(customer is string) is void;\n\n    fake {\n        keep(customer is string) is void {}\n    }\n}\n\nrole Bare {\n    keep(customer is string) is void;\n\n    fake {\n        keep(customer is string) is void {}\n    }\n}\n";
    // A module with a fake is inspected in test mode, as `okkama lint` does (the fake becomes `Carts$fake`).
    for test_mode in [true, false] {
        let source = SourceFile::new("/app/carts.ok", text).unwrap();
        let inspection = lowering::inspect(&source, &mut Memory(HashMap::new()), test_mode);
        let found: Vec<_> = inspection.diagnostics.iter().filter(|d| d.code.as_deref() == Some("missing-docs")).collect();
        assert!(found.iter().all(|d| !d.message.contains("$fake")), "test mode {test_mode}: {found:?}");
        assert_eq!(found.iter().map(|d| d.range.start.line).collect::<Vec<_>>(), [12, 13], "test mode {test_mode}: {found:?}");
    }
}

/// #1008: a local captured by an anonymous action is the same symbol inside
/// it, so its occurrences (and a rename) reach into the closure.
#[test]
fn a_captured_local_is_one_symbol_with_its_closure_uses() {
    let text = "module app v1.0.0;\nmain() is int {\n    let base = 2;\n    let f = (x is int) is int { x + base; };\n    f(1) + base;\n}\n";
    let inspection = inspect(text);
    let at_definition = text.find("base").unwrap() as u32 + 1;
    let found = inspection.occurrences(at_definition);
    let inside = text.find("x + base").unwrap() as u32 + 4;
    assert_eq!(found.len(), 3, "{:?}", found.iter().map(|symbol| symbol.span).collect::<Vec<_>>());
    assert!(found.iter().any(|symbol| symbol.span.start == inside), "the closure's use is an occurrence");
}

/// #1536: the middle of a chain is one use of its name, whatever the checker makes of it.
#[test]
fn the_middle_of_a_chain_is_one_occurrence() {
    let text = "module app v1.0.0;\nmain() is int {\n    let wide = 5;\n    return 1 if 0 < wide < 10;\n    return 2 if 0 < wide + 1 < 10;\n    0;\n}\n";
    let inspection = inspect(text);
    assert!(inspection.diagnostics.is_empty(), "{:?}", inspection.diagnostics);
    assert_eq!(inspection.occurrences(text.find("wide").unwrap() as u32 + 1).len(), 3);
    assert!(inspection.symbols.iter().all(|symbol| !symbol.hover.contains('$')));
    assert!(lints(text).is_empty(), "{:?}", lints(text));
}

/// #1008: same-named types from two modules keep their own members: after
/// `b.` for a `two.Item`, completion offers `beta`, not `one.Item`'s `alpha`.
#[test]
fn same_named_types_of_two_modules_keep_their_members() {
    let one = "module one v1.0.0;\nobject Item {\n    Item();\n    alpha() is int { 1; }\n}\n";
    let two = "module two v1.0.0;\nobject Item {\n    Item();\n    beta() is int { 2; }\n}\n";
    let text = "module app v1.0.0;\nimport \"one\";\nimport \"two\";\nmain() is int {\n    let a = one.Item();\n    let b = two.Item();\n    a.alpha() + b.beta();\n}\n";
    let source = SourceFile::new("/app/main.ok", text).unwrap();
    let mut loader = Memory(HashMap::from([("one".to_string(), one.to_string()), ("two".to_string(), two.to_string())]));
    let inspection = lowering::inspect(&source, &mut loader, false);
    let offset = text.find("b.beta").unwrap() + 2;
    let edited = format!("{}{}", &text[..offset], &text[offset + 4..]);
    let labels: Vec<String> = inspection.complete(text, &edited, offset as u32).into_iter().map(|c| c.label).collect();
    assert!(labels.iter().any(|label| label == "beta"), "{labels:?}");
    assert!(!labels.iter().any(|label| label == "alpha"), "{labels:?}");
}

/// #1008: a rename cannot produce a program that does not parse.
#[test]
fn rename_refuses_every_reserved_word() {
    for word in ["as", "const", "fake", "with", "isa", "super", "finally", "abstract", "protected", "self", "none", "let"] {
        assert!(!super::renamable_to(word), "{word}");
    }
    for word in ["limit", "_tmp", "asset", "constant", "x2"] {
        assert!(super::renamable_to(word), "{word}");
    }
}

/// #1567: a shorthand argument `:name` reads the local, so it leads to the local's declaration, and renaming
/// the local keeps the argument's label: `Customer(:name)` becomes `Customer(name: client)`.
#[test]
fn renaming_a_local_keeps_the_label_of_its_shorthand_argument() {
    let text = "module app v1.0.0;\nobject Customer {\n    has id is int;\n    has name is string;\n    Customer(:id, :name);\n}\nmain() is int {\n    let id = 1;\n    let name = \"Ada\";\n    let _c = Customer(:id, :name);\n    let _d = Customer(\n        id: 2,\n        :name,\n    );\n    name.length();\n}\n";
    let inspection = inspect(text);
    let shorthand = text.rfind(":name)").unwrap() as u32 + 1;
    let symbol = inspection.symbol_at(shorthand).expect("a symbol on the shorthand");
    assert_eq!(symbol.definition.as_ref().expect("a definition").range.start.line, 8);
    let found = inspection.occurrences(shorthand);
    assert_eq!(found.len(), 4, "{found:?}");
    let mut edited = text.to_string();
    for symbol in found.iter().rev() {
        let (span, new) = rename_edit(text, symbol.span, "client");
        edited.replace_range(span.start as usize..span.end as usize, &new);
    }
    assert_eq!(
        edited,
        "module app v1.0.0;\nobject Customer {\n    has id is int;\n    has name is string;\n    Customer(:id, :name);\n}\nmain() is int {\n    let id = 1;\n    let client = \"Ada\";\n    let _c = Customer(:id, name: client);\n    let _d = Customer(\n        id: 2,\n        name: client,\n    );\n    client.length();\n}\n"
    );
}

/// #1566: a word list that looks wholly like a comma-separated or quoted enumeration is a warning; punctuation
/// that is word content is not.
#[test]
fn a_word_list_with_commas_or_quotes_is_a_warning() {
    let text = "module app v1.0.0;\nmain() is int {\n    let a = qw/GET, POST, PUT/;\n    let b = qw/\"x\" \"y\"/;\n    let c = qw/a, b c/;\n    let d = qw/one/;\n    let e = qw{text/plain foo.bar 1,5};\n    a.size() + b.size() + c.size() + d.size() + e.size();\n}\n";
    let found: Vec<(String, u32)> = lints(text).into_iter().filter(|(code, _)| code.starts_with("word-list")).collect();
    assert_eq!(found, [("word-list-comma".to_string(), 2), ("word-list-quotes".to_string(), 3)]);
}

/// #1008: snake-case reaches every local: a statement-level `loop`, a
/// functional block's binding, a `let` inside an `if` expression and an
/// anonymous action's parameter; a declared parameter is warned once.
#[test]
fn snake_case_reaches_locals_at_any_depth() {
    let text = "module app v1.0.0;\nobject Box {\n    Box();\n    sum(itemsIn is @int) is int {\n        let topCamel = 1;\n        loop {\n            let loopCamel = 2;\n            last;\n        }\n        let doubled = itemsIn.map() -> itemCamel { itemCamel * 2; };\n        let picked = if topCamel > 0 { let blockCamel = 3; blockCamel; } else { 0; };\n        let f = (argCamel is int) is int { argCamel; };\n        doubled.size() + picked + f(1);\n    }\n}\nmain() is int { Box().sum([1]); }\n";
    let lines: Vec<u32> = lints(text).into_iter().filter(|(code, _)| code == "snake-case").map(|(_, line)| line).collect();
    assert_eq!(lines, [3, 4, 6, 9, 10, 11], "{lines:?}");
}

/// #1008: a comment block no declaration owns is a `doc-note` warning, not
/// only a line in the JSON export.
#[test]
fn an_unowned_comment_block_is_a_doc_note() {
    let text = "module app v1.0.0;\n\n// The app.\n\nimport \"shop/money\" take Money;\n\nmain() is int {\n    0;\n}\n\n// Left here, owned by nothing.\n";
    let notes: Vec<u32> = lints(text).into_iter().filter(|(code, _)| code == "doc-note").map(|(_, line)| line).collect();
    assert!(!notes.is_empty(), "{:?}", lints(text));
}

/// #1008: module constants are offered by name completion with their type.
#[test]
fn module_constants_are_completed() {
    let text = "module app v1.0.0;\n\n// The most items.\nconst LIMIT = 3;\n\nmain() is int {\n    LIMIT;\n}\n";
    let inspection = inspect(text);
    let offset = text.rfind("LIMIT").unwrap() + 2;
    let edited = format!("{}{}", &text[..offset], &text[offset + 3..]);
    let found = inspection.complete(text, &edited, offset as u32);
    let limit = found.iter().find(|completion| completion.label == "LIMIT").unwrap_or_else(|| panic!("{:?}", found.iter().map(|c| &c.label).collect::<Vec<_>>()));
    assert_eq!(limit.detail, "const LIMIT is int");
}

/// #1006: a module constant folds into its value in THIR, yet its uses keep a
/// hover with its type and docs and lead to its declaration.
#[test]
fn a_constant_use_hovers_and_leads_to_its_declaration() {
    let text = "module app v1.0.0;\n\n// The answer.\nconst ANSWER is int = 42;\nconst NAMES = [\"a\", \"b\"];\n\nmain() is int {\n    return ANSWER + NAMES.size();\n}\n";
    let inspection = inspect(text);
    let answer = at(&inspection, text, "ANSWER", 1, 1);
    assert!(answer.hover.contains("const ANSWER is int"), "{}", answer.hover);
    assert!(answer.hover.contains("The answer."), "{}", answer.hover);
    let definition = answer.definition.as_ref().expect("a definition");
    assert_eq!(definition.range.start.line, 3);
    let names = at(&inspection, text, "NAMES", 1, 1);
    assert!(names.hover.contains("const NAMES is @string"), "{}", names.hover);
    assert_eq!(names.definition.as_ref().expect("a definition").range.start.line, 4);
}


/// #1041: a call's result uses the same qualified key as its member table.
#[test]
fn same_named_call_results_keep_their_members() {
    let one = "module one; object Item { Item(); alpha() is int { 1; } twin() is Item { Item(); } }";
    let two = "module two; role Copying { twin() is Item; } object Item does Copying { Item(); beta() is int { 2; } twin() is Item { Item(); } }";
    let text = "module app;\nimport \"one\";\nimport \"two\";\nmain() is int {\n    let a = one.Item();\n    let b = two.Item();\n    let r is two.Copying = b;\n    b.beta();\n}\n";
    let source = SourceFile::new("/app/main.ok", text).unwrap();
    let mut loader = Memory(HashMap::from([("one".into(), one.into()), ("two".into(), two.into())]));
    let inspection = lowering::inspect(&source, &mut loader, false);
    assert!(!inspection.diagnostics.iter().any(|d| d.severity == Severity::Error), "{:?}", inspection.diagnostics);
    for (receiver, expected, absent) in [("a", "alpha", "beta"), ("b", "beta", "alpha"), ("r", "beta", "alpha")] {
        for chain in [format!("{receiver}.twin()."), format!("{receiver}.twin().twin().")] {
            let edited = text.replace("b.beta();", &chain);
            let offset = edited.find(&chain).unwrap() + chain.len();
            let labels: Vec<_> = inspection.complete(text, &edited, offset as u32).into_iter().map(|c| c.label).collect();
            assert!(labels.iter().any(|label| label == expected), "{chain}: {labels:?}");
            assert!(!labels.iter().any(|label| label == absent), "{chain}: {labels:?}");
        }
    }
}

#[test]
fn self_completion_is_unique_and_only_in_object_scope() {
    let inspection = inspect(MAIN);
    for (needle, expected) in [("        sum;", 1), ("    return wallet", 0)] {
        let offset = MAIN.find(needle).unwrap() + needle.len() - needle.trim_start().len();
        let found = inspection.complete(MAIN, MAIN, offset as u32);
        assert_eq!(found.iter().filter(|item| item.label == "self").count(), expected);
    }
    assert!(!renamable_to("self"));
}

#[test]
fn qualified_constant_hover_and_definition_only_cover_the_constant_name() {
    let text = "module app;\nimport \"limits\" as lim;\nmain() is int { lim.MOST; }\n";
    let library = "module limits;\n// Maximum count.\nconst MOST = 3;\n";
    let source = SourceFile::new("/app/main.ok", text).unwrap();
    let mut loader = Memory(HashMap::from([("limits".into(), library.into())]));
    let inspection = lowering::inspect(&source, &mut loader, false);
    let symbol = at(&inspection, text, "lim.MOST", 0, 5);
    assert_eq!(&text[symbol.span.range()], "MOST");
    assert!(symbol.hover.contains("Maximum count."));
    assert_eq!(symbol.definition.as_ref().unwrap().range.start.line, 2);
    let alias = text.find("lim.MOST").unwrap() as u32;
    for offset in alias..alias + 4 {
        assert!(!inspection.symbols.iter().any(|symbol| symbol.span.start <= offset && offset < symbol.span.end && symbol.hover.contains("const MOST")));
    }
}

#[test]
fn synopsis_skips_doctests_in_explicit_and_implicit_sections() {
    for heading in ["", "# Synopsis\n\n"] {
        for fence in ["okkama,run", "okkama run"] {
            let overview = format!("Overview.\n\n{heading}```{fence}\nexample();\n```\n\n```output\nresult\n```\n\n    intended();\n\nDescription.\n");
            let comments: String = overview.lines().map(|line| format!("// {line}\n")).collect();
            let doc = crate::doc::ModuleDoc::parse("app.ok".into(), format!("module app;\n\n{comments}\nobject A {{}}\n")).unwrap();
            let rendered = crate::doc::render::module_markdown(&doc);
            let synopsis = rendered.split("## Synopsis").nth(1).expect(&rendered).split("## Description").next().unwrap();
            assert!(synopsis.contains("intended();"), "{rendered}");
            assert!(!synopsis.contains("example();"), "{rendered}");
            assert!(rendered.contains("example();"), "{rendered}");
            assert!(!rendered.lines().any(|line| !line.is_empty() && line.trim().is_empty()), "{rendered}");
        }
    }
}

#[test]
fn synopsis_with_only_doctests_keeps_them_as_examples() {
    let doc = crate::doc::ModuleDoc::parse("app.ok".into(), "module app;\n\n// # Synopsis\n//\n// ```okkama run\n// example();\n// ```\n\nobject A {}\n".into()).unwrap();
    let rendered = crate::doc::render::module_markdown(&doc);
    assert!(!rendered.contains("## Synopsis"), "{rendered}");
    assert!(rendered.contains("example();"), "{rendered}");
}


#[test]
fn std_overlay_updates_both_overview_and_declarations() {
    let directory = std::env::temp_dir().join(format!("okkama-1042-overlay-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("sample.ok");
    std::fs::write(&file, "module sample;\n\n// Disk overview.\n\nobject Old {}\n").unwrap();
    let text = "std.Ne";
    let overlay = HashMap::from([(file.canonicalize().unwrap(), std::rc::Rc::from("module sample;\n\n// Buffer overview.\n\n// Buffer type.\nobject New {}\n"))]);
    let found = super::std_completions(text, text.len() as u32, &super::DiskStd::with_overlay(&directory, &overlay)).unwrap();
    let module = found.iter().find(|item| item.label == "sample").unwrap();
    assert_eq!(module.documentation, "Buffer overview.");
    let declaration = found.iter().find(|item| item.label == "sample.New").unwrap();
    assert!(declaration.documentation.contains("Buffer type."));
    assert!(!found.iter().any(|item| item.label.contains("Old")));
    let disk = super::std_completions("std.Ol", 6, &super::DiskStd::new(&directory)).unwrap();
    assert!(disk.iter().any(|item| item.label == "sample.Old"));
    assert!(!disk.iter().any(|item| item.label.contains("New")));
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

/// #1117: a successor action's completion detail prints its result as the declaration does, `^Bottle` with one
/// caret, as hover does, and a chain through the successor still completes the object's members.
#[test]
fn a_successor_action_completes_with_its_declared_result() {
    let text = "module app v1.0.0;\n\n// A bottle.\nobject Bottle {\n    has opened is bool = false;\n    Bottle() {}\n    // Opens it.\n    open() is ^Bottle { ^opened = true; }\n    state() is string { \"closed\"; }\n}\n\nmain() is int {\n    let bottle = Bottle();\n    let poured = bottle.open();\n    0;\n}\n";
    let inspection = inspect(text);
    let offset = text.find("bottle.open").unwrap() + "bottle.".len();
    let edited = format!("{}{}", &text[..offset], &text[offset + "open()".len()..]);
    let found = inspection.complete(text, &edited, offset as u32);
    let open = found.iter().find(|item| item.label == "open").unwrap_or_else(|| panic!("{found:?}"));
    assert_eq!(open.detail, "() is ^Bottle");
    let state = found.iter().find(|item| item.label == "state").unwrap();
    assert_eq!(state.detail, "() is string");
    let hover = &at(&inspection, text, "open()", 1, 1).hover;
    assert!(hover.contains("open() is ^Bottle") && !hover.contains("^^"), "{hover}");
    let chained = text.replace("bottle.open();", "bottle.open().");
    let offset = chained.find("bottle.open().").unwrap() + "bottle.open().".len();
    let labels: Vec<String> = inspection.complete(text, &chained, offset as u32).into_iter().map(|item| item.label).collect();
    assert!(labels.contains(&"state".to_string()) && labels.contains(&"open".to_string()), "{labels:?}");
}

/// #1128: an editor's answers come from the last analysed inspection. A text that parses but whose import does not
/// resolve, or that does not parse, is not analysed: the earlier inspection keeps answering, with its symbols.
#[test]
fn answers_come_from_the_last_analysed_inspection() {
    let mut answers = super::Answering::default();
    assert!(answers.answering().is_none());
    let good = inspect(MAIN);
    assert!(good.parsed && good.analysed && !good.symbols.is_empty());
    let good_text: std::rc::Rc<str> = std::rc::Rc::from(MAIN);
    answers.record(&good_text, &std::rc::Rc::new(good));
    for (text, parsed) in [
        (MAIN.replace("shop/money", "shop/missing"), true),
        (MAIN.replace("let _kind = Currency.euro;", "let _kind = std.coll;"), true),
        (MAIN.replace("let _kind = Currency.euro;", "wallet."), false),
    ] {
        let inspection = inspect(&text);
        assert_eq!(inspection.parsed, parsed, "{text}");
        assert!(!inspection.analysed && inspection.symbols.is_empty(), "{text}");
        assert!(!inspection.diagnostics.is_empty(), "{text}");
        answers.record(&std::rc::Rc::from(text.as_str()), &std::rc::Rc::new(inspection));
        let (answering_text, answering) = answers.answering().unwrap();
        assert_eq!(&**answering_text, MAIN, "{text}");
        assert!(!answering.symbols.is_empty(), "{text}");
    }
    let changed = MAIN.replace("let _kind = Currency.euro;", "let _kind = Currency.dollar;");
    let inspection = inspect(&changed);
    assert!(inspection.analysed, "an analysed text with an error in its body still answers");
    answers.record(&std::rc::Rc::from(changed.as_str()), &std::rc::Rc::new(inspection));
    assert_eq!(&**answers.answering().unwrap().0, changed);
}

/// #1295: a local holding a specialization inferred as void hovers with it.
#[test]
fn a_void_specialization_hovers_as_void() {
    let text = r#"module app v1.0.0;
object W { W() {} async run() is void {} }
object Relay<T> {
    has origin is Future<T>;
    Relay(:origin);
}
main() is int {
    let relay = Relay(origin: W().run());
    let origin = W().run();
    0;
}
"#;
    let inspection = inspect(text);
    let relay = at(&inspection, text, "relay =", 0, 1);
    assert!(relay.hover.contains("let relay is Relay<void>"), "{}", relay.hover);
    let origin = at(&inspection, text, "origin =", 0, 1);
    assert!(origin.hover.contains("let origin is Future<void>"), "{}", origin.hover);
}

/// `"DIR/*"` in the editor (#1534): every public name of the folder is offered, also of files the program does not load;
/// a used one has its hover and definition; a name nothing declares leaves the rest of the analysis.
#[test]
fn a_folder_import_offers_every_name_of_the_folder() {
    let folder = [
        ("shop/money", LIBRARY),
        ("shop/rate", "module shop/rate;\nconst TOP = 5;\nhidden object Inner { Inner(); }\nrole Rated { rate() is int; }\n"),
        ("shop/deep/far", "module shop/deep/far;\nobject Far { Far(); }\n"),
        ("shop/broken", "module shop/broken;\nobject Half { Half( }\n"),
    ];
    let look = |text: &str| {
        let source = SourceFile::new("/app/main.ok", text).unwrap();
        let mut loader = Memory(folder.iter().map(|(path, text)| (path.to_string(), text.to_string())).collect());
        lowering::inspect(&source, &mut loader, false)
    };
    let text = "module app;\nimport \"shop/*\";\nmain() is int { let m = shop.Money(5); m.cents(); }\n";
    let found = look(text);
    assert_eq!(found.diagnostics, Vec::new());
    let labels = |key: &str| found.members.get(key).map(|names| names.iter().map(|name| name.label.clone()).collect::<Vec<_>>());
    let all = ["Currency", "Half", "Money", "Rated", "TOP"].map(str::to_string).to_vec();
    assert_eq!(labels("namespace:shop"), Some(all.clone()));
    assert_eq!(labels("module:shop/*"), Some(all));
    let rated = found.members["namespace:shop"].iter().find(|name| name.label == "Rated").unwrap();
    assert_eq!((rated.kind, rated.detail.as_str()), (CompletionKind::Role, "role of \"shop/rate\""));
    let money = at(&found, text, "Money(5)", 0, 1);
    assert_eq!(money.definition.as_ref().unwrap().path, "/lib/shop/money.ok");

    let typed = look("module app;\nimport \"shop/*\" take Mone;\nmain() is int { 0; }\n");
    let messages: Vec<&str> = typed.diagnostics.iter().map(|found| found.message.as_str()).collect();
    assert_eq!(messages, ["Import \"shop/*\" has no declaration \"Mone\"", "`Mone` is imported but never used"]);
    assert_eq!(typed.members["module:shop/*"].len(), 5);
}

/// #1607: a case written `.case` in a pattern hovers and leads to its declaration like `Enum.case`, payload
/// cases at any depth included; the payload bindings stay locals.
#[test]
fn implied_and_qualified_case_patterns_lead_to_the_case() {
    let text = "module app v1.0.0;\n\nenum D = (north, south);\nenum P = (cash(a is int), card(a is int));\nenum E = (paid(p is P));\n\nmain() is int {\n    let d = D.north;\n    let e = E.paid(P.cash(1));\n    let _x = match d { case .north: 1; case D.south: 2; };\n    let _y = match e { case .paid(.cash(a)): a; case E.paid(P.card(b)): b; };\n    0;\n}\n";
    let inspection = inspect(text);
    for (needle, hover, line, character) in [
        ("case .north", "D.north", 2, 10),
        ("case D.south", "D.south", 2, 17),
        ("case .paid", "E.paid", 4, 10),
        (".cash(a)", "P.cash", 3, 10),
        ("P.card(b)", "P.card", 3, 26),
    ] {
        let name = hover.split('.').nth(1).unwrap();
        let start = text.find(needle).unwrap() + needle.find(name).unwrap();
        let symbol = inspection.symbol_at(start as u32 + 1).unwrap_or_else(|| panic!("no symbol at {needle}"));
        assert!(symbol.hover.contains(hover), "{needle}: {}", symbol.hover);
        assert_eq!(symbol.definition.as_ref().unwrap().range.start, Position { line, character }, "{needle}");
    }
    let binding = at(&inspection, text, "a)): a", 0, 0);
    assert!(binding.local && binding.hover.contains("int"), "{}", binding.hover);
}

/// #1607: after `case .` (and after a `,` in a case's patterns) the cases of the match subject's enum.
#[test]
fn implied_cases_complete_from_the_match_subject() {
    let text = "module app v1.0.0;\n\nenum D = (north, south);\n\nmain() is int {\n    let d = D.north;\n    let _x = match d {\n        case D.north: 1;\n        case _: 2;\n    };\n    0;\n}\n";
    let inspection = inspect(text);
    let labels = |edited: &str, marker: &str| {
        let offset = (edited.find(marker).unwrap() + marker.len()) as u32;
        let mut found: Vec<String> = inspection.complete(text, edited, offset).into_iter().map(|c| c.label).collect();
        found.sort();
        found
    };
    let first = text.replace("        case D.north: 1;\n", "        case .\n");
    assert_eq!(labels(&first, "case ."), ["north", "south"]);
    let second = text.replace("case D.north: 1;", "case D.north, .");
    assert_eq!(labels(&second, "D.north, ."), ["north", "south"]);
}

/// #1611: after `(.` or `, .` in a payload pattern, the cases of the enum that payload field expects, after
/// generic substitution, at any depth.
#[test]
fn nested_implied_cases_complete_from_the_payload_field() {
    let text = "module app v1.0.0;\n\nenum D = (north, south);\nenum Payment = (cash(amount is int), card(number is string));\nenum Event = (received(payment is Payment), moved(from is D, to is Payment));\nenum Slot<T> = (empty, full(item is T));\n\nmain() is int {\n    let e = Event.moved(D.north, Payment.cash(1));\n    let m = Maybe.some(Maybe.some(D.south));\n    let s = Slot.full(D.north);\n    let _x = match e {\n        case _: 1;\n    };\n    let _y = match m {\n        case _: 1;\n    };\n    let _z = match s {\n        case _: 1;\n    };\n    0;\n}\n";
    let inspection = inspect(text);
    let labels = |edited: &str, marker: &str| {
        let offset = (edited.find(marker).unwrap() + marker.len()) as u32;
        let mut found: Vec<String> = inspection.complete(text, edited, offset).into_iter().map(|c| c.label).collect();
        found.sort();
        found
    };
    let in_e = |pattern: &str| text.replacen("        case _: 1;\n", &format!("        case {pattern}\n        case _: 1;\n"), 1);
    assert_eq!(labels(&in_e(".received(."), ".received(."), ["card", "cash"]);
    assert_eq!(labels(&in_e("Event.received(."), "Event.received(."), ["card", "cash"]);
    assert_eq!(labels(&in_e(".moved(."), ".moved(."), ["north", "south"]);
    assert_eq!(labels(&in_e(".moved(.north, ."), ".moved(.north, ."), ["card", "cash"]);
    assert_eq!(labels(&in_e(".moved(D.north, Payment.cash(1)), .received(."), "), .received(."), ["card", "cash"]);
    let in_m = |pattern: &str| {
        let at = text.find("match m {\n").unwrap() + "match m {\n".len();
        format!("{}        case {pattern}\n{}", &text[..at], &text[at..])
    };
    assert_eq!(labels(&in_m(".some(."), ".some(."), ["none", "some"]);
    assert_eq!(labels(&in_m(".some(.some(."), ".some(.some(."), ["north", "south"]);
    let in_s = |pattern: &str| {
        let at = text.find("match s {\n").unwrap() + "match s {\n".len();
        format!("{}        case {pattern}\n{}", &text[..at], &text[at..])
    };
    assert_eq!(labels(&in_s(".full(."), ".full(."), ["north", "south"]);
    // An ordinary call inside an expression is not a pattern.
    let call = text.replace("    0;\n}", "    let _w = D.north;\n    let _v = Maybe.some(.\n    0;\n}");
    assert!(!labels(&call, "Maybe.some(.").contains(&"north".to_string()));
}

// #1586: both source references survive desugaring.
#[test]
fn delegation_migration_edits_only_the_keyword() {
    let source = "module app; object W { f() is int uses /* receiver */ store; }";
    let inspection = inspect(source);
    let fix = inspection.diagnostics[0].fix.as_ref().expect("delegation quick fix");
    assert_eq!(fix.text, "by");
    assert_eq!(&source[fix.range.start.character as usize..fix.range.end.character as usize], "uses");
}

#[test]
fn by_delegation_navigation() {
    let text = "module app;\nobject Target { Target(); f() is int { 1; } }\nobject W { has origin is Target; W(:origin); f() is int by origin; }\nmain() is int { W(origin: Target()).f(); }";
    let inspection = inspect(text);
    assert!(!inspection.diagnostics.iter().any(|d| d.severity == Severity::Error), "{:?}", inspection.diagnostics);
    let field = at(&inspection, text, "by origin", 0, 4);
    assert!(field.hover.contains("has origin is Target"), "{}", field.hover);
    assert!(field.definition.is_some());
    let target = at(&inspection, text, "by origin", 0, 1);
    assert!(target.hover.contains("Target.f() is int"), "{}", target.hover);
    assert_eq!(target.definition.as_ref().unwrap().range.start.line, 1);
}

// #1586: check the TAP source and HTTP conversion against their real imports, without execution.
#[test]
fn by_delegation_repository_sources_check() {
    struct Repository;
    impl ModuleLoader for Repository {
        fn load(&mut self, path: &str, _: &str) -> Result<Option<LoadedModule>, String> {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
            let file = if path == "tap" { root.join("t/support/tap.ok") } else { root.join("std").join(format!("{path}.ok")) };
            let text = match std::fs::read_to_string(&file) {
                Ok(text) => text,
                Err(_) => return Ok(None),
            };
            let source = SourceFile::new(file.to_string_lossy(), text).unwrap();
            let program = prune::strip_test_items(syntax::parse(&source, &ParseOptions::default()).map_err(|e| format!("{e:?}"))?);
            Ok(Some(LoadedModule { id: file.to_string_lossy().into_owned(), source, program }))
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    for path in [
        "t/lang/uses-delegation.ok",
        "std/http/internal/conversation.ok",
        "std/http/internal/http1_conversation.ok",
        "std/http/internal/http2_conversation.ok",
        "std/crypto/cipher.ok",
    ] {
        let file = root.join(path);
        let source = SourceFile::new(file.to_string_lossy(), std::fs::read_to_string(&file).unwrap()).unwrap();
        let inspection = lowering::inspect(&source, &mut Repository, false);
        let errors: Vec<_> = inspection.diagnostics.iter().filter(|d| d.severity == Severity::Error).collect();
        assert!(errors.is_empty(), "{path}: {errors:?}");
    }
}

// #1586: role dispatch navigates to the role signature, not a concrete implementation.
#[test]
fn by_delegation_role_navigation() {
    let text = "module app;\nrole Reading { f() is int; }\nobject W { has origin is Reading; W(:origin); f() is int by origin; }";
    let inspection = inspect(text);
    let field = at(&inspection, text, "by origin", 0, 4);
    assert!(field.hover.contains("has origin is Reading"));
    let target = at(&inspection, text, "by origin", 0, 1);
    assert!(target.hover.contains("Reading.f() is int"));
    assert_eq!(target.definition.as_ref().unwrap().range.start.line, 1);
}

// #1571: generated traversal locals stay hidden; source names and result types remain available.
#[test]
fn reduce_prefix_inspection() {
    let text = "module app v1.0.0; main() is int { let xs = [1, 2]; let sum = [+] xs; let _ordered = [<=] xs; let total = sum else 0; total; }";
    let inspection = inspect(text);
    assert!(inspection.parsed);
    assert!(inspection.diagnostics.is_empty(), "{:?}", inspection.diagnostics);
    assert!(at(&inspection, text, "sum else", 0, 1).hover.contains("Maybe<int>"));
    assert!(at(&inspection, text, "xs;", 0, 1).hover.contains("@int"));
    assert!(at(&inspection, text, "total;", 0, 1).hover.contains("int"));
    // #1661: the editor offers the bracket form for both earlier spellings.
    for old in ["xs[+] else 0;", "@+ xs else 0;"] {
        let text = format!("module app; main() is int {{ let xs = [1, 2]; {old} }}");
        let rejected = inspect(&text);
        let diagnostic = rejected.diagnostics.iter().find(|d| d.message.contains("use bracketed prefix notation")).expect(old);
        let fix = diagnostic.fix.as_ref().expect("editor quick fix");
        assert_eq!(fix.text, if old.starts_with('@') { "[+]" } else { "[+] xs" });
    }
}

// #1570: element types and failures remain attached to the dollar token.
#[test]
fn element_shorthand_hover_and_diagnostics() {
    let text = "module app v1.0.0; main() is int { [[1]].map($.map($ + 1)).size(); }";
    let inspection = inspect(text);
    assert!(inspection.diagnostics.is_empty(), "{:?}", inspection.diagnostics);
    assert!(at(&inspection, text, "$.map", 0, 0).hover.contains("$ is @int"));
    assert!(at(&inspection, text, "$ +", 0, 0).hover.contains("$ is int"));
    let bad = "module app v1.0.0; main() is int { [1].filter($ + 1).size(); }";
    let inspected = inspect(bad);
    let error = inspected.diagnostics.iter().find(|diagnostic| diagnostic.message == "Filter predicate must be bool, got int").unwrap();
    assert_eq!(error.range.start.character, bad.find("$ + 1").unwrap() as u32);
    assert_eq!(error.range.end.character, (bad.find("$ + 1").unwrap() + 5) as u32);
}

// #1599: selection types and source-local uses survive desugaring; internal bindings stay hidden.
#[test]
fn array_selection_inspection() {
    let text = "module app v1.0.0; main() is int { let xs = [1, 2]; let selected = xs[0, #]; let last_item = xs[#]; let _nested = [[1], [2, 3]][0..1]; selected.size() + last_item; }";
    let inspection = inspect(text);
    assert!(inspection.parsed);
    assert!(inspection.diagnostics.is_empty(), "{:?}", inspection.diagnostics);
    assert!(at(&inspection, text, "selected.size", 0, 1).hover.contains("@int"));
    assert!(at(&inspection, text, "last_item;", 0, 1).hover.contains("int"));
    assert!(inspection.complete(text, text, text.find("selected.size").unwrap() as u32).iter().all(|c| !c.label.starts_with('$')));
    let bad = inspect("module app v1.0.0; main() is int { let a = [1][0, true]; 0; }");
    assert!(bad.diagnostics.iter().any(|d| d.message == "Array selection bound must be int, got bool"));
}

#[test]
fn array_patterns_binding_types_navigation_and_rename() {
    // #1601: names in brackets are declarations even with an outer local of the same spelling.
    let text = "module app v1.0.0; object A { A(); f(xs is @string) is string { let head = 1; match xs { case [head, tail...] if tail.size() > 0: head + tail[0]; else { \"\"; } } } }";
    let inspection = inspect(text);
    let offset = text.find("head +").unwrap() as u32;
    let symbol = inspection.symbol_at(offset).expect("bound name");
    assert!(symbol.hover.contains("string"), "{}", symbol.hover);
    let occurrences = inspection.occurrences(offset);
    assert_eq!(occurrences.len(), 2, "{occurrences:?}");
    let mut edited = text.to_string();
    for symbol in occurrences.iter().rev() {
        let (span, new) = rename_edit(text, symbol.span, "first");
        edited.replace_range(span.start as usize..span.end as usize, &new);
    }
    assert!(edited.contains("let head = 1"));
    assert!(edited.contains("[first, tail...]"));
    assert!(edited.contains("first + tail[0]"));
    let tail = inspection.symbol_at(text.find("tail.size").unwrap() as u32).unwrap();
    assert!(tail.hover.contains("@string"), "{}", tail.hover);
}


#[test]
fn cap_fields_have_hover_definition_and_completion() {
    let library = "module blog;\nobject Post {\n has title is string;\n Post(:title);\n shows Card {\n title is string { title; }\n }\n}\n";
    let text = "module page;\nimport \"blog\" take Post;\nobject Page {\n Page();\n render(post is Post::Card) is string { post::title; }\n}\n";
    let file = SourceFile::new("/app/page.ok", text).unwrap();
    let mut loader = Memory(HashMap::from([("blog".into(), library.into())]));
    let inspection = lowering::inspect(&file, &mut loader, false);
    assert!(inspection.analysed, "{:?}", inspection.diagnostics);
    let member = at(&inspection, text, "post::title", 0, 7);
    assert!(member.hover.contains("title is string"), "{}", member.hover);
    let location = member.definition.as_ref().unwrap();
    assert_eq!(location.path, "/lib/blog.ok");
    assert_eq!(location.range.start, Position { line: 5, character: 1 });
    let edited = text.replace("post::title", "post::");
    let offset = (edited.find("post::").unwrap() + "post::".len()) as u32;
    let completion = inspection.complete(text, &edited, offset);
    assert!(completion.iter().any(|item| item.label == "title" && item.detail == "string"), "{completion:?}");
    assert!(!completion.iter().any(|item| item.label == "render"), "{completion:?}");
    let wrong = text.replace("post::title", "post::missing");
    let file = SourceFile::new("/app/page.ok", wrong).unwrap();
    let mut loader = Memory(HashMap::from([("blog".into(), library.into())]));
    let wrong = lowering::inspect(&file, &mut loader, false);
    assert!(wrong.diagnostics.iter().any(|error| error.message.contains("missing")), "{:?}", wrong.diagnostics);
}

#[test]
fn keyed_action_editor_selects_only_the_requested_variant() {
    let text = r#"module app;
object M { M(); text(=> "hello", name is string) is string { name; }
    text(=> "debug" as key, message is string) is string { key + message; } }
main() is int { let m = M(); m.text(=> "hello", name: "Ada"); 0; }
"#;
    let index = inspect(text);
    assert!(index.analysed, "{:?}", index.diagnostics);
    let at = text.rfind("text(").unwrap() as u32;
    let symbol = index.symbols.iter().find(|symbol| symbol.span.start == at).expect("method symbol");
    assert!(symbol.hover.contains("hello") && symbol.hover.contains("name is string"), "{}", symbol.hover);
    assert!(!symbol.hover.contains("debug"));
    let target = symbol.definition.as_ref().expect("variant definition");
    assert_eq!(target.range.start.line, 1);
    let offset = text.rfind("name: \"Ada\"").unwrap() as u32;
    let (signature, _, _) = index.signature(text, text, offset).expect("chosen signature");
    assert!(signature.contains("hello") && !signature.contains("message"), "{signature}");
    let partial = text.replace("=> \"hello\", name: \"Ada\"", "=> ");
    let keys = index.complete(text, &partial, (partial.rfind("=> ").unwrap() + 3) as u32);
    assert!(keys.iter().any(|key| key.label == "\"hello\""), "{keys:?}");
    assert!(keys.iter().any(|key| key.label == "\"debug\""), "{keys:?}");
}

#[test]
fn unknown_static_key_has_typo_fix_and_editable_source_stub() {
    let text = r#"module app; object M { M(); text(=> "hello", name is string) is string { name; } } main() is int { M().text(=> "helo", name: "Ada"); 0; }"#;
    let index = inspect(text);
    assert!(index.diagnostics.iter().any(|diagnostic| diagnostic.fix.as_ref().is_some_and(|edit| edit.text == "\"hello\"")), "{:?}", index.diagnostics);
    let action = index.key_actions.first().expect("Add key source action");
    assert!(action.text.contains("text(=> \"helo\")"));
    assert!(action.text.contains("..."));
    assert_eq!(action.target.path, "/app/main.ok");
}

#[test]
fn typed_keys_complete_and_select_flat_signatures() {
    let text = r#"module app; enum Format = (plain, markdown); object M { M();
    text(=> "x", name is string) is int { 1; }
    character(=> 'x', count is int) is int { count; }
    render(=> Format.plain, value is int) is int { value; }
    render(=> Format.markdown, title is string) is int { 2; }
    status(=> 404 as code) is int { code; }
} main() is int { let m = M(); m.render(=> Format.markdown, title: "Ada"); 0; }"#;
    let index = inspect(text);
    assert!(index.analysed, "{:?}", index.diagnostics);
    for (action, key) in [("text", "\"x\""), ("character", "'x'"), ("render", "Format.markdown"), ("status", "404")] {
        let partial = text.replace("render(=> Format.markdown, title: \"Ada\")", &format!("{action}(=> "));
        let keys = index.complete(text, &partial, (partial.rfind("=> ").unwrap() + 3) as u32);
        assert!(keys.iter().any(|item| item.label == key), "{keys:?}");
    }
    let at = text.rfind("title:").unwrap() as u32;
    let (signature, _, _) = index.signature(text, text, at).unwrap();
    assert!(signature.contains("Format.markdown") && signature.contains("title is string") && !signature.contains("value is int"), "{signature}");
}

#[test]
fn const_key_signature_uses_selected_variant_and_counts_ordinary_parameters() {
    let text = r#"module app; const MD = 404; object M { M();
    status(=> 200, other is int) is int { other; }
    status(=> 404, value is string) is int { 1; }
} main() is int { M().status(=> MD, value: "Ada"); 0; }"#;
    let index = inspect(text);
    assert!(index.analysed, "{:?}", index.diagnostics);
    let at = text.rfind("value:").unwrap() as u32;
    let (signature, params, active) = index.signature(text, text, at).unwrap();
    assert!(signature.contains("404") && !signature.contains("other"), "{signature}");
    assert_eq!(params, ["=> 404", "value is string"]);
    assert_eq!(active, 1);
}

#[test]
fn qualified_enum_and_negative_key_navigation_cover_the_entire_key() {
    let text = "module app; enum Format = (markdown); object M { M(); render(=> Format.markdown) is int { 1; } status(=> -1) is int { 2; } } main() is int { M().render(=> Format.markdown); M().status(=> -0x1); 0; }";
    let index = inspect(text);
    assert!(index.analysed, "{:?}", index.diagnostics);
    for (key, declared) in [("Format.markdown", "Format.markdown"), ("-0x1", "-1")] {
        let at = text.rfind(key).unwrap() as u32;
        let symbol = index.symbols.iter().find(|symbol| symbol.span == Span::new(at, at + key.len() as u32) && symbol.hover.contains("(=> ")).expect("complete key symbol");
        let target = symbol.definition.as_ref().expect("variant declaration");
        assert_eq!(target.range.start.character, text.find(declared).unwrap() as u32);
    }
}

#[test]
fn quoted_key_delimiters_do_not_change_signature_parameter_positions() {
    let text = r#"module app; object M { M(); text(=> "a,(b)", title is string) is int { 1; } } main() is int { M().text(=> "a,(b)", title: "Ada"); 0; }"#;
    let index = inspect(text);
    assert!(index.analysed, "{:?}", index.diagnostics);
    let (signature, params, active) = index.signature(text, text, text.rfind("title:").unwrap() as u32).unwrap();
    assert!(signature.contains("a,(b)"));
    assert_eq!(params, ["=> \"a,(b)\"", "title is string"]);
    assert_eq!(active, 1);
}

#[test]
fn imported_enum_key_completions_use_visible_aliases_or_consts() {
    let library = "module lib; enum Format = (markdown); const MD = Format.markdown; object Page { Page(); render(=> MD) is int { 1; } }";
    for (imports, call, expected) in [
        ("import \"lib\" as l;", "l.Page().render(=> l.Format.markdown)", "l.Format.markdown"),
        ("import \"lib\" take Page, MD;", "Page().render(=> MD)", "MD"),
        ("import \"lib\" as l take Page, MD;", "l.Page().render(=> l.MD)", "l.MD"),
    ] {
        let text = format!("module app; {imports} main() is int {{ {call}; }}");
        let file = SourceFile::new("/app/main.ok", &text).unwrap();
        let mut loader = Memory(HashMap::from([("lib".into(), library.into())]));
        let inspection = lowering::inspect(&file, &mut loader, false);
        assert!(inspection.analysed, "{:?}", inspection.diagnostics);
        let partial = text.replace(&format!("=> {expected})"), "=> ");
        let keys = inspection.complete(&text, &partial, (partial.rfind("=> ").unwrap() + 3) as u32);
        assert!(keys.iter().any(|key| key.label == expected), "{keys:?}");
    }
}

#[test]
fn keyed_signature_survives_wrong_and_unfinished_arguments() {
    let text = "module app; object A { A(); f(=> 1, x is int) is int { x; } f(=> 2, y is string) is int { 2; } } main() is int { let a = A(); a.f(=> 2, 1); }";
    let index = inspect(text);
    for edited in [text.to_string(), text.replace("=> 2, 1", "=> 2, ")] {
        let at = (edited.rfind("=> 2, ").unwrap() + 6) as u32;
        let (signature, _, _) = index.signature(text, &edited, at).unwrap();
        assert!(signature.contains("=> 2, y is string"), "{signature}");
    }
}

#[test]
fn keyed_positional_prefix_excludes_the_key_from_bindings() {
    let text = "module app; object A { A(); f(=> 1, x is int, y is int, z is int) is int { x; } } main() is int { let a = A(); let z = 3; a.f(=> 1, 1, :z, y: 2); }";
    let index = inspect(text);
    assert!(index.diagnostics.iter().all(|d| d.severity != Severity::Error), "{:?}", index.diagnostics);
    let at = text.rfind("y: 2").unwrap() as u32;
    let labels: Vec<_> = index.argument_names(text, text, at).into_iter().map(|item| item.label).collect();
    assert_eq!(labels, ["y:"]);
    assert_eq!(index.signature(text, text, at).unwrap().2, 2);
    assert_eq!(index.signature(text, text, text.rfind(":z").unwrap() as u32 + 2).unwrap().2, 3);
}

#[test]
fn keyed_named_arguments_complete_and_highlight_by_name() {
    let text = "module app; object A { A(); f(=> 1, x is int, y is string) is int { x; } } main() is int { let a = A(); a.f(=> 1, y: \"a\", x: 1); }";
    let index = inspect(text);
    for (fragment, active) in [("y: \"a\"", 2), ("x: 1", 1)] {
        let (_, _, found) = index.signature(text, text, (text.rfind(fragment).unwrap() + 2) as u32).unwrap();
        assert_eq!(found, active);
    }
    let edited = text.replace("=> 1, y: \"a\", x: 1", "=> 1, ");
    let at = (edited.rfind("=> 1, ").unwrap() + 6) as u32;
    let items = index.complete(text, &edited, at);
    for name in ["x:", "y:"] { assert!(items.iter().any(|item| item.label == name), "{items:?}"); }
}

#[test]
fn hidden_key_is_absent_from_fixes_and_completions() {
    let text = "module app; object A { A(); hidden f(=> \"secret\") is int { 1; } } main() is int { A().f(=> \"secre\"); }";
    let index = inspect(text);
    assert!(index.diagnostics.iter().all(|e| e.fix.is_none()), "{:?}", index.diagnostics);
    let edited = text.replace("=> \"secre\"", "=> ");
    let items = index.complete(text, &edited, (edited.rfind("=> ").unwrap() + 3) as u32);
    assert!(!items.iter().any(|item| item.label.contains("secret")), "{items:?}");
}

#[test]
fn missing_arrow_with_mixed_arguments_has_editor_fix() {
    let text = "module app; object A { A(); f(=> 1, x is int) is int { x; } } main() is int { let x = 1; A().f(1, :x); }";
    let index = inspect(text);
    assert!(index.diagnostics.iter().any(|e| e.fix.as_ref().is_some_and(|fix| fix.text == "=> ")), "{:?}", index.diagnostics);
}

#[test]
fn async_keyed_documentation_preserves_nested_default_parentheses() {
    let text = "module app; object A { A(); async f(=> 1, x is int = int(2)) is int { x; } } main() is int { let a = A(); 0; }";
    let index = inspect(text);
    let symbol = index.symbols.iter().find(|s| s.span.start == text.find("f(=>").unwrap() as u32).unwrap();
    assert!(symbol.hover.contains("async A.f(=> 1, x is int = int(2)) is int"), "{}", symbol.hover);
    let edited = text.replace("0;", "a.");
    let items = index.complete(text, &edited, (edited.rfind("a.").unwrap() + 2) as u32);
    let item = items.iter().find(|item| item.label == "f").unwrap();
    assert!(item.detail.starts_with("async (=> 1,"), "{item:?}");
}

#[test]
fn erroneous_keyed_signature_uses_canonical_enum_const_and_bool_keys() {
    for (prefix, first, second, call) in [("enum E = (a, b); const B = E.b;", "E.a", "E.b", "B"), ("", "false", "true", "true")] {
        let text = format!("module app; {prefix} object A {{ A(); f(=> {first}, x is int) is int {{ x; }} f(=> {second}, y is string) is int {{ 2; }} }} main() is int {{ let a = A(); a.f(=> {call}, 1); }}");
        let index = inspect(&text);
        let at = text.rfind(", 1").unwrap() as u32 + 2;
        let (label, _, _) = index.signature(&text, &text, at).unwrap();
        assert!(label.contains("y is string") && !label.contains("x is int"), "{label}");
    }
}

#[test]
fn async_key_variants_and_equivalent_incomplete_selectors() {
    let text = "module app; const TWO = 1 + 1; object A { A(); async f(=> 1) is int { 1; } f(=> 2, y is string) is int { 2; } } main() is int { let a = A(); a.f(=> 2, \"x\"); 0; }";
    let index = inspect(text);
    let partial = text.replace("=> 2, \"x\"", "=> ");
    let at = (partial.rfind("=> ").unwrap() + 3) as u32;
    let keys = index.complete(text, &partial, at);
    for key in ["1", "2"] { assert!(keys.iter().any(|item| item.label == key), "{keys:?}"); }
    for key in ["2", "0x2", "TWO"] {
        for prefix in ["", "/* hi */ "] {
            let partial = text.replace("=> 2, \"x\"", &format!("{prefix}=> {key}, "));
            let at = (partial.rfind(", ").unwrap() + 2) as u32;
            let signature = index.signature(text, &partial, at).expect("equivalent key selects signature");
            assert!(signature.0.contains("=> 2, y is string"), "{signature:?}");
            let items = index.complete(text, &partial, at);
            assert!(items.iter().any(|item| item.label == "y:"), "{key}: {items:?}");
        }
    }
    let commented = text.replace("a.f(=>", "a.f(/* hi */ =>");
    let checked = inspect(&commented);
    assert!(checked.signature(&commented, &commented, (commented.rfind("\"x\"").unwrap() + 1) as u32).is_some());
}

#[test]
fn inaccessible_enum_key_is_never_offered_as_an_edit() {
    let library = "module lib; enum E = (a,b); const Ea = E.b; object A { A(); f(=> E.a) is int { 1; } }";
    let text = "module app; import \"lib\" take A, Ea; main() is int { let a = A(); a.f(=> Ea); }";
    let file = SourceFile::new("/app/main.ok", text).unwrap();
    let mut loader = Memory(HashMap::from([("lib".into(), library.into())]));
    let index = lowering::inspect(&file, &mut loader, false);
    assert!(index.diagnostics.iter().any(|error| error.message.contains("has no key")));
    assert!(index.diagnostics.iter().all(|error| error.fix.as_ref().is_none_or(|fix| fix.text != "E.a")), "{:?}", index.diagnostics);
    let partial = text.replace("=> Ea", "=> ");
    let items = index.complete(text, &partial, (partial.rfind("=> ").unwrap() + 3) as u32);
    assert!(!items.iter().any(|item| item.label == "E.a"), "{items:?}");
}

#[test]
fn unused_hidden_keyed_action_uses_public_name() {
    let index = inspect("module app; object A { A(); hidden f(=> \"secret\") is int { 1; } } main() is int { 0; }");
    let warning = index.diagnostics.iter().find(|error| error.message.contains("hidden action")).unwrap();
    assert!(warning.message.contains("`f(=> \"secret\")`"), "{warning:?}");
    assert!(!warning.message.contains("$key$"));
}

#[test]
fn third_review_local_key_binding_overrides_module_const() {
    let text = "module app; const k = 1; object A { A(); f(=> 1, x is int) is int { x; } f(=> 2, y is string) is int { 2; } g(=> 2 as k) is int { self.f(/* hi */ => k, \"ok\"); } }";
    let index = inspect(text);
    for key in ["k", "/* before */ k", "k /* after */"] {
        let partial = text.replace("k, \"ok\"", &format!("{key}, "));
        let at = (partial.rfind(", ").unwrap() + 2) as u32;
        let signature = index.signature(text, &partial, at).unwrap();
        assert!(signature.0.contains("=> 2, y is string"), "{signature:?}");
        let items = index.complete(text, &partial, at);
        assert!(items.iter().any(|item| item.label == "y:"), "{items:?}");
        assert!(!items.iter().any(|item| item.label == "x:"));
    }
}

#[test]
fn third_review_imported_commented_and_signed_zero_partial_keys() {
    let library = "module lib; const TWO = 1 + 1;";
    let text = "module app; import \"lib\" as l; object A { A(); f(=> 0, z is string) is int { 0; } f(=> 2, y is string) is int { 2; } } main() is int { let a = A(); a.f(=> 2, \"ok\"); 0; }";
    let file = SourceFile::new("/app/main.ok", text).unwrap();
    let mut loader = Memory(HashMap::from([("lib".into(), library.into())]));
    let index = lowering::inspect(&file, &mut loader, false);
    for (key, param) in [("l.TWO", "y"), ("/* a */ l /* b */ . TWO /* c */", "y"), ("0", "z"), ("0x0", "z"), ("-0", "z"), ("-0x0", "z")] {
        let partial = text.replace("2, \"ok\"", &format!("{key}, "));
        let at = (partial.rfind(", ").unwrap() + 2) as u32;
        let signature = index.signature(text, &partial, at).unwrap_or_else(|| panic!("{key}"));
        assert!(signature.0.contains(&format!("{param} is string")), "{key}: {signature:?}");
        assert!(index.complete(text, &partial, at).iter().any(|item| item.label == format!("{param}:")), "{key}");
    }
}

#[test]
fn third_review_shadowed_namespace_is_absent_from_fixes_and_completions() {
    let library = "module lib; enum E = (a,b); const Eb = E.b; object A { A(); f(=> E.a, x is int) is int { x; } }";
    let text = "module app; import \"lib\" as l; import \"lib\" take Eb; main() is int { let a = l.A(); let l = 1; a.f(=> Eb, 1); }";
    let file = SourceFile::new("/app/main.ok", text).unwrap();
    let mut loader = Memory(HashMap::from([("lib".into(), library.into())]));
    let index = lowering::inspect(&file, &mut loader, false);
    assert!(index.diagnostics.iter().all(|e| !e.message.contains("Did you mean l.") && e.fix.as_ref().is_none_or(|f| !f.text.contains("l.E.a"))), "{:?}", index.diagnostics);
    for partial in [text.replace("=> Eb", "=> "), text.replace("f(=> Eb, 1)", "")] {
        let at = if partial.contains("=> ") { partial.find("=> ").unwrap() + 3 } else { partial.find("a.;").unwrap() + 2 } as u32;
        let items = index.complete(text, &partial, at);
        assert!(items.iter().all(|item| !item.insert.contains("l.E.a")), "{items:?}");
    }
}

#[test]
fn third_review_variadic_keyed_completion_inserts_positional_arguments() {
    let text = "module app; object A { A(); f(=> 1, x is int, v is ...int) is int { x; } } main() is int { let a = A(); a.f(=> 1, 2, 3); }";
    let index = inspect(text);
    let partial = text.replace("f(=> 1, 2, 3)", "");
    let at = (partial.find("a.;").unwrap() + 2) as u32;
    let items = index.complete(text, &partial, at);
    let f = items.iter().find(|item| item.label == "f").unwrap();
    assert_eq!(f.insert, "f(=> 1, ${1:x}, ${2:v})");
    let completed = partial.replacen("a.;", &format!("a.{};", f.insert.replace("${1:x}", "2").replace("${2:v}", "3")), 1);
    assert!(inspect(&completed).diagnostics.iter().all(|e| e.severity != super::Severity::Error));
}

#[test]
fn third_review_editor_text_never_displays_generated_names() {
    let text = "module app; role R { f() is int; fake { f() is int { 1; } } } object A { A(); step(=> 1) is ^A { self; } } main() is int { let r = R.fake(); r.f(); let a = A(); a = A(); 0; }";
    let index = inspect(text);
    let exposed = index.diagnostics.iter().map(|e| e.message.as_str())
        .chain(index.symbols.iter().map(|s| s.hover.as_str()))
        .chain(index.globals.iter().chain(index.members.values().flatten()).flat_map(|c| [c.label.as_str(), c.detail.as_str(), c.documentation.as_str(), c.insert.as_str()]));
    for text in exposed {
        assert!(!text.contains("$fake") && !text.contains("$key$"), "{text}");
    }
}

#[test]
fn third_review_comment_delimiters_do_not_change_key_completion() {
    let text = "module app; object A { A(); f(=> 1, x is int) is int { x; } } main() is int { A().f(=> 1, 2); }";
    let index = inspect(text);
    let partial = text.replace("f(=> 1, 2)", "f /* ( */ (/* , */ => /* ( , */ ");
    let at = (partial.rfind("*/ ").unwrap() + 3) as u32;
    assert!(index.complete(text, &partial, at).iter().any(|item| item.label == "1"));
    let partial = text.replace("f(=> 1, 2)", "f /* ( */ (/* , */ => /* ( , */ 1, ");
    let at = (partial.rfind(", ").unwrap() + 2) as u32;
    assert!(index.signature(text, &partial, at).unwrap().0.contains("=> 1, x is int"));
}

/// #1633: the rules that check an idiom of the catalogue name it, one page per idiom; the others name none.
#[test]
fn lint_rules_name_their_idioms() {
    let page = |code: &str| crate::ide::rule_doc(code).map(|doc| (doc.idiom, doc.url()));
    let base = "https://github.com/Okkama-lang/okkama-idioms/blob/main/idioms";
    assert_eq!(page("accessor"), Some(("OI-002", format!("{base}/OI-002.md"))));
    assert_eq!(page("hidden-error"), Some(("OI-038", format!("{base}/OI-038.md"))));
    assert_eq!(page("non-exhaustive-match"), Some(("OI-028", format!("{base}/OI-028.md"))));
    for code in ["unused-let", "unused-import", "unused-hidden", "missing-docs", "doc-note", "snake-case", "syntax"] {
        assert_eq!(page(code), None, "{code}");
    }
}

/// #1633: a generated file is the one whose first line is the generator's whole mark; the linter leaves it to its
/// generator (no finding, not even `missing-docs`), and check's errors still show.
#[test]
fn lint_leaves_generated_files_to_their_generator() {
    use crate::ide::is_generated;
    assert!(is_generated("// Generated by std:template2/generate from template2. Do not edit.\nmodule t;\n"));
    assert!(is_generated("// Generated by gen.ok from a.txt. Do not edit."));
    assert!(!is_generated("// Generated by hand, edit freely.\nmodule t;\n"));
    assert!(!is_generated("module t;\n// Generated by gen.ok from a.txt. Do not edit.\n"));
    assert!(!is_generated("\n// Generated by gen.ok from a.txt. Do not edit.\n"));
    let body = "module gen;\nobject Thing {\n    has size is int;\n    Thing(:size);\n    size() is int { size; }\n    hidden spare() is int { 1; }\n}\nmain() is int { let unused = 1; Thing(size: 1).size(); }\n";
    let codes = |text: &str| {
        let index = inspect(text);
        index.diagnostics.iter().map(|found| (found.code.clone(), found.severity)).collect::<Vec<_>>()
    };
    assert!(codes(body).iter().any(|(code, _)| code.as_deref() == Some("accessor")));
    let generated = format!("// Generated by gen.ok from thing.txt. Do not edit.\n{body}");
    assert_eq!(codes(&generated), []);
    let broken = generated.replace("size; }", "size + \"x\"; }");
    assert!(matches!(codes(&broken).as_slice(), [(None, Severity::Error)]), "{:?}", codes(&broken));
}

fn forwarding_notes(text: &str) -> Vec<(u32, String)> {
    let source = SourceFile::new("/app/main.ok", text).unwrap();
    let mut loader = Memory(HashMap::new());
    let inspection = lowering::inspect(&source, &mut loader, false);
    let mut notes = Vec::new();
    for found in inspection.diagnostics {
        assert_ne!(found.severity, Severity::Error, "{found:?}");
        if found.code.as_deref() == Some("keyed-forwarding") {
            assert_eq!(found.severity, Severity::Note);
            notes.push((found.range.start.line, found.message));
        }
    }
    notes
}

const FORWARDING: &str = r#"module demo;

object Users {
    Users();
    delete(id is int) is string { "delete " + id.string(); }
}

object Payments {
    Payments();
    refund(id is int) is string { "refund " + id.string(); }
}

object Reports {
    Reports();
    monthly() is string { "report"; }
}

object Application {
    Application();
    execute(=> "users/delete", id is int) is string { Users().delete(:id); }
    execute(=> "payments/refund", id is int) is string { Payments().refund(:id); }
    execute(=> "reports/monthly") is string { Reports().monthly(); }
}

main() is int {
    let app = Application();
    app.execute(=> "users/delete", 1).length() + app.execute(=> "payments/refund", 2).length()
        + app.execute(=> "reports/monthly").length();
}
"#;

/// #1635: a keyed family whose every public variant only forwards its parameters to another object's action, over
/// three objects and three actions, gets one note on its first variant, whatever the family is called. Through
/// fields and with a role result too.
#[test]
fn lint_notes_keyed_families_that_only_forward() {
    let notes = forwarding_notes(FORWARDING);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0].0, 19);
    assert_eq!(
        notes[0].1,
        "every one of the 3 keyed variants of `Application.execute` only forwards its parameters to another object's \
         action (`Users.delete`, `Payments.refund`, `Reports.monthly`); do these keys name one behavior, or should \
         callers ask those objects directly?"
    );
    assert_eq!(forwarding_notes(&FORWARDING.replace("execute(", "run(")).len(), 1);
    let fields = FORWARDING
        .replace("    Application();\n", "    has users is Users;\n    has payments is Payments;\n    Application() { users = Users(); payments = Payments(); }\n")
        .replace("Users().delete(:id)", "users.delete(:id)")
        .replace("Payments().refund(:id)", "self.payments.refund(:id)");
    assert!(fields.contains("users.delete(:id)") && fields.contains("self.payments.refund(:id)"), "{fields}");
    assert_eq!(forwarding_notes(&fields).len(), 1, "{fields}");
    // Each variant's string result is coerced to the family's `any`.
    let role = FORWARDING
        .replace(") is string { Users()", ") is any { Users()")
        .replace(") is string { Payments()", ") is any { Payments()")
        .replace(") is string { Reports()", ") is any { Reports()")
        .replace(".length() + app.execute(=> \"payments/refund\", 2).length()\n        + app.execute(=> \"reports/monthly\").length();", ";\n    app.execute(=> \"payments/refund\", 2);\n    app.execute(=> \"reports/monthly\");\n    0;");
    assert_eq!(role.matches(") is any {").count(), 3, "{role}");
    assert_eq!(forwarding_notes(&role).len(), 1, "{role}");
}

/// #1635: what keyed-forwarding leaves alone: an adapted argument, a constant argument, a second statement, a
/// local receiver, one verb behind every key, fewer than three variants, objects or actions, a call back into the
/// same object, a hidden variant's family below three public ones, a hidden object, a role's fake, and ordinary
/// overloads (no keys).
#[test]
fn lint_leaves_keyed_families_that_do_their_own_work() {
    for program in [
        FORWARDING.replace("Users().delete(:id)", "Users().delete(id: id + 1)"),
        FORWARDING.replace("Payments().refund(:id)", "Payments().refund(id: 7)"),
        FORWARDING.replace("Reports().monthly(); }", "let report = Reports(); report.monthly(); }"),
        FORWARDING.replace("Reports().monthly(); }", "\"audit\"; Reports().monthly(); }"),
        FORWARDING.replace("monthly", "read").replace("refund", "read").replace("delete", "read"),
        FORWARDING.replace("    Reports();\n    monthly() is string { \"report\"; }", "    Reports();\n    monthly() is string { \"report\"; }\n    yearly() is string { \"year\"; }").replace("Reports().monthly(); }", "Reports().yearly(); }").replace("Payments().refund(:id)", "Reports().monthly()").replace("execute(=> \"payments/refund\", id is int)", "execute(=> \"payments/refund\")").replace("app.execute(=> \"payments/refund\", 2)", "app.execute(=> \"payments/refund\")"),
        FORWARDING.replace("    execute(=> \"reports/monthly\") is string { Reports().monthly(); }\n", "").replace("\n        + app.execute(=> \"reports/monthly\").length()", ""),
        FORWARDING.replace("Reports().monthly(); }", "self.size(); }\n    size() is string { \"self\"; }"),
        FORWARDING.replace("execute(=> \"reports/monthly\") is string", "hidden execute(=> \"reports/monthly\") is string").replace("\n        + app.execute(=> \"reports/monthly\").length()", ""),
        FORWARDING.replace("object Application {", "hidden object Application {"),
        FORWARDING.replace("execute(=> \"users/delete\", id is int)", "execute(id is int)").replace("execute(=> \"payments/refund\", id is int)", "execute(id is string)").replace("Payments().refund(:id)", "Payments().refund(id: id.length())").replace("execute(=> \"reports/monthly\")", "execute()").replace("app.execute(=> \"users/delete\", 1)", "app.execute(1)").replace("app.execute(=> \"payments/refund\", 2)", "app.execute(\"2\")").replace("app.execute(=> \"reports/monthly\")", "app.execute()"),
    ] {
        assert_eq!(forwarding_notes(&program), [], "{program}");
    }
}

/// #1635: the families real code has are quiet: a catalogue of pages (constructions, as template2 renders), SQL by
/// key (constant queries), and an executor whose variants authorize, keep an idempotency key and return a receipt.
#[test]
fn lint_keeps_catalogues_queries_and_executors_quiet() {
    let catalogue = r#"module app;
role Page { text() is string; }
object A does Page { A(); text() is string { "a"; } }
object B does Page { B(); text() is string { "b"; } }
object C does Page { C(); text() is string { "c"; } }
object Views {
    Views();
    render(=> "a") is Page { A(); }
    render(=> "b") is Page { B(); }
    render(=> "c") is Page { C(); }
}
main() is int { Views().render(=> "a").text().length(); }
"#;
    let queries = r#"module app;
object Db {
    Db();
    rows(sql is string, id is int) is @string { [sql + id.string()]; }
}
object Store {
    has db is Db;
    Store() { db = Db(); }
    find(=> "user", id is int) is @string { db.rows("select * from users where id = ?", id); }
    find(=> "order", id is int) is @string { db.rows("select * from orders where id = ?", id); }
    find(=> "invoice", id is int) is @string { db.rows("select * from invoices where id = ?", id); }
}
main() is int { Store().find(=> "user", 1).size(); }
"#;
    let executor = r#"module app;
object Receipt { has text is string; Receipt(:text); size() is int { text.length(); } }
object Ledger { Ledger(); charge(cents is int) is Receipt { Receipt(text: "charged"); } }
object Mailer { Mailer(); send(to is string) is Receipt { Receipt(text: "sent"); } }
object Archive { Archive(); store(name is string) is Receipt { Receipt(text: "stored"); } }
object Executor {
    has seen is @string;
    Executor() { seen = []; }
    run(=> "charge", key is string, cents is int) is Receipt {
        if seen.contains(key) {
            return Receipt(text: "duplicate");
        }
        Ledger().charge(:cents);
    }
    run(=> "mail", key is string, to is string) is Receipt {
        if key.length() == 0 {
            return Receipt(text: "unauthorized");
        }
        Mailer().send(:to);
    }
    run(=> "archive", key is string, name is string) is Receipt {
        if key.length() == 0 {
            return Receipt(text: "unauthorized");
        }
        Archive().store(:name);
    }
}
main() is int { Executor().run(=> "charge", "k", 1).size(); }
"#;
    for program in [catalogue, queries, executor] {
        assert_eq!(forwarding_notes(program), [], "{program}");
    }
}

/// #1635 (review): targets callers could not be pointed at keep the family quiet: a hidden object, and a role's
/// fake (test code); so does an argument narrowed from one role to another (a check at run time), a parameter
/// handed on twice or not at all, and two verbs among three keys. Ordinary overloads that forward exactly the
/// same way have no keys and stay quiet too.
#[test]
fn lint_keeps_forwarding_to_unreachable_or_checked_targets_quiet() {
    for program in [
        FORWARDING.replace("object Users {", "hidden object Users {"),
        FORWARDING.replace("delete(id is int) is string", "delete(id is int, again is int) is string").replace("Users().delete(:id)", "Users().delete(id: id, again: id)"),
        FORWARDING.replace("execute(=> \"users/delete\", id is int) is string { Users().delete(:id); }", "execute(=> \"users/delete\", id is int, spare is int) is string { Users().delete(:id); }").replace("app.execute(=> \"users/delete\", 1)", "app.execute(=> \"users/delete\", 1, 2)"),
        FORWARDING.replace("    Reports();\n    monthly() is string { \"report\"; }", "    Reports();\n    monthly() is string { \"report\"; }\n    refund(id is int) is string { id.string(); }").replace("execute(=> \"reports/monthly\") is string { Reports().monthly(); }", "execute(=> \"reports/monthly\", id is int) is string { Reports().refund(:id); }").replace("app.execute(=> \"reports/monthly\")", "app.execute(=> \"reports/monthly\", 3)"),
    ] {
        assert_eq!(forwarding_notes(&program), [], "{program}");
    }
    let narrowed = r#"module demo;
role Named { name() is string; }
role Counted { name() is string; count() is int; }
object Item does Named, Counted { Item(); name() is string { "item"; } count() is int { 1; } }
object Users { Users(); delete(who is Named) is string { who.name(); } }
object Payments { Payments(); refund(id is int) is string { id.string(); } }
object Reports { Reports(); monthly() is string { "report"; } }
object Application {
    Application();
    execute(=> "users/delete", who is Counted) is string { Users().delete(:who); }
    execute(=> "payments/refund", id is int) is string { Payments().refund(:id); }
    execute(=> "reports/monthly") is string { Reports().monthly(); }
}
main() is int { Application().execute(=> "users/delete", Item()).length(); }
"#;
    assert_eq!(forwarding_notes(narrowed), [], "{narrowed}");
    let overloads = r#"module demo;
object Users { Users(); delete(id is int) is string { id.string(); } }
object Payments { Payments(); refund(code is string) is string { code; } }
object Reports { Reports(); monthly() is string { "report"; } }
object Application {
    Application();
    execute(id is int) is string { Users().delete(:id); }
    execute(code is string) is string { Payments().refund(:code); }
    execute() is string { Reports().monthly(); }
}
main() is int { let app = Application(); app.execute(1).length() + app.execute("x").length() + app.execute().length(); }
"#;
    assert_eq!(forwarding_notes(overloads), [], "{overloads}");
    let keyed = overloads
        .replace("execute(id is int)", "execute(=> 1, id is int)")
        .replace("execute(code is string)", "execute(=> 2, code is string)")
        .replace("execute() is string", "execute(=> 3) is string")
        .replace("app.execute(1)", "app.execute(=> 1, 1)")
        .replace("app.execute(\"x\")", "app.execute(=> 2, \"x\")")
        .replace("app.execute()", "app.execute(=> 3)");
    assert_eq!(forwarding_notes(&keyed).len(), 1, "the same family with keys: {keyed}");
    let wrapped = narrowed.replace("who is Counted) is string", "who is Item) is string");
    assert_eq!(forwarding_notes(&wrapped).len(), 1, "a role wrap passes the value on: {wrapped}");
    let fake = r#"module demo;
role Reports { monthly() is string; fake { monthly() is string { "fake"; } } }
object Users { Users(); delete(id is int) is string { id.string(); } }
object Payments { Payments(); refund(id is int) is string { id.string(); } }
object Application {
    Application();
    execute(=> "users/delete", id is int) is string { Users().delete(:id); }
    execute(=> "payments/refund", id is int) is string { Payments().refund(:id); }
    execute(=> "reports/monthly") is string { Reports.fake().monthly(); }
}
test "runs" { test.is(Application().execute(=> "reports/monthly"), "fake"); }
"#;
    let source = SourceFile::new("/app/main.ok", fake).unwrap();
    let inspection = lowering::inspect(&source, &mut Memory(HashMap::new()), true);
    assert!(inspection.diagnostics.iter().all(|found| found.severity != Severity::Error), "{:?}", inspection.diagnostics);
    assert!(inspection.diagnostics.iter().all(|found| found.code.as_deref() != Some("keyed-forwarding") && !found.message.contains('$')), "{:?}", inspection.diagnostics);
}

/// #1633 (review): a default value declared in an imported module and expanded at a call here declares its locals
/// and closures in that module: no finding of this file names them (`unused-let`, `snake-case`, `unreachable` in
/// the closure), whether their
/// offsets fall inside this file or past its end (which crashed lint). The same declarations in this file are
/// reported.
#[test]
fn lint_skips_locals_of_imported_defaults() {
    let text = format!("module app;\nimport \"lib\" take A;\n// {}\nmain() is int {{ A().f() + A().g(); }}\n", "x".repeat(300));
    for padding in [0, 600] {
        let library = format!(
            "module lib;\n// {}\nobject A {{ A(); f(x is int = if true {{ let spareValue = 1; 2; }} else {{ 3; }}) is int {{ x; }} \
             g(h is () is int = () is int {{ let otherValue = 1; return 2; 3; }}) is int {{ h(); }} }}\n",
            "y".repeat(padding)
        );
        let file = SourceFile::new("/app/main.ok", text.as_str()).unwrap();
        let mut loader = Memory(HashMap::from([("lib".to_string(), library.clone())]));
        let index = lowering::inspect(&file, &mut loader, false);
        assert!(index.analysed && index.diagnostics.iter().all(|found| found.severity != Severity::Error), "{:?}", index.diagnostics);
        let found: Vec<_> = index.diagnostics.iter().filter(|found| found.code.is_some()).collect();
        assert!(
            found.iter().all(|found| !matches!(found.code.as_deref(), Some("unused-let" | "snake-case" | "unreachable"))),
            "padding {padding}: {found:?}"
        );
        let own = format!("module app;\n{}\nmain() is int {{ A().f() + A().g(); }}\n", library.lines().nth(2).unwrap());
        let codes: Vec<_> = inspect(&own).diagnostics.iter().filter_map(|found| found.code.clone()).collect();
        assert!(
            codes.iter().filter(|code| *code == "unused-let").count() == 2
                && codes.iter().any(|code| code == "snake-case")
                && codes.iter().any(|code| code == "unreachable"),
            "{codes:?}"
        );
    }
}

/// #1634 (review): compiler errors name a keyed action as declared too, not by its internal name.
#[test]
fn errors_name_keyed_actions_as_declared() {
    let index = inspect("module s;\nhidden object Secret { Secret(); }\nobject A { A(); get(=> \"email\") is Secret { Secret(); } }\nmain() is int { 0; }\n");
    let error = index.diagnostics.iter().find(|found| found.message.contains("exposes hidden type")).expect("the leak");
    assert_eq!(error.message, "Public action \"get(=> \"email\")\" of \"A\" exposes hidden type \"Secret\"");
    let index = inspect("module s;\nconst PHONE = \"phone\";\nhidden object Secret { Secret(); }\nobject A { A(); get(=> PHONE) is Secret { Secret(); } }\nmain() is int { 0; }\n");
    let error = index.diagnostics.iter().find(|found| found.message.contains("exposes hidden type")).expect("the leak");
    assert_eq!(error.message, "Public action \"get(=> PHONE)\" of \"A\" exposes hidden type \"Secret\"");
}

/// #1633 (review): only the whole generator mark makes a file generated.
#[test]
fn generated_mark_needs_generator_and_input() {
    use crate::ide::is_generated;
    for text in [
        "// Generated by Do not edit.\n",
        "// Generated by gen.ok. Do not edit.\n",
        "// Generated by  from a.txt. Do not edit.\n",
        "// Generated by gen.ok from . Do not edit.\n",
        "// Generated by gen.ok from a.txt Do not edit.\n",
    ] {
        assert!(!is_generated(text), "{text}");
    }
}

/// #1635 (review): results are coerced the same way: a role wrap of each target's result keeps the family a
/// forwarder; a target whose result is narrowed to the family's role (a check at run time) does its own work.
#[test]
fn lint_forwarding_results_are_wrapped_or_checked() {
    let program = r#"module demo;
role Named { name() is string; }
role Counted { name() is string; count() is int; }
object Item does Named, Counted { Item(); name() is string { "item"; } count() is int { 1; } }
object Users { Users(); delete(id is int) is Item { Item(); } }
object Payments { Payments(); refund(id is int) is Item { Item(); } }
object Reports { Reports(); monthly() is Item { Item(); } }
object Application {
    Application();
    execute(=> "users/delete", id is int) is Named { Users().delete(:id); }
    execute(=> "payments/refund", id is int) is Named { Payments().refund(:id); }
    execute(=> "reports/monthly") is Named { Reports().monthly(); }
}
main() is int { Application().execute(=> "reports/monthly").name().length(); }
"#;
    assert_eq!(forwarding_notes(program).len(), 1, "{program}");
    let narrowed = program.replace("monthly() is Item { Item(); }", "monthly() is Counted { Item(); }");
    assert_ne!(narrowed, program);
    assert_eq!(forwarding_notes(&narrowed), [], "{narrowed}");
}

fn lints_with(library: &str, text: &str) -> Vec<(String, u32)> {
    let file = SourceFile::new("/app/main.ok", text).unwrap();
    let mut loader = Memory(HashMap::from([("lib".to_string(), library.to_string())]));
    let index = lowering::inspect(&file, &mut loader, false);
    assert!(index.diagnostics.iter().all(|found| found.severity != Severity::Error), "{:?}", index.diagnostics);
    index.diagnostics.iter().filter_map(|found| Some((found.code.clone()?, found.range.start.line)))
        .filter(|(code, _)| code != "missing-docs").collect()
}

/// #1642: the findings of a parameter's default value are its declaration's: in its own file once, called or not,
/// and never at a call in another file, whatever the default holds and wherever its offsets fall there.
#[test]
fn lint_reports_a_default_value_where_it_is_declared() {
    let library = "module lib;
enum Side = (left, right);
object A {
    A(n is int = if false { panic \"stop\"; 1; } else { 2; }) { _n = n; }
    has _n is int;
    f(x is int = if false { panic \"stop\"; 2; } else { 3; }) is int { x; }
    g(x is int = if true { match Side.left { case Side.left { 1; } } 2; } else { 3; }) is int { x; }
    h(x is int = A(4).f(if false { panic \"stop\"; 5; } else { 6; })) is int { x; }
}
";
    let own = [("unreachable", 3), ("unreachable", 5), ("non-exhaustive-match", 6), ("unreachable", 7)]
        .map(|(code, line)| (code.to_string(), line));
    assert_eq!(lints_with("module lib;", library), own, "not called");
    let called = format!("{library}main() is int {{ A().f() + A().f() + A().g() + A().h(); }}\n");
    assert_eq!(lints_with("module lib;", &called), own, "called in its file");
    for padding in [0, 40, 400] {
        let importer = format!(
            "module app;\nimport \"lib\" take A;\n// {}\nmain() is int {{ A().f() + A().g() + A().h(); }}\n",
            "x".repeat(padding)
        );
        assert_eq!(lints_with(library, &importer), [], "padding {padding}");
    }
    // What the importer itself writes at such a call is still its own, before and after the default.
    let importer = "module app;\nimport \"lib\" take A;\nmain() is int {\n    A().f(\n        if false { panic \"stop\"; 7; } else { 8; }\n    ) + A().g();\n}\n";
    assert_eq!(lints_with(library, importer), [("unreachable".to_string(), 4)]);
    // A hidden action only a default calls is called.
    let hidden = "module app;\nobject A { A(); hidden spare() is int { 1; } f(x is int = A().g()) is int { x; } g() is int { self.spare(); } }\nmain() is int { A().f(); }\n";
    assert_eq!(lints(hidden).iter().filter(|(code, _)| code == "unused-hidden").count(), 0);
}

/// #1642: the editor's symbols of a file are its own text's: a default expanded from another file adds none, and a
/// default nobody calls has its symbols where it is declared.
#[test]
fn an_expanded_default_adds_no_symbols_to_the_caller() {
    let library = "module lib;\nobject A { A(); f(x is int = A().g()) is int { x; } g() is int { 1; } }\n";
    let text = format!("module app;\nimport \"lib\" take A;\n// {}\nmain() is int {{ A().f(); }}\n", "x".repeat(80));
    let file = SourceFile::new("/app/main.ok", text.as_str()).unwrap();
    let index = lowering::inspect(&file, &mut Memory(HashMap::from([("lib".to_string(), library.to_string())])), false);
    assert!(index.analysed);
    let comment = text.find("//").unwrap()..text.find("\nmain").unwrap();
    assert!(index.symbols.iter().all(|symbol| !comment.contains(&(symbol.span.start as usize))), "{:?}", index.symbols);
    let own = inspect(library);
    let at = library.find("g())").unwrap() as u32;
    assert!(own.symbols.iter().any(|symbol| symbol.span.start == at), "{:?}", own.symbols);
}

/// The lint findings of a text that does not parse, and its syntax errors' count.
fn damaged(text: &str) -> (Vec<(String, u32)>, usize) {
    let inspection = inspect(text);
    assert!(!inspection.parsed && !inspection.analysed && inspection.symbols.is_empty(), "{text}");
    let errors = inspection.diagnostics.iter().filter(|found| found.severity == Severity::Error);
    assert!(errors.clone().all(|found| found.code.as_deref().is_some_and(|code| code != "missing-docs")), "{:?}", inspection.diagnostics);
    let errors = errors.count();
    let found = inspection.diagnostics.iter().filter(|found| found.severity != Severity::Error)
        .map(|found| (found.code.clone().unwrap_or_default(), found.range.start.line)).filter(|(code, _)| code != "missing-docs").collect();
    (found, errors)
}

/// #1641: a syntax error leaves the findings of the declarations that parsed.
#[test]
fn a_syntax_error_keeps_the_findings_of_intact_declarations() {
    let wallet = "module app;
// Money.
object Wallet {
    has cents is int;
    // Of cents.
    Wallet(:cents);
    // The cents.
    amount() is int { cents; }
    // Half.
    half() is int { let spare = 1; return cents * 2; 3; }
}
";
    let whole: Vec<_> = lints(wallet);
    assert_eq!(whole.iter().map(|(code, _)| code.as_str()).collect::<Vec<_>>(), ["accessor", "unused-let", "unreachable"], "{whole:?}");
    for damage in ["main() is int { let x =", "main() is int { let = 1; }\n", "object Other {", "}\n", "object B { B(); f( is int { 1; } }\n"] {
        let (found, errors) = damaged(&format!("{wallet}{damage}"));
        assert_eq!(found, whole, "{damage}");
        assert!(errors >= 1, "{damage}");
    }
    // Damage above the intact declaration.
    let (found, _) = damaged(&wallet.replace("// Money.\n", "object Early { f( }\n// Money.\n"));
    assert_eq!(found.iter().map(|(code, _)| code.as_str()).collect::<Vec<_>>(), ["accessor", "unused-let", "unreachable"]);
    // The public declaration without documentation is said too, and a generated file still says nothing.
    let undocumented = inspect("module app;\nobject Kept { Kept(); }\nmain() is int { let x =");
    assert!(undocumented.diagnostics.iter().any(|found| found.code.as_deref() == Some("missing-docs") && found.range.start.line == 1));
    let generated = inspect(&format!("// Generated by tool from in.txt. Do not edit.\n{wallet}main() is int {{ let x ="));
    assert!(generated.diagnostics.iter().all(|found| found.code.as_deref() == Some("syntax")), "{:?}", generated.diagnostics);
}

/// #1641: what the damaged text may declare or use is not guessed at: no unknown name, and no finding that its
/// absence makes.
#[test]
fn a_damaged_declaration_is_not_missed() {
    for (text, why) in [
        ("module app;\nobject A { A(); f() is int { let n = 1; Lost(n).size(); } }\nobject Lost { size( }\n", "a let the unknown call reads"),
        ("module app;\nimport \"shop/money\" take Money;\nobject A { A(); }\nmain() is int { Money(); let = 1; }\n", "an import used in the damage"),
        ("module app;\nobject A { A(); hidden f() is int { 1; } g() is int { 2; } }\nmain() is int { A().f(; }\n", "a hidden action named in the damage"),
        ("module app;\nobject A does Asked { has n is int; A(:n); size() is int { n; } }\nrole Asked { size( is int; }\n", "an answer to a damaged role"),
        ("module app;\nobject A { has n is Lost; A(:n); size() is Lost { n; } }\nobject Lost { size( }\n", "a field of a damaged type"),
    ] {
        assert_eq!(damaged(text).0, [], "{why}");
    }
    // Truly unused in the whole text, the damaged part included.
    let (found, _) = damaged("module app;\nimport \"shop/money\" take Money;\nobject A { A(); hidden f() is int { 1; } }\nmain() is int { let = 1; }\n");
    assert_eq!(found, [("unused-import".to_string(), 1), ("unused-hidden".to_string(), 2)]);
}

/// #1641: a text cut anywhere, as it is while being typed, is inspected without a crash.
#[test]
fn a_text_cut_anywhere_is_inspected() {
    for text in [MAIN, LIBRARY] {
        for (at, _) in text.char_indices().step_by(5) {
            inspect(&text[..at]);
            // And with some of it gone from the middle.
            let rest = text.char_indices().map(|(at, _)| at).find(|&next| next >= at + 12).unwrap_or(text.len());
            inspect(&[&text[..at], &text[rest..]].concat());
        }
    }
}

#[test]
fn automatic_constructor_uses_the_object_definition_and_named_field_parameters() {
    let text = "module app;\nobject Point { has x is int; has y is int = 0; }\nmain() is int { let p = Point(x: 2); 0; }";
    let inspection = inspect(text);
    let ctor = at(&inspection, text, "Point(x:", 0, 1);
    assert!(ctor.hover.contains("Point(:x is int, :y is int)"), "{}", ctor.hover);
    assert_eq!(ctor.definition.as_ref().unwrap().range.start.line, 1);
    let offset = text.find("); 0;").unwrap() as u32;
    let (label, _, _) = inspection.signature(text, text, offset).unwrap();
    assert_eq!(label, "Point(:x is int, :y is int)");
    let edited = text.replace("x: 2", "x: 2, ");
    let offset = edited.find("); 0;").unwrap() as u32;
    let names = inspection.argument_names(text, &edited, offset);
    assert_eq!(names.iter().map(|item| item.label.as_str()).collect::<Vec<_>>(), ["y:"]);
    let rejected = inspect(&text.replace("x: 2", "2"));
    assert!(rejected.diagnostics.iter().any(|d| d.message.contains("takes named arguments only")));
}

#[test]
fn successor_self_alias_goes_to_its_object() {
    let text = "module app;\nobject Self { Self(); }\nobject Box<T> { Box(); copy() is ^Self {} other() is Self { Self(); } }";
    let inspection = inspect(text);
    for (needle, line) in [("^Self", 2), ("is Self", 1)] {
        let symbol = at(&inspection, text, needle, 0, needle.len() as u32 - 2);
        assert_eq!(symbol.definition.as_ref().unwrap().range.start.line, line);
    }
}

#[test]
fn grouped_delegation_navigation() {
    let text = "module app;\nobject T { T(); f() is int { 1; } }\nobject W { has store is T; W(:store); by store {\n f() is int;\n } }";
    let inspection = inspect(text);
    assert!(at(&inspection, text, "by store", 0, 4).hover.contains("has store"));
    let bad = inspect(&text.replace("f() is int;", "f() is bool;"));
    assert!(bad.diagnostics.iter().any(|d| d.message.contains("signature mismatch") && d.range.start.line == 3));
}

#[test]
fn cap_bindings_distinguish_computed_fields_and_local_renames() {
    let text = r#"module app;
object Card {
    Card();
    shows Public {
        id is int { 1; }
        name is string { "Ada"; }
    }
}
main() is int {
    let (:id as key, :name) = Card()::Public;
    key + name.length();
}"#;
    let inspection = inspect(text);
    let field = at(&inspection, text, ":id as", 0, 1);
    assert!(!field.local);
    assert!(field.hover.contains("Public::id is int"));
    assert_eq!(field.definition.as_ref().unwrap().range.start.line, 4);
    let alias = at(&inspection, text, "key +", 0, 0);
    assert!(alias.local);
    assert_eq!(alias.definition.as_ref().unwrap().range.start.line, 9);
    let mut edited = text.to_owned();
    for (occurrence, new) in [("key +", "number"), ("name.length", "label")] {
        let position = edited.find(occurrence).unwrap() as u32;
        let fresh = inspect(&edited);
        let occurrences = fresh.occurrences(position);
        assert_eq!(occurrences.len(), 2);
        for symbol in occurrences.into_iter().rev() {
            let (span, replacement) = symbol.rename_edit(&edited, new);
            edited.replace_range(span.range(), &replacement);
        }
    }
    assert!(edited.contains("let (:id as number, :name as label) = Card()::Public;"));
    assert!(edited.contains("number + label.length();"));
    assert!(!inspect(&edited).diagnostics.iter().any(|d| d.severity == Severity::Error));
}

#[test]
fn completion_offers_only_the_current_capability_keyword() {
    let words = complete::keywords();
    assert!(words.iter().any(|word| word.label == "shows"));
    assert!(!words.iter().any(|word| word.label == "cap"));
}

/// #1814: `::` after an object offers its views, after a view its computed fields; an action never follows it.
#[test]
fn views_and_their_fields_complete_after_two_colons() {
    let source = "module main;\nobject Customer {\n    has name is string;\n    has age is int;\n    shows Card { title is string { name; } }\n    older() is int { age + 1; }\n}\nobject Box<T> {\n    has item is T;\n    shows Lid { held is T { item; } }\n}\nshows Customer::Record { stored is string { Customer::name; } }\nmain() is int {\n    let customer = Customer(name: \"Ada\", age: 36);\n    let box is Box<int> = Box(item: 1);\n    let card = customer::Card;\n    0;\n}\n";
    let inspection = inspect(source);
    let after = |from: &str, to: &str, marker: &str| -> Vec<String> {
        let edited = source.replacen(from, to, 1);
        assert_ne!(edited, source);
        let offset = (edited.find(marker).unwrap() + marker.len()) as u32;
        let found = inspection.complete(source, &edited, offset);
        found.into_iter().map(|found| format!("{}: {}", found.label, found.detail)).collect()
    };
    let views = ["Card: Customer::Card", "Record: Customer::Record"];
    assert_eq!(after("    0;", "    customer::\n    0;", "    customer::"), views);
    assert_eq!(after("    0;", "    customer::Ca\n    0;", "    customer::Ca"), views);
    assert_eq!(after("    0;", "    let (:title) = customer::;\n    0;", "= customer::"), views);
    assert_eq!(after("    0;", "    customer::Card::\n    0;", "customer::Card::"), ["title: string"]);
    assert_eq!(after("    0;", "    card::\n    0;", "    card::"), ["title: string"]);
    assert_eq!(after("    0;", "    box::\n    0;", "    box::"), ["Lid: Box<int>::Lid"]);
    assert_eq!(after("    0;", "    box::Lid::\n    0;", "box::Lid::"), ["held: int"]);
    assert_eq!(after("Customer::name; }", "Customer::; }", "{ Customer::"), ["Card: Customer::Card", "Record: Customer::Record", "name: string", "age: int"]);
    assert_eq!(after("    0;", "    customer.\n    0;", "    customer."), ["older: () is int"]);
}

/// #1813: a field selected from a view is left out, not renamed: `:_name` would be another field.
#[test]
fn an_unread_selected_field_is_left_out_of_the_selection() {
    let source = "module main;\nobject Card {\n    has id is int;\n    shows Public { number is int { id; } label is string { \"a\"; } mark is int { 1; } }\n}\nmain() is int {\n    let (:number, :label, :mark as other) = Card(id: 1)::Public;\n    number;\n}\n";
    let found: Vec<String> = inspect(source).diagnostics.into_iter().map(|found| found.message).filter(|text| text.contains("never")).collect();
    assert_eq!(found, ["`label` is never read (leave it out of the selection)", "`other` is never read (name it `_other` if that is intended)"]);
}
