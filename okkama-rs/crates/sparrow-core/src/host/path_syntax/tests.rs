//! The path functions against their old versions on regular expressions (#1170).
use super::{Spec, joined, oracle, path_parent, path_parts};

const SPECS: [(Spec, oracle::Spec); 2] = [(Spec::Unix, oracle::Spec::Unix), (Spec::Win32, oracle::Spec::Win32)];

/// Every text of up to `length` of these pieces.
fn texts(pieces: &[&str], length: usize) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut from = 0;
    for _ in 0..length {
        let end = all.len();
        for index in from..end {
            for piece in pieces {
                all.push(format!("{}{piece}", all[index]));
            }
        }
        from = end;
    }
    all
}

#[test]
fn one_path_is_as_before() {
    let mut paths = texts(&["/", "\\", ".", "a"], 7);
    paths.extend(texts(&["/", "\\", "..", "C:", "é", "a\nb"], 5));
    for path in &paths {
        for (new, old) in SPECS {
            assert_eq!(new.canonpath(path), old.canonpath(path), "canonpath {path:?}");
            assert_eq!(new.absolute(path), old.absolute(path), "absolute {path:?}");
            assert_eq!(path_parts(new, path), oracle::path_parts(old, path), "parts {path:?}");
            assert_eq!(path_parent(new, path), oracle::path_parent(old, path), "parent {path:?}");
        }
    }
}

#[test]
fn joined_paths_are_as_before() {
    let mut parts = texts(&["/", "\\", ".", "a"], 4);
    parts.extend(texts(&["\\", "C:", "b"], 3));
    for first in &parts {
        for second in &parts {
            let pair = [first.clone(), second.clone()];
            for (new, old) in SPECS {
                assert_eq!(joined(new, &pair), oracle::joined(old, &pair), "joined {pair:?}");
            }
        }
    }
    let few = texts(&["\\", "..", "a"], 2);
    for first in &few {
        for second in &few {
            for third in &few {
                let three = [first.clone(), second.clone(), third.clone()];
                for (new, old) in SPECS {
                    assert_eq!(joined(new, &three), oracle::joined(old, &three), "joined {three:?}");
                }
            }
        }
    }
}

/// #1557: the old pattern took `..` before a final line break for the parent directory, as Perl's `$` does.
#[test]
fn a_name_may_end_with_a_line_break() {
    for end in ["\n", "\r", "\r\n", "\u{85}", "\u{2028}", "\u{2029}"] {
        let path = format!("/..{end}");
        assert_eq!(Spec::Unix.canonpath(&path), path);
        assert_eq!(oracle::Spec::Unix.canonpath(&path), format!("/{end}"));
    }
}
