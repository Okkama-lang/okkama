//! The arguments of a toolchain command (#1692). The tool reads its own options and file names as text; what the
//! user's program receives is bytes, exactly as they were given: an argument is not always UTF-8.

use std::ffi::OsString;

/// The process's arguments after the program name, as text. A byte that is not UTF-8 reads as U+FFFD, so an option or
/// a file name with one is an unknown option or a missing file, not a crash.
pub fn text() -> Vec<String> {
    std::env::args_os().skip(1).map(|argument| argument.to_string_lossy().into_owned()).collect()
}

/// `parsed`, the last arguments of [`text`], as they were given to the process.
pub fn as_given(parsed: &[String]) -> Vec<OsString> {
    from_tail(std::env::args_os().skip(1).collect(), parsed)
}

/// The same, as the bytes a program's `ProcessArguments()` holds.
pub fn bytes_as_given(parsed: &[String]) -> Vec<Vec<u8>> {
    as_given(parsed).into_iter().map(OsString::into_encoded_bytes).collect()
}

/// An argument that does not read as its parsed text was not taken from the process (a test calls the command with
/// its own list): the text stands.
fn from_tail(mut given: Vec<OsString>, parsed: &[String]) -> Vec<OsString> {
    let tail = given.split_off(given.len().saturating_sub(parsed.len()));
    if tail.len() == parsed.len() && tail.iter().zip(parsed).all(|(given, text)| given.to_string_lossy() == **text) {
        return tail;
    }
    parsed.iter().map(OsString::from).collect()
}

#[cfg(test)]
mod tests {
    use super::from_tail;
    use std::ffi::OsString;

    #[cfg(unix)]
    #[test]
    fn the_program_gets_the_bytes_the_process_got() {
        use std::os::unix::ffi::OsStringExt;
        let given: Vec<OsString> = [&b"run"[..], b"a.ok", b"\xff\xfe", "\u{e9}".as_bytes()].iter()
            .map(|bytes| OsString::from_vec(bytes.to_vec())).collect();
        let text: Vec<String> = given.iter().map(|argument| argument.to_string_lossy().into_owned()).collect();
        assert_eq!(from_tail(given.clone(), &text[2..]), given[2..]);
        assert_eq!(from_tail(given.clone(), &text), given);
        assert!(from_tail(given, &[]).is_empty());
    }

    #[test]
    fn a_list_of_its_own_stands_as_it_is() {
        let own = ["one".to_string(), "two".to_string()];
        let expected = [OsString::from("one"), OsString::from("two")];
        assert_eq!(from_tail(vec!["x".into(), "one".into(), "three".into()], &own), expected);
        assert_eq!(from_tail(vec!["two".into()], &own), expected);
    }
}
