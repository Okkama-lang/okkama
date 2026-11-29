//! The environment-switch policy, one implementation for every crate (#1095): booleans (#1067), byte counts
//! (#933) and `NO_COLOR`. The compiler, the runtimes and both CLIs read their switches through this module
//! (`okkama_devtrace::env_switch`, re-exported as `okkama_compiler::env_switch` and `sparrow_core::env_switch`),
//! so a crate cannot drift into a rule of its own. It lives here because devtrace is the one crate below all of
//! them and has no dependencies; unlike the instrumentation, it is the same in a release build.
use std::ffi::OsStr;

/// A boolean switch: off when unset, empty, or `0`, `false`, `off`, `no` in any ASCII case; on for any other
/// value (#1067).
pub fn enabled(name: &str) -> bool {
    value_enabled(std::env::var_os(name).as_deref())
}

/// A switch that is on (or off) until set: unset keeps `default`; a set value
/// follows the one rule of [`value_enabled`] (#1067).
pub fn enabled_or(name: &str, default: bool) -> bool {
    value_enabled_or(std::env::var_os(name).as_deref(), default)
}

/// A byte-count switch (#933): unset or empty is `None`; a value that is not
/// a decimal count up to `max` is an error naming the switch, never ignored.
pub fn bytes(name: &str, max: usize) -> Result<Option<usize>, String> {
    value_bytes(name, std::env::var_os(name).as_deref(), max)
}

/// [`bytes`] of a value already read.
pub fn value_bytes(name: &str, value: Option<&OsStr>, max: usize) -> Result<Option<usize>, String> {
    let Some(value) = value.filter(|value| !value.is_empty()) else { return Ok(None) };
    let text = value.to_string_lossy();
    match text.parse::<usize>() {
        Ok(count) if count <= max && text.bytes().all(|b| b.is_ascii_digit()) => Ok(Some(count)),
        _ => Err(format!("{name}: expected a byte count from 0 to {max}, got {text:?}")),
    }
}

/// A count switch (#1205), such as a number of threads: unset or empty is `None`; a value that is not a decimal
/// count up to `max` is an error naming the switch, never ignored.
pub fn count(name: &str, max: usize) -> Result<Option<usize>, String> {
    value_count(name, std::env::var_os(name).as_deref(), max)
}

/// [`count`] of a value already read.
pub fn value_count(name: &str, value: Option<&OsStr>, max: usize) -> Result<Option<usize>, String> {
    value_bytes(name, value, max).map_err(|_| {
        format!("{name}: expected a count from 0 to {max}, got {:?}", value.unwrap_or_default().to_string_lossy())
    })
}

/// A choice switch (#1205): unset or empty is `None`; one of `choices` is its index; anything else is an error
/// naming the switch and the choices, never ignored.
pub fn choice(name: &str, choices: &[&str]) -> Result<Option<usize>, String> {
    value_choice(name, std::env::var_os(name).as_deref(), choices)
}

/// [`choice`] of a value already read.
pub fn value_choice(name: &str, value: Option<&OsStr>, choices: &[&str]) -> Result<Option<usize>, String> {
    let Some(value) = value.filter(|value| !value.is_empty()) else { return Ok(None) };
    let text = value.to_string_lossy();
    choices
        .iter()
        .position(|choice| *choice == text)
        .map(Some)
        .ok_or_else(|| format!("{name}: expected one of {}, got {text:?}", choices.join(", ")))
}

/// [`enabled_or`] of a value already read.
pub fn value_enabled_or(value: Option<&OsStr>, default: bool) -> bool {
    match value {
        None => default,
        value => value_enabled(value),
    }
}

/// [`enabled`] of a value already read.
pub fn value_enabled(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| {
        let bytes = value.as_encoded_bytes();
        !bytes.is_empty() && ![b"0".as_slice(), b"false", b"off", b"no"]
            .iter().any(|off| bytes.eq_ignore_ascii_case(off))
    })
}

/// NO_COLOR is a presence convention (no-color.org), not a boolean switch:
/// any nonempty value, `0` and `false` included, turns colour off.
pub fn no_color(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unset_switch_keeps_its_default() {
        assert!(value_enabled_or(None, true));
        assert!(!value_enabled_or(None, false));
        assert!(!value_enabled_or(Some(OsStr::new("off")), true));
        assert!(!value_enabled_or(Some(OsStr::new("")), true));
        assert!(value_enabled_or(Some(OsStr::new("1")), false));
    }

    #[test]
    fn byte_count_switch_values() {
        let read = |value: Option<&str>| value_bytes("S", value.map(OsStr::new), 4096);
        assert_eq!(read(None), Ok(None));
        assert_eq!(read(Some("")), Ok(None));
        assert_eq!(read(Some("0")), Ok(Some(0)));
        assert_eq!(read(Some("192")), Ok(Some(192)));
        assert_eq!(read(Some("4096")), Ok(Some(4096)));
        for bad in ["4097", "-1", "+64", " 64", "64 ", "0x40", "64k", "on"] {
            let error = read(Some(bad)).unwrap_err();
            assert!(error.starts_with("S: expected a byte count from 0 to 4096"), "{bad:?}: {error}");
        }
    }

    /// #1205: counts and choices refuse what they cannot read, naming the switch.
    #[test]
    fn count_and_choice_switch_values() {
        let count = |value: Option<&str>| value_count("T", value.map(OsStr::new), 64);
        assert_eq!(count(None), Ok(None));
        assert_eq!(count(Some("")), Ok(None));
        assert_eq!(count(Some("0")), Ok(Some(0)));
        assert_eq!(count(Some("64")), Ok(Some(64)));
        for bad in ["65", "-1", " 2", "two"] {
            assert_eq!(count(Some(bad)), Err(format!("T: expected a count from 0 to 64, got {bad:?}")));
        }
        let choice = |value: Option<&str>| value_choice("R", value.map(OsStr::new), &["always", "never"]);
        assert_eq!(choice(None), Ok(None));
        assert_eq!(choice(Some("")), Ok(None));
        assert_eq!(choice(Some("always")), Ok(Some(0)));
        assert_eq!(choice(Some("never")), Ok(Some(1)));
        assert_eq!(choice(Some("Always")), Err("R: expected one of always, never, got \"Always\"".to_string()));
    }

    #[test]
    fn boolean_switch_values() {
        assert!(!value_enabled(None));
        for value in ["", "0", "false", "FALSE", "False", "off", "OFF", "no", "No"] {
            assert!(!value_enabled(Some(OsStr::new(value))), "{value:?}");
        }
        for value in ["1", "true", "TRUE", "on", "yes", "2", "anything", " ", " false "] {
            assert!(value_enabled(Some(OsStr::new(value))), "{value:?}");
        }
    }

    #[test]
    fn no_color_is_nonempty_presence_including_boolean_off_words() {
        assert!(!no_color(None));
        assert!(!no_color(Some(OsStr::new(""))));
        for text in ["0", "false", "off", "no", "1", " "] {
            assert!(no_color(Some(OsStr::new(text))), "{text:?}");
        }
    }

    #[test]
    fn a_switch_read_by_name_follows_the_value_rule() {
        // No test sets a variable (`set_var` is `unsafe` in edition 2024, and the workspace forbids it): an unset
        // name is the one value every process has.
        let name = "okkama_test_unset_switch_1095";
        assert!(!enabled(name));
        assert!(enabled_or(name, true) && !enabled_or(name, false));
        assert_eq!(bytes(name, 64), Ok(None));
    }
}
