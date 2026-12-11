//! #1220: Unicode property classes of Dialect 1: their spellings, where they may stand, how they fail, and the
//! generated tables against the pinned UCD 17.0.0 files and Rust's own Unicode 17.0.0 tables.

use super::*;

/// What `pattern` compiles to, in words: the property matchers of a compiled pattern, or its failure.
fn outcome(pattern: &str) -> String {
    match compile_pattern(pattern, false) {
        Ok(nfa) => {
            let mut found = Vec::new();
            for instruction in &nfa.instructions {
                collect(instruction.matcher.as_ref(), &mut found);
            }
            found.join(" ")
        }
        Err(CompileFailure::Syntax(offset)) => format!("syntax at {offset}"),
        Err(CompileFailure::UnknownProperty(offset, length)) => {
            let name: String = pattern.chars().skip(offset as usize).take(length as usize).collect();
            format!("unknown {name:?} at {offset}")
        }
        Err(CompileFailure::Limit(kind, _)) => format!("limit {kind}"),
    }
}

fn collect(matcher: Option<&Matcher>, found: &mut Vec<String>) {
    match matcher {
        Some(Matcher::Property { property, negate }) => {
            found.push(format!("{}{property:?}", if *negate { "!" } else { "" }))
        }
        Some(Matcher::Class { negate, members }) => {
            found.push(format!("[{}", if *negate { "^" } else { "" }));
            for member in members {
                collect(Some(member), found);
            }
            found.push("]".into());
        }
        _ => {}
    }
}

fn script(name: &str) -> u8 {
    unicode::SCRIPTS.iter().position(|short| *short == name).expect("script") as u8
}

fn category(names: &[&str]) -> Property {
    Property::Category(names.iter().fold(0, |mask, name| {
        mask | (1 << unicode::CATEGORIES.iter().position(|short| short == name).expect("category"))
    }))
}

#[test]
fn every_spelling_of_the_contract_names_its_property() {
    let lu = format!("{:?}", category(&["Lu"]));
    let letter = format!("{:?}", category(&["Lu", "Ll", "Lt", "Lm", "Lo"]));
    let greek = format!("Script({})", script("Grek"));
    let alphabetic = "Binary(0)".to_string();
    for (pattern, expected) in [
        ("\\p{L}", letter.clone()),
        ("\\p{Letter}", letter.clone()),
        ("\\pL", letter.clone()),
        ("\\p{Lu}", lu.clone()),
        ("\\p{Uppercase_Letter}", lu.clone()),
        ("\\p{Script=Greek}", greek.clone()),
        ("\\p{sc=Greek}", greek.clone()),
        ("\\p{sc=Grek}", greek.clone()),
        ("\\p{scx=Greek}", format!("ScriptExtension({})", script("Grek"))),
        ("\\p{Alphabetic}", alphabetic.clone()),
        ("\\p{Alpha}", alphabetic.clone()),
        ("\\p{White_Space}", "Binary(1)".into()),
        ("\\p{space}", "Binary(1)".into()),
        ("\\p{WSpace}", "Binary(1)".into()),
        ("\\p{Uppercase}", "Binary(2)".into()),
        ("\\p{Upper}", "Binary(2)".into()),
        ("\\p{Lowercase}", "Binary(3)".into()),
        ("\\p{Emoji}", "Binary(4)".into()),
        // Loose matching: ASCII case, `_`, `-` and spaces do not count, on both sides of `=`.
        ("\\p{uppercase letter}", lu.clone()),
        ("\\p{UPPERCASE-LETTER}", lu.clone()),
        ("\\p{u_p-p e_rCASE_letter}", lu.clone()),
        ("\\p{lu}", lu.clone()),
        ("\\pl", letter.clone()),
        ("\\p{ S-c_RIPT = g r e e k }", greek.clone()),
        ("\\p{SCX=grek}", format!("ScriptExtension({})", script("Grek"))),
        ("\\p{white space}", "Binary(1)".into()),
        // `\pL` takes one letter: `\pLu` is a letter class and a `u`.
        ("\\pLu", letter.clone()),
    ] {
        assert_eq!(outcome(pattern), format!("{expected}"), "{pattern}");
    }
    assert_eq!(outcome("\\P{L}"), format!("!{letter}"));
    assert_eq!(outcome("\\PL"), format!("!{letter}"));
    assert_eq!(outcome("\\P{sc=Greek}"), format!("!{greek}"));
}

#[test]
fn a_property_stands_inside_a_class_like_a_shorthand() {
    let lu = format!("{:?}", category(&["Lu"]));
    let nd = format!("{:?}", category(&["Nd"]));
    assert_eq!(outcome("[\\p{Lu}\\p{Nd}_]"), format!("[ {lu} {nd} ]"));
    assert_eq!(outcome("[^\\P{Lu}x]"), format!("[^ !{lu} ]"));
    // Not a range endpoint, like `\d`: after a property `-` is a member; a range to one is refused after it.
    assert_eq!(outcome("[\\p{Lu}-z]"), format!("[ {lu} ]"));
    assert_eq!(outcome("[a-\\p{Lu}]"), "syntax at 9");
    // In verbose mode the braces keep their spaces: the name is read whole.
    let verbose = compile_pattern(" \\p{ Upper case } # a comment", true).expect("verbose");
    assert!(verbose.instructions.iter().any(|instruction| matches!(
        instruction.matcher,
        Some(Matcher::Property { property: Property::Binary(2), negate: false })
    )));
}

#[test]
fn a_malformed_or_unknown_property_is_a_syntax_error_at_its_offset() {
    for (pattern, expected) in [
        ("\\p{Foo}", "unknown \"Foo\" at 3"),
        ("ab\\P{Foo}", "unknown \"Foo\" at 5"),
        ("[a\\p{Foo bar}]", "unknown \"Foo bar\" at 5"),
        ("\\pX", "unknown \"X\" at 2"),
        ("\\p{sc=Foo}", "unknown \"sc=Foo\" at 3"),
        ("\\p{Script=}", "unknown \"Script=\" at 3"),
        ("\\p{sc=Greek=Latin}", "unknown \"sc=Greek=Latin\" at 3"),
        ("\\p{Foo=Greek}", "unknown \"Foo=Greek\" at 3"),
        ("\\p{=Greek}", "unknown \"=Greek\" at 3"),
        // Spellings the contract leaves out (#1220): no `gc=`, no long `Script_Extensions=`, no bare script, no
        // `is` prefix, no other binary property, no `=Yes`.
        ("\\p{gc=Lu}", "unknown \"gc=Lu\" at 3"),
        ("\\p{General_Category=Lu}", "unknown \"General_Category=Lu\" at 3"),
        ("\\p{Script_Extensions=Greek}", "unknown \"Script_Extensions=Greek\" at 3"),
        ("\\p{Greek}", "unknown \"Greek\" at 3"),
        ("\\p{IsLu}", "unknown \"IsLu\" at 3"),
        ("\\p{Any}", "unknown \"Any\" at 3"),
        ("\\p{Alphabetic=Yes}", "unknown \"Alphabetic=Yes\" at 3"),
        // Only ASCII folds: the Kelvin sign is not a `k`, a Greek mu is not a `u`.
        ("\\p{L\u{3bc}}", "unknown \"L\u{3bc}\" at 3"),
        ("\\p{\u{212a}}", "unknown \"\u{212a}\" at 3"),
        // Negation is `\P` only; an empty, unclosed or missing name is plain syntax.
        ("\\p{^Lu}", "syntax at 3"),
        ("\\P{^Lu}", "syntax at 3"),
        ("\\p{}", "syntax at 3"),
        ("\\p{Lu", "syntax at 5"),
        ("\\p{Lu)", "syntax at 6"),
        ("\\p", "syntax at 2"),
        ("x\\P", "syntax at 3"),
        ("\\p1", "syntax at 2"),
        ("\\p{", "syntax at 3"),
        ("\\p\u{e9}", "syntax at 2"),
        ("[\\p]", "syntax at 3"),
    ] {
        assert_eq!(outcome(pattern), expected, "{pattern}");
    }
}

/// A property's set for the code points ScriptExtensions.txt and the other files spot: one or more per property.
#[test]
fn known_code_points_have_their_properties() {
    let named = |name: &str| Property::named(name).unwrap_or_else(|| panic!("{name}"));
    for (name, inside, outside) in [
        ("Lu", "AΩД\u{1d400}", "a1 \u{3c9}"),
        ("Ll", "aωд\u{df}", "A1"),
        ("Lt", "\u{1c5}\u{1f88}", "\u{1c4}\u{1c6}"),
        ("L", "aΩ中\u{30fc}", "1_ \u{300}"),
        ("LC", "aA\u{1c5}", "中"),
        ("M", "\u{300}\u{903}\u{20dd}", "a"),
        ("Nd", "0\u{663}\u{ff19}", "\u{2160}\u{bd}"),
        ("N", "0\u{2160}\u{bd}", "a"),
        ("P", "!-()_\u{bf}", "+$"),
        ("S", "+$\u{a9}\u{1f600}", "!"),
        ("Zs", " \u{a0}\u{3000}", "\t\n\u{2028}"),
        ("Z", " \u{2028}\u{2029}", "\t"),
        ("Cc", "\0\t\u{85}", " "),
        ("Cf", "\u{200b}\u{feff}\u{ad}", "a"),
        ("Co", "\u{e000}\u{f8ff}\u{10fffd}", "a"),
        ("Cn", "\u{378}\u{10ffff}\u{e01f0}", "a\u{e000}"),
        ("C", "\0\u{200b}\u{378}\u{e000}", "a"),
        ("sc=Greek", "αΩ\u{1f00}", "a\u{300}1"),
        ("sc=Latin", "aZ\u{e9}\u{ff41}", "α1"),
        ("sc=Cyrillic", "дЯ\u{1c80}", "a"),
        ("sc=Han", "中\u{3005}\u{20000}", "\u{30fc}a"),
        ("sc=Common", "1 !\u{30fc}\u{640}", "a\u{300}"),
        ("sc=Inherited", "\u{300}\u{951}", "a"),
        ("sc=Unknown", "\u{378}\u{10ffff}", "a"),
        // New in Unicode 17.0.0.
        ("sc=Sidetic", "\u{10940}\u{10959}", "a"),
        ("sc=Tai_Yo", "\u{1e6c0}\u{1e6e3}", "a"),
        ("scx=Hira", "\u{3042}\u{30fc}", "a\u{30a2}"),
        ("scx=Kana", "\u{30a2}\u{30fc}", "\u{3042}"),
        ("scx=Arab", "\u{627}\u{640}", "a"),
        ("scx=Syrc", "\u{710}\u{640}", "\u{627}"),
        ("scx=Deva", "\u{915}\u{951}\u{1cd0}", "a\u{300}"),
        ("scx=Latn", "a\u{951}\u{300}", "\u{20d0}1"),
        ("scx=Common", "1 !", "\u{30fc}\u{640}a"),
        ("scx=Inherited", "\u{20d0}", "\u{300}\u{951}\u{1cd0}"),
        ("Alphabetic", "a中\u{345}\u{2160}\u{aa}", "1_ \u{300}"),
        ("White_Space", " \t\n\u{85}\u{a0}\u{2028}\u{3000}", "\u{200b}\u{180e}a"),
        ("Uppercase", "A\u{2160}\u{24b6}", "a\u{1c5}"),
        ("Lowercase", "a\u{aa}\u{345}\u{2170}", "A\u{1c5}"),
        ("Emoji", "#0\u{a9}\u{1f600}\u{2764}", "a!"),
    ] {
        let property = named(name);
        for point in inside.chars() {
            assert!(property.contains(point as u32), "{name} has U+{:04X}", point as u32);
        }
        for point in outside.chars() {
            assert!(!property.contains(point as u32), "{name} lacks U+{:04X}", point as u32);
        }
    }
    for property in [named("L"), named("Cn"), named("sc=Unknown"), named("scx=Zzzz"), named("Alpha")] {
        assert!(!property.contains(0x110000) && !property.contains(u32::MAX), "{property:?}");
    }
}

/// The pinned UCD file `name` of tools/data/ucd-17.0.0 as (first, last, fields) per data line.
fn ucd(name: &str) -> Vec<(u32, u32, Vec<String>)> {
    let path = format!("{}/../../../tools/data/ucd-17.0.0/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    assert!(text.contains("17.0"), "{name} is a 17.0 file");
    text.lines()
        .filter_map(|line| {
            let data = line.split('#').next().unwrap_or("").trim();
            if data.is_empty() {
                return None;
            }
            let mut fields = data.split(';').map(|field| field.trim().to_string());
            let points = fields.next().expect("code points");
            let (first, last) = points.split_once("..").unwrap_or((&points, &points));
            let hex = |text: &str| u32::from_str_radix(text, 16).expect("hex");
            Some((hex(first), hex(last), fields.collect()))
        })
        .collect()
}

/// The aliases of PropertyValueAliases.txt for `property` (`gc`, `sc`): each line's names.
fn value_aliases(property: &str) -> Vec<Vec<String>> {
    let path = format!("{}/../../../tools/data/ucd-17.0.0/PropertyValueAliases.txt", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path)
        .expect("PropertyValueAliases.txt")
        .lines()
        .filter_map(|line| {
            let data = line.split('#').next().unwrap_or("").trim();
            let mut fields = data.split(';').map(str::trim);
            (fields.next() == Some(property)).then(|| fields.map(str::to_string).collect())
        })
        .collect()
}

const ALL: std::ops::RangeInclusive<u32> = 0..=0x10ffff;

/// Every code point's General_Category, Script and Script_Extensions in the tables is the one the pinned
/// DerivedGeneralCategory.txt, Scripts.txt and ScriptExtensions.txt give; every alias of PropertyValueAliases.txt
/// names its value.
#[test]
fn the_tables_are_the_pinned_ucd_files() {
    assert_eq!(unicode::UNICODE_VERSION, "17.0.0");
    let mut categories = vec!["Cn".to_string(); 0x110000];
    for (first, last, fields) in ucd("DerivedGeneralCategory.txt") {
        for point in first..=last {
            categories[point as usize] = fields[0].clone();
        }
    }
    let mut short_script = std::collections::HashMap::new();
    for names in value_aliases("sc") {
        short_script.insert(names[1].clone(), names[0].clone());
        for name in &names {
            let resolved = Property::named(&format!("sc={name}"));
            assert_eq!(resolved, Some(Property::Script(script(&names[0]))), "sc={name}");
        }
    }
    let mut scripts = vec!["Zzzz".to_string(); 0x110000];
    for (first, last, fields) in ucd("Scripts.txt") {
        for point in first..=last {
            scripts[point as usize] = short_script[&fields[0]].clone();
        }
    }
    for point in ALL {
        let expected = categories[point as usize].as_str();
        assert!(category(&[expected]).contains(point), "U+{point:04X} is {expected}");
        let others = Property::Category(!0 ^ match category(&[expected]) {
            Property::Category(mask) => mask,
            _ => unreachable!(),
        });
        assert!(!others.contains(point), "U+{point:04X} is only {expected}");
        let expected = &scripts[point as usize];
        assert!(Property::Script(script(expected)).contains(point), "U+{point:04X} is {expected}");
    }
    let mut listed = vec![false; 0x110000];
    for (first, last, fields) in ucd("ScriptExtensions.txt") {
        let members: Vec<u8> = fields[0].split_whitespace().map(script).collect();
        for point in first..=last {
            listed[point as usize] = true;
            for index in 0..unicode::SCRIPTS.len() as u8 {
                let expected = members.contains(&index);
                assert_eq!(Property::ScriptExtension(index).contains(point), expected, "U+{point:04X} {index}");
            }
        }
    }
    for point in ALL.filter(|point| !listed[*point as usize]) {
        let own = script(&scripts[point as usize]);
        assert!(Property::ScriptExtension(own).contains(point), "U+{point:04X}");
        let other = ((own as usize + 1) % unicode::SCRIPTS.len()) as u8;
        assert!(!Property::ScriptExtension(other).contains(point), "U+{point:04X}");
    }
    // Every alias names its value, groups their members.
    for names in value_aliases("gc") {
        let short = Property::named(&names[0]).expect("gc");
        for name in &names {
            assert_eq!(Property::named(name), Some(short), "{name}");
        }
    }
    assert_eq!(Property::named("L"), Some(category(&["Lu", "Ll", "Lt", "Lm", "Lo"])));
    assert_eq!(Property::named("LC"), Some(category(&["Lu", "Ll", "Lt"])));
    assert_eq!(Property::named("Combining_Mark"), Some(category(&["Mn", "Mc", "Me"])));
    assert_eq!(Property::named("C"), Some(category(&["Cc", "Cf", "Cs", "Co", "Cn"])));
}

/// The General_Category table agrees with the runtime's other one, `unicode.dat` (from ICU4C 78, Unicode 17.0.0),
/// which `\d` and `\w` read.
#[cfg(feature = "providers")]
#[test]
fn the_categories_are_those_of_unicode_dat() {
    for point in ALL {
        let theirs = crate::data::category(point);
        assert!(category(&[theirs]).contains(point), "U+{point:04X} is {theirs} in unicode.dat");
    }
}

/// The binary properties are those of the pinned PropList.txt, DerivedCoreProperties.txt and emoji-data.txt, and
/// four of them those of Rust's `char` when the toolchain's Unicode is 17.0.0 too. CI's toolchains may carry
/// another Unicode version; the pinned files are the authority, Rust's tables only a second witness.
#[test]
fn the_binary_properties_are_the_pinned_ucd_files_and_rusts() {
    let same_unicode = char::UNICODE_VERSION == (17, 0, 0);
    for (index, name, file) in [
        (0, "Alphabetic", "DerivedCoreProperties.txt"),
        (1, "White_Space", "PropList.txt"),
        (2, "Uppercase", "DerivedCoreProperties.txt"),
        (3, "Lowercase", "DerivedCoreProperties.txt"),
        (4, "Emoji", "emoji-data.txt"),
    ] {
        let mut expected = vec![false; 0x110000];
        for (first, last, fields) in ucd(file) {
            if fields[0] == name {
                for point in first..=last {
                    expected[point as usize] = true;
                }
            }
        }
        let property = Property::Binary(index);
        assert_eq!(Property::named(name), Some(property));
        for point in ALL {
            assert_eq!(property.contains(point), expected[point as usize], "{name} U+{point:04X}");
            let Some(c) = char::from_u32(point).filter(|_| same_unicode) else { continue };
            let rust = match index {
                0 => c.is_alphabetic(),
                1 => c.is_whitespace(),
                2 => c.is_uppercase(),
                3 => c.is_lowercase(),
                _ => continue,
            };
            assert_eq!(property.contains(point), rust, "{name} U+{point:04X} against Rust");
        }
    }
}

/// The table file is what the committed generator makes of the pinned files (when python3 is there to run it).
#[test]
fn the_committed_table_is_what_the_generator_makes() {
    let root = format!("{}/../../..", env!("CARGO_MANIFEST_DIR"));
    let Ok(output) = std::process::Command::new("python3")
        .arg(format!("{root}/tools/generate-unicode-properties.py"))
        .arg("--check")
        .output()
    else {
        return;
    };
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
