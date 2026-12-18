//! Regex literals (#1546): every mistake names the text to write instead, and that text is right: the program with
//! it compiles.

use okkama_compiler::commands;
use okkama_compiler::ide::{Diagnostic, LineIndex, Severity};
use okkama_compiler::lowering::{LoadedModule, ModuleLoader};
use okkama_compiler::source::SourceFile;
use okkama_compiler::syntax::{self, ParseOptions, prune};

struct Std;

impl ModuleLoader for Std {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<LoadedModule>, String> {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std").join(format!("{path}.ok"));
        let Ok(text) = std::fs::read_to_string(&file) else { return Ok(None) };
        let source = SourceFile::new(file.display().to_string(), text).map_err(|error| error.to_string())?;
        let program = syntax::parse(&source, &ParseOptions::default()).map_err(|error| format!("{path}: {error:?}"))?;
        Ok(Some(LoadedModule { id: source.name().to_string(), program: prune::strip_test_items(program), source }))
    }

    fn folder(&mut self, folder: &str, _importer: &str) -> Option<std::collections::BTreeMap<String, String>> {
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std").join(folder);
        let files = std::fs::read_dir(directory).ok()?.filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_str()?.strip_suffix(".ok")?.to_string();
            Some((name, path.display().to_string()))
        });
        Some(files.collect())
    }

    fn read(&mut self, id: &str) -> Option<String> {
        std::fs::read_to_string(id).ok()
    }
}

/// A program whose `main` is `line`, after a string `line` and an output `out`.
fn program(line: &str) -> String {
    format!(
        "module app v1.0.0;\n\nmain() is int {{\n    let out = std.io.stdout.Stdout();\n    let line = \"text\";\n    {line}\n    out.writeln(line);\n    0;\n}}\n"
    )
}

fn errors(text: &str) -> Vec<Diagnostic> {
    let source = SourceFile::new("app.ok".to_string(), text.to_string()).unwrap();
    let found = commands::inspect(&source, &mut |_| Std).diagnostics;
    found.into_iter().filter(|found| found.severity == Severity::Error).collect()
}

/// `text` with the fix of `found`.
fn mended(text: &str, found: &Diagnostic) -> Option<String> {
    let fix = found.fix.as_ref()?;
    let lines = LineIndex::new(text);
    let (start, end) = (lines.offset(fix.range.start) as usize, lines.offset(fix.range.end) as usize);
    Some(format!("{}{}{}", &text[..start], fix.text, &text[end..]))
}

/// What is written, a part of the first message, and the line after every suggestion (`""`: there is none to make).
const MISTAKES: &[(&str, &str, &str)] = &[
    // The command and the flags.
    (r"let a = line =~ /\d+/;", "A regex starts with its command", r"let a = line =~ m/\d+/;"),
    ("let a = line =~ m/a/q;", "There is no flag \"q\"", "let a = line =~ m/a/;"),
    ("let a = line =~ s/a/b/r;", "a substitution always returns a new string", "let a = line =~ s/a/b/;"),
    ("let a = line =~ s/a/b/e;", "There is no flag \"e\"", "let a = line =~ s/a/b/;"),
    ("let a = line =~ m/a/ii;", "The flag \"i\" is written twice", "let a = line =~ m/a/i;"),
    ("let a = qr/a/g;", "qr/…/ has no flag \"g\"", "let a = qr/a/;"),
    ("let a = line =~ qr/a/;", "After \"=~\" comes m/…/", "let a = line =~ m/a/;"),
    ("let a = line !~ s/a/b/;", "a replacement takes \"=~\"", "let a = line =~ s/a/b/;"),
    ("let a = line !~ m/a/g;", "the flag \"g\" has no use", "let a = line !~ m/a/;"),
    ("let a = line =~ tr/a/b/;", "There is no tr/…/…/", ""),
    // Where the literal ends.
    ("let a = line =~ m/^/usr/bin/i;", "A \"/\" inside a regex ends it", "let a = line =~ m{^/usr/bin}i;"),
    ("let a = line =~ m/[^/]+/;", "A \"/\" inside a regex ends it", "let a = line =~ m{[^/]+};"),
    ("let a = line =~ m!abc!;", "A regex stands between slashes", "let a = line =~ m{abc};"),
    ("let a = line =~ m(abc)i;", "A regex stands between slashes", "let a = line =~ m{abc}i;"),
    ("let a = line =~ m/a;", "The pattern has no closing \"/\"", ""),
    ("let a = line =~ m//;", "An empty pattern matches at every place", "let a = line =~ m/^$/;"),
    // The pattern.
    (r"let a = line =~ m/a(?=b)/;", "A pattern cannot look ahead", ""),
    (r"let a = line =~ m/(?<!b)a/;", "A pattern cannot look behind", ""),
    (r"let a = line =~ m/(a)\1/;", r"A pattern cannot refer to its own group \1", ""),
    ("let a = line =~ m/(?P<x>a)/;", "A named group is written (?<name>…)", "let a = line =~ m/(?<x>a)/;"),
    ("let a = line =~ m/(?'x'a)/;", "A named group is written (?<name>…)", "let a = line =~ m/(?<x>a)/;"),
    ("let a = line =~ m/(?<first-name>a)/;", "The name of a group is a letter", "let a = line =~ m/(?<first_name>a)/;"),
    ("let a = line =~ m/(?<x>a)|(?<x>b)/;", "two groups named \"x\"", ""),
    ("let a = line =~ m/(?i)a/;", "Flags stand after the regex", "let a = line =~ m/a/i;"),
    ("let a = line =~ m/(?>a)/;", "An atomic group is not needed", "let a = line =~ m/(?:a)/;"),
    (r"let a = line =~ m/\Aab\z/;", "The start of the text is \"^\"", "let a = line =~ m/^ab$/;"),
    (r"let a = line =~ m/[[:alpha:]]+\h/;", "There is no class [:alpha:]", r"let a = line =~ m/[\p{Alphabetic}]+[ \t]/;"),
    ("let a = line =~ m/\\u0041/;", r"A character code in a pattern is \x{…}", r"let a = line =~ m/\x{0041}/;"),
    (r"let a = line =~ m/a\y/;", r"There is no escape \y", "let a = line =~ m/ay/;"),
    (r"let a = line =~ m/\p{Greec}/;", "There is no Unicode property \"Greec\"", ""),
    ("let a = line =~ m/a++/;", "\"+\" after a quantifier is not needed", "let a = line =~ m/a+/;"),
    ("let a = line =~ m/*a/;", "There is nothing before \"*\" to repeat", r"let a = line =~ m/\*a/;"),
    ("let a = line =~ m/a{,3}/;", "starts with its least number", "let a = line =~ m/a{0,3}/;"),
    ("let a = line =~ m/a{5,2}/;", "from the smaller number to the larger one", "let a = line =~ m/a{2,5}/;"),
    ("let a = line =~ m/a{2/;", "After \"{\" comes a count", r"let a = line =~ m/a\{2/;"),
    ("let a = line =~ m/(ab/;", "\"(\" has no closing \")\"", ""),
    ("let a = line =~ m/ab)/;", "\")\" closes nothing", r"let a = line =~ m/ab\)/;"),
    ("let a = line =~ m/[z-a]/;", "A range in a class goes from the smaller character", "let a = line =~ m/[a-z]/;"),
    ("let a = line =~ m/[abc/;", "\"[\" has no closing \"]\"", ""),
    // The replacement.
    (r"let a = line =~ s/(a)/\1\1/;", "written with a dollar sign", "let a = line =~ s/(a)/$1$1/;"),
    (r"let a = line =~ s/a/\$\$/;", "A dollar sign in a replacement is written twice", "let a = line =~ s/a/$$$$/;"),
    ("let a = line =~ s/(a)/$2/;", "There is no group $2: the pattern has one group, $1", ""),
    ("let a = line =~ s/a/cost $5/;", "There is no group $5", "let a = line =~ s/a/cost $$5/;"),
    ("let a = line =~ s/(?<word>a)/$word/;", "written in braces", "let a = line =~ s/(?<word>a)/${word}/;"),
    ("let a = line =~ s/(?<word>a)/${wrd}/;", "There is no group \"wrd\"", "let a = line =~ s/(?<word>a)/${word}/;"),
    ("let a = line =~ s/a/$&/;", "The whole match in a replacement is $0", "let a = line =~ s/a/$0/;"),
    (r"let a = line =~ s/a/\U$0/;", "does not change the case of letters", ""),
    // What stands around the regex.
    (r#"let a = line =~ "\\d+";"#, "comes a regex, not a string", r"let a = line =~ m/\d+/;"),
    ("let re = qr/a/; let a = line =~ re;", "A Regex in a variable is asked itself", "let re = qr/a/; let a = re.found(line);"),
    ("let re = qr/a/; let a = line !~ re;", "A Regex in a variable is asked itself", "let re = qr/a/; let a = !re.found(line);"),
    (r#"let a = line + "x" =~ m/a/;"#, "binds tighter than \"+\"", r#"let a = (line + "x") =~ m/a/;"#),
    ("let a = !line =~ m/a/;", "\"!\" takes only what stands before \"=~\"", "let a = line !~ m/a/;"),
    (r"let a = m/\d+/;", "A regex needs the text it looks at", r"let a = qr/\d+/;"),
    ("let a = line == m/a/;", "A regex needs the text it looks at", "let a = line =~ m/a/;"),
    ("let a = line != m/a/;", "A regex needs the text it looks at", "let a = line !~ m/a/;"),
    ("let a = 5 =~ m/a/;", "A regex looks at a string, not at int", "let a = string(5) =~ m/a/;"),
    // Groups.
    ("let a = line =~ m/(a)(b)/;", "A match with several groups gives each a name", "let a = line =~ m/(?<first>a)(?<second>b)/;"),
    ("let a = line =~ m/(?<x>a)(b|c)/;", "This group has no name", "let a = line =~ m/(?<x>a)(?:b|c)/;"),
    ("let a = line =~ m/(?<line>a)/;", "\"line\" is already a variable here", "let a = line =~ m/(?<found_line>a)/;"),
    ("let a = line =~ m/(?<match>a)/;", "\"match\" is a word of the language", "let a = line =~ m/(?<found_match>a)/;"),
    ("if line =~ m/(?<x>a)/ { out.writeln(x); } else { out.writeln(x); }", "The group \"x\" has no value here", ""),
    ("if line =~ m/(?<x>a)/ || x == \"a\" { out.writeln(line); }", "The group \"x\" has no value here", ""),
    ("if line !~ m/(?<x>a)/ { out.writeln(x); }", "The group \"x\" has no value here", ""),
    // Conditions, loops and statements.
    ("if line =~ m/(a)/ { out.writeln(line); }", "To only test, do not capture", "if line =~ m/a/ { out.writeln(line); }"),
    ("confirm line =~ m/(a)/ else panic \"x\";", "To only test, do not capture", "confirm line =~ m/a/ else panic \"x\";"),
    ("if !(line =~ m/(a)/) { out.writeln(line); }", "not a bool", "if line !~ m/a/ { out.writeln(line); }"),
    ("if line =~ m/a/g { out.writeln(line); }", "the flag \"g\" asks for every match", "if line =~ m/a/ { out.writeln(line); }"),
    ("if line =~ s/a/b/g { out.writeln(line); }", "s/…/…/ gives the new string", "if line =~ m/a/ { out.writeln(line); }"),
    ("if qr/a/ { out.writeln(line); }", "A regex needs the text it looks at: text =~ m/a/", ""),
    ("for line =~ m/a/ -> found { out.writeln(line); }", "which the flag \"g\" asks for", "for line =~ m/a/g -> found { out.writeln(line); }"),
    ("line =~ s/a/b/;", "The new string is not used", "let changed = line =~ s/a/b/;"),
    ("line =~ m/(?<x>a)/;", "The match is not used", "confirm line =~ m/(?<x>a)/ else panic \"no match\";"),
    ("line =~ m/a/;", "The result of the match is not used", ""),
    ("let a is string = line =~ m/(a)/;", "The text may have no match", "let a is string = line =~ m/(a)/ else \"\";"),
    ("let a is string = line =~ m/a/;", "A match is a bool", "let a is string = line =~ m/(a)/ else \"\";"),
    ("let a = \"x\" + line =~ m/(a)/ + \"y\";", "A match may find no text", "let a = \"x\" + (line =~ m/(a)/ else \"\") + \"y\";"),
    ("let a = line =~ m/a/ + \"y\";", "A match may find no text", "let a = (line =~ m/(a)/ else \"\") + \"y\";"),
    ("let a = line =~ m/a/ else \"x\";", "This match has no group", "let a = line =~ m/(a)/ else \"x\";"),
    ("let a = line =~ m/(?<x>a)/ else \"x\";", "This match names its group", "let a = line =~ m/(a)/ else \"x\";"),
    // Regex cases (#1580).
    ("let a = match line { case m/a/g: 1; case _: 2; };", "A regex case tests one match", "let a = match line { case m/a/: 1; case _: 2; };"),
    ("let a = match line { case m/(a)/: 1; case _: 2; };", "A regex case binds named groups only", "let a = match line { case m/a/: 1; case _: 2; };"),
    ("let a = match line { case m/(?<x>a)(b)/: x; case _: \"\"; };", "A regex case binds named groups only", "let a = match line { case m/(?<x>a)b/: x; case _: \"\"; };"),
    ("let n = 5; let a = match n { case m/5/: 1; case _: 2; };", "A regex case looks at a string", "let n = 5; let a = match string(n) { case m/5/: 1; case _: 2; };"),
    ("let a = match line { case m/a/q: 1; case _: 2; };", "There is no flag \"q\"", "let a = match line { case m/a/: 1; case _: 2; };"),
    ("let a = match line { case m/(?<line>a)/: 1; case _: 2; };", "\"line\" is already a variable here", "let a = match line { case m/(?<found_line>a)/: 1; case _: 2; };"),
    ("let a = match line { case m/a/ if 1: 1; case _: 2; };", "Guard must be bool, got int", ""),
    ("let a = match line { case m/a/: 1; };", "match over string cannot cover every value", ""),
    ("let a = match line { case m/.*/: 1; };", "match over string cannot cover every value", ""),
    ("let a = match line { case m/(?<x>a)/: 1; case _: 2; }; out.writeln(x);", "in the guard and body of \"case m/…/\"", ""),
    ("let a = match line { case m/(?<x>a)/: 1; case _: x.length(); };", "The group \"x\" has no value here", ""),
    // Habits of other languages.
    ("let a = line.contains(qr/,/);", "takes a string, not a Regex", "let a = line =~ m/,/;"),
    ("let a = line.split(/,/);", "A regex needs the text it looks at", "let a = qr/,/.parts(line);"),
    ("let a = line.find(qr/,/);", "takes a string, not a Regex", "let a = qr/,/.first(line);"),
    ("let a = line.replace(/,/, \";\");", "A regex needs the text it looks at", "let a = line =~ s/,/;/g;"),
    ("let a = line.replace_first(qr/,/, \";\");", "takes a string, not a Regex", "let a = line =~ s/,/;/;"),
    ("let a = line.starts_with(qr/a|b/);", "takes a string, not a Regex", "let a = line =~ m/^(?:a|b)/;"),
    ("let a = line == qr/a/;", "A text is not compared with a regex", "let a = line =~ m/a/;"),
    ("let re = qr/a/; let a = re != line;", "A text is not compared with a regex", "let re = qr/a/; let a = !re.found(line);"),
    ("let a = qr/a/.test(line);", "Object \"Regex\" has no action \"test\"", "let a = qr/a/.found(line);"),
    ("let a = qr/a/.exec(line);", "Object \"Regex\" has no action \"exec\"", "let a = qr/a/.first(line);"),
    ("let a = $1;", "There is no $1", ""),
    ("let a = $line;", "A variable is written without \"$\"", "let a = line;"),
];

#[test]
fn every_mistake_shows_the_text_to_write_and_that_text_compiles() {
    let mut wrong = Vec::new();
    for (line, part, expected) in MISTAKES {
        let mut text = program(line);
        let mut found = errors(&text);
        let Some(first) = found.first().cloned() else {
            wrong.push(format!("{line}\n    no error"));
            continue;
        };
        if !first.message.contains(part) {
            wrong.push(format!("{line}\n    says: {}", first.message));
        }
        if found.len() > 1 {
            wrong.push(format!("{line}\n    one mistake, several errors: {:?}", found.iter().map(|found| &found.message).collect::<Vec<_>>()));
        }
        if expected.is_empty() {
            if let Some(fix) = &first.fix {
                wrong.push(format!("{line}\n    an unexpected fix: {}", fix.text));
            }
            continue;
        }
        for _ in 0..3 {
            let Some(next) = found.first().and_then(|found| mended(&text, found)) else { break };
            text = next;
            found = errors(&text);
        }
        if text != program(expected) || !found.is_empty() {
            let written = text.lines().nth(5).unwrap_or_default().trim().to_string();
            wrong.push(format!("{line}\n    becomes: {written}\n    errors: {:?}", found.iter().map(|found| &found.message).collect::<Vec<_>>()));
        }
    }
    assert!(wrong.is_empty(), "{} of {}:\n{}", wrong.len(), MISTAKES.len(), wrong.join("\n"));
}

/// The message holds the same text as the fix, for those who read it in a terminal.
#[test]
fn the_message_shows_its_fix() {
    for (line, _, expected) in MISTAKES.iter().filter(|(.., expected)| !expected.is_empty()) {
        let found = errors(&program(line));
        let fix = found[0].fix.as_ref().unwrap_or_else(|| panic!("{line}: no fix, {expected} expected"));
        assert!(found[0].message.contains(&fix.text), "{line}: {:?} is not in {:?}", fix.text, found[0].message);
    }
}

/// #1576: the named groups a `for` guard proves are variables of the body, for one step, and not after the loop.
#[test]
fn the_groups_of_a_for_guard_live_in_its_body() {
    let inside = program(r#"for ["a=1"] -> l if l =~ m/^(?<k>\w+)=(?<v>\d*)$/ && k != "x" { out.writeln(k + v); }"#);
    assert!(errors(&inside).is_empty(), "{:?}", errors(&inside));
    let after = program(r#"for ["a=1"] -> l if l =~ m/^(?<k>\w+)=/ { } out.writeln(k);"#);
    let found: Vec<String> = errors(&after).into_iter().map(|found| found.message).collect();
    assert!(found.iter().any(|message| message.contains("The group \"k\" has no value here")), "{found:?}");
}

/// #1569: the groups of a guard's match are names in its element or entry alone.
#[test]
fn the_groups_of_a_literal_guard_live_in_its_part() {
    let inside = program(r#"let l = "a=1"; let m = [k: v if l =~ m/^(?<k>\w+)=(?<v>\d*)$/]; let a = [k if l =~ m/^(?<k>\w+)=/]; out.writeln(m.size().string() + a.join(""));"#);
    assert!(errors(&inside).is_empty(), "{:?}", errors(&inside));
    let after = program(r#"let l = "a=1"; let a = [k if l =~ m/^(?<k>\w+)=/, k]; out.writeln(a.join(""));"#);
    let found: Vec<String> = errors(&after).into_iter().map(|found| found.message).collect();
    assert!(found.iter().any(|message| message.contains("The group \"k\" has no value here") && message.contains("in the element of \"[x if text =~ m/…/]\"")), "{found:?}");
}

/// #1580: the groups of a regex case are variables of its guard and body; each case has its own.
#[test]
fn the_groups_of_a_regex_case_live_in_its_guard_and_body() {
    let inside = program(r#"let a = match line { case m/^(?<k>\w+)(?:=(?<v>.*))?$/ if k != "x": k + (v else ""); case m/(?<k>.)/: k; case _: ""; }; out.writeln(a);"#);
    assert!(errors(&inside).is_empty(), "{:?}", errors(&inside));
}
