//! Sorting objects by the fields their `order` compares (#1932): the compiler reads them from the body of the
//! action, whatever the object is called, and an `order` that does anything else is still called.
mod tree;

use std::path::Path;

fn run(command: &str, directory: &str, file: &str) -> String {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sort_keys").join(directory);
    let output = tree::okkama().args([command, file]).current_dir(directory).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn an_object_named_as_one_of_std_keeps_its_own_order() {
    assert_eq!(run("run", "shadow", "main.ok"), "b3 c2 a1\n");
}

#[test]
fn every_object_comes_out_as_its_order_says() {
    assert_eq!(run("run", ".", "keys.ok"), "1 2 3\n3 2 1\nd c a b\n1 2 3\n2 1\n2 1\n1 2 3\nd b a c\n");
}

/// The keys of an object in the listing of `okkama ir`, `-` before a descending one.
fn keys(listing: &str, object: &str) -> String {
    let (_, body) = listing.split_once(&format!("\nobject {object} {{\n")).unwrap_or_else(|| panic!("no {object}"));
    let (body, _) = body.split_once("\n}").unwrap();
    let keys = body.lines().filter_map(|line| line.strip_prefix("    order by "));
    keys.map(|key| key.strip_suffix(" descending").map_or(key.into(), |key| format!("-{key}"))).collect::<Vec<_>>().join(" ")
}

#[test]
fn the_keys_are_read_from_the_body_of_order() {
    let listing = run("ir", ".", "keys.ok");
    for (object, expected) in [
        ("Rising", "level"),
        ("Falling", "-level"),
        ("Card", "level -suit name"),
        ("Twisted", ""),
        ("Crossed", ""),
        ("Odd", ""),
        ("Overloaded", ""),
        // Without these a sort by a key of std calls three actions for every comparison (#1702, #1707).
        ("collections.ordering::Ranked<Card, Keys<char, Descending<string>>>", "ranking"),
        ("compare::Keys<char, Descending<string>>", "first second"),
        ("compare::Descending<string>", "-key"),
    ] {
        assert_eq!(keys(&listing, object), expected, "{object}");
    }
}
