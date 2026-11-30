//! The Book's table of builtin actions (chapter 10) names every builtin the
//! compiler knows (#224): the names come from the compiler's own list
//! (`builtin_names`, #1196), so a new builtin fails here until the Book
//! lists it.

use std::collections::BTreeSet;
use std::path::Path;

/// The names the compiler's table of builtin actions answers (#1196).
fn compiler_names() -> BTreeSet<String> {
    okkama_compiler::analysis::check::builtin_names().iter().map(|name| name.to_string()).collect()
}

fn chapter(book: &str, heading: &str) -> String {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs").join(book)).unwrap();
    let start = text.find(heading).unwrap_or_else(|| panic!("{heading} in {book}"));
    let end = start + text[start..].find("\n---\n").unwrap_or(text.len() - start);
    text[start..end].to_string()
}

#[test]
fn chapter_ten_lists_every_builtin() {
    let names = compiler_names();
    assert!(names.contains("ordering") && names.contains("swap_bytes") && names.len() > 30, "{names:?}");
    for (book, heading) in [("OkkamaBook.md", "## Chapter 10."), ("OkkamaBook-RU.md", "## Глава 10.")] {
        let text = chapter(book, heading);
        let missing: Vec<&String> = names.iter().filter(|name| !text.contains(&format!("`{name}")) && !text.contains(&format!(".{name}("))).collect();
        assert!(missing.is_empty(), "{book} chapter 10 does not list {missing:?}");
    }
}
