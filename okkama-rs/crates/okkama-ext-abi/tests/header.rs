// SPDX-License-Identifier: MIT OR Apache-2.0
//! `include/okkama_ext.h` and the Rust definitions describe one ABI (#1238). Rust states every struct's size,
//! alignment, field offsets and field types, and every constant's value; the C compiler checks them against the
//! header with static assertions. A field's type is written once below and spelled for both languages, so a
//! callback prototype that differs (an argument's type, constness, arity or result) fails here.
//! Needs a C compiler (`cc`, or `$CC`); without one the test fails rather than passing silently (#1205).
#![allow(non_camel_case_types)]

use okkama_ext_abi::*;
use std::{collections::BTreeSet, ffi::{c_char, c_void}, fmt::Write as _, path::Path, process::Command};

/// The C spelling of a Rust type of the ABI.
macro_rules! c {
    (u8) => { "uint8_t" };
    (u32) => { "uint32_t" };
    (i32) => { "int32_t" };
    (u64) => { "uint64_t" };
    (usize) => { "size_t" };
    (c_void) => { "void" };
    (c_char) => { "char" };
    (*mut $($t:tt)+) => { concat!(c!($($t)+), " *") };
    (*const $($t:tt)+) => { concat!("const ", c!($($t)+), " *") };
    (Option<$name:ident>) => { stringify!($name) };
    ($name:ident) => { stringify!($name) };
}

/// A field type: `[T]` for data, `fn([A], …) -> [R]` for a callback, `opt fn(…)` for a nullable one.
macro_rules! rust_type {
    ([$($t:tt)+]) => { $($t)+ };
    (fn($([$($a:tt)+]),*) -> [$($r:tt)+]) => { unsafe extern "C" fn($($($a)+),*) -> $($r)+ };
    (fn($([$($a:tt)+]),*)) => { unsafe extern "C" fn($($($a)+),*) };
    (opt fn($([$($a:tt)+]),*) -> [$($r:tt)+]) => { Option<unsafe extern "C" fn($($($a)+),*) -> $($r)+> };
    (opt fn($([$($a:tt)+]),*)) => { Option<unsafe extern "C" fn($($($a)+),*)> };
}
macro_rules! c_type {
    ([$($t:tt)+]) => { c!($($t)+).to_string() };
    (fn($([$($a:tt)+]),*) -> [$($r:tt)+]) => { format!("{} (*)({})", c!($($r)+), [$(c!($($a)+)),*].join(", ")) };
    (fn($([$($a:tt)+]),*)) => { format!("void (*)({})", [$(c!($($a)+)),*].join(", ")) };
    (opt fn $($rest:tt)*) => { c_type!(fn $($rest)*) };
}

/// Static assertions for each struct, and a never-called Rust function that type-checks the same field types.
macro_rules! structs {
    ($($s:ident { $($f:ident ($($spec:tt)+)),* $(,)? })*) => {{
        $(
            #[allow(dead_code)]
            fn $s(value: &$s) { $( let _: rust_type!($($spec)+) = value.$f; )* }
        )*
        let mut c = String::new();
        let mut names = Vec::new();
        $(
            let s = stringify!($s);
            names.push(s);
            writeln!(c, "_Static_assert(sizeof({s}) == {}, \"sizeof {s}\");", size_of::<$s>()).unwrap();
            writeln!(c, "_Static_assert(_Alignof({s}) == {}, \"alignment of {s}\");", align_of::<$s>()).unwrap();
            $(
                let f = stringify!($f).trim_start_matches("r#");
                writeln!(c, "_Static_assert(offsetof({s}, {f}) == {}, \"offset of {s}.{f}\");",
                    std::mem::offset_of!($s, $f)).unwrap();
                writeln!(c, "_Static_assert(__builtin_types_compatible_p(__typeof__((({s} *)0)->{f}), {}), \"type of {s}.{f}\");",
                    c_type!($($spec)+)).unwrap();
            )*
        )*
        (c, names)
    }};
}

macro_rules! constants {
    ($($name:ident),* $(,)?) => {{
        let mut c = String::new();
        $( writeln!(c, "_Static_assert({} == {}, \"value of {}\");", stringify!($name), $name, stringify!($name)).unwrap(); )*
        (c, vec![$(stringify!($name)),*])
    }};
}

fn header_dir() -> &'static Path { Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/include")) }

/// The identifiers in `text` that start with one of `prefixes` (a plain token scan).
fn tokens(text: &str, prefixes: &[&str]) -> BTreeSet<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|t| prefixes.iter().any(|p| t.starts_with(p)))
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_header_and_the_rust_definitions_agree() {
    let (structs, struct_names) = structs! {
        okk_slot { bits ([u64]), kind ([u64]) }
        okk_call { host ([*const okk_host]) }
        okk_cancel { cancelled (fn([*const okk_cancel]) -> [u32]) }
        okk_async {
            prepare (fn([*mut okk_call], [*const okk_slot], [*mut *mut c_void]) -> [u32]),
            execute (fn([*mut c_void], [*const okk_cancel])),
            complete (fn([*mut okk_call], [*mut c_void], [*mut okk_slot]) -> [u32]),
            drop (fn([*mut c_void])),
        }
        okk_export {
            symbol ([*const c_char]),
            signature ([*const c_char]),
            params ([*const c_char]),
            sync (opt fn([*mut okk_call], [*const okk_slot], [*mut okk_slot]) -> [u32]),
            r#async ([*const okk_async]),
        }
        okk_state_type { name ([*const c_char]), drop (fn([*mut c_void])) }
        okk_extension {
            abi ([u32]),
            size ([u32]),
            name ([*const c_char]),
            exports ([*const okk_export]),
            export_count ([u32]),
            states ([*const okk_state_type]),
            state_count ([u32]),
        }
        okk_host {
            text (fn([*mut okk_call], [okk_slot], [*mut *const u8], [*mut usize]) -> [u32]),
            bytes (fn([*mut okk_call], [okk_slot], [*mut *const u8], [*mut usize]) -> [u32]),
            text_new (fn([*mut okk_call], [*const u8], [usize], [*mut okk_slot]) -> [u32]),
            bytes_new (fn([*mut okk_call], [*const u8], [usize], [*mut okk_slot]) -> [u32]),
            bytes_reserve (fn([*mut okk_call], [usize], [*mut *mut u8], [*mut okk_slot]) -> [u32]),
            bigint_read (fn([*mut okk_call], [okk_slot], [*mut i32], [*mut *const u8], [*mut usize]) -> [u32]),
            bigint_new (fn([*mut okk_call], [i32], [*const u8], [usize], [*mut okk_slot]) -> [u32]),
            rat_parts (fn([*mut okk_call], [okk_slot], [*mut okk_slot], [*mut okk_slot]) -> [u32]),
            rat_new (fn([*mut okk_call], [okk_slot], [okk_slot], [*mut okk_slot]) -> [u32]),
            array_len (fn([*mut okk_call], [okk_slot], [*mut usize]) -> [u32]),
            array_get (fn([*mut okk_call], [okk_slot], [usize], [*mut okk_slot]) -> [u32]),
            array_read (fn([*mut okk_call], [okk_slot], [usize], [*mut okk_slot], [usize]) -> [u32]),
            array_new (fn([*mut okk_call], [*const okk_slot], [usize], [*mut okk_slot]) -> [u32]),
            map_len (fn([*mut okk_call], [okk_slot], [*mut usize]) -> [u32]),
            map_entries (fn([*mut okk_call], [okk_slot], [*mut okk_slot], [*mut okk_slot], [usize]) -> [u32]),
            map_new (fn([*mut okk_call], [*const okk_slot], [*const okk_slot], [usize], [*mut okk_slot]) -> [u32]),
            state_new (fn([*mut okk_call], [*const okk_state_type], [*mut c_void], [usize], [*mut okk_slot]) -> [u32]),
            state_get (fn([*mut okk_call], [okk_slot], [*const okk_state_type], [*mut *mut c_void]) -> [u32]),
            state_release (fn([*mut okk_call], [okk_slot], [*const okk_state_type]) -> [u32]),
            fail (fn([*mut okk_call], [*const u8], [usize], [*const u8], [usize]) -> [u32]),
            interrupted (fn([*mut okk_call], [*mut u32]) -> [u32]),
        }
        okk_extras {
            size ([u32]),
            revision ([u32]),
            cancel_watch (opt fn([*const okk_cancel], [Option<okk_notify>], [*mut c_void]) -> [u32]),
            cancel_unwatch (opt fn([*const okk_cancel])),
            bytes_retain (opt fn([*mut okk_call], [okk_slot], [*mut *const u8], [*mut usize], [*mut *mut c_void]) -> [u32]),
            bytes_release (opt fn([*mut c_void])),
            bytes_alloc (opt fn([usize], [*mut *mut u8], [*mut *mut c_void]) -> [u32]),
            bytes_finish (opt fn([*mut okk_call], [*mut c_void], [usize], [*mut okk_slot]) -> [u32]),
            bytes_discard (opt fn([*mut c_void])),
        }
    };
    let (constants, constant_names) = constants!(
        OKKAMA_EXT_ABI, OKKAMA_EXT_STACK,
        OKK_NONE, OKK_INT, OKK_FLOAT, OKK_BOOL, OKK_BYTE, OKK_CHAR, OKK_BIGINT, OKK_RAT, OKK_STRING, OKK_ARRAY,
        OKK_MAP, OKK_STATE,
        OKK_OK, OKK_FAILED, OKK_PANIC, OKK_STOPPED, OKK_BAD_TOKEN, OKK_BAD_KIND, OKK_BAD_SHAPE, OKK_BAD_TEXT,
        OKK_RANGE, OKK_UNSUPPORTED, OKK_EXTRAS_REVISION,
    );
    // `okk_sync` is a typedef of its own on both sides.
    #[allow(dead_code)]
    fn sync(f: okk_sync) -> rust_type!(fn([*mut okk_call], [*const okk_slot], [*mut okk_slot]) -> [u32]) { f }
    let sync = format!("_Static_assert(__builtin_types_compatible_p(okk_sync, {}), \"okk_sync\");\n",
        c_type!(fn([*mut okk_call], [*const okk_slot], [*mut okk_slot]) -> [u32]));
    // So is `okk_attach` (#1321), and the optional export's prototype has its type.
    #[allow(dead_code)]
    fn attach(f: okk_attach) -> rust_type!(fn([*const okk_extras]) -> [u32]) { f }
    // And `okk_notify` (#1289).
    #[allow(dead_code)]
    fn notify(f: okk_notify) -> rust_type!(fn([*mut c_void])) { f }
    let attach = format!("_Static_assert(__builtin_types_compatible_p(okk_notify, {}), \"okk_notify\");\n", c_type!(fn([*mut c_void])))
        + &format!("_Static_assert(__builtin_types_compatible_p(okk_attach, {0}), \"okk_attach\");\n\
        _Static_assert(__builtin_types_compatible_p(__typeof__(&okkama_extension_attach), {0}), \"okkama_extension_attach\");\n",
        c_type!(fn([*const okk_extras]) -> [u32]));

    // Nothing on either side escapes the lists above.
    let header = std::fs::read_to_string(header_dir().join("okkama_ext.h")).unwrap();
    let rust = include_str!("../src/lib.rs");
    let listed: BTreeSet<String> = constant_names.iter().map(|n| n.to_string()).collect();
    assert_eq!(tokens(&header, &["OKK_"]), listed.iter().filter(|n| n.starts_with("OKK_")).cloned().collect(),
        "the header's OKK_ constants");
    let rust_constants: BTreeSet<String> = rust.lines()
        .filter_map(|l| l.trim().strip_prefix("pub const ")).map(|l| l[..l.find(':').unwrap()].to_owned()).collect();
    assert_eq!(rust_constants, listed, "the Rust constants");
    let rust_structs: BTreeSet<String> = rust.lines()
        .filter_map(|l| l.trim().strip_prefix("pub struct ")).map(|l| l.split([' ', '{']).next().unwrap().to_owned())
        .collect();
    assert_eq!(rust_structs, struct_names.iter().map(|n| n.to_string()).collect(), "the Rust structs");
    let header_types = tokens(&header, &["okk_"]);
    for name in &struct_names {
        assert!(header_types.contains(*name), "{name} is not in the header");
    }

    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("okkama-ext-abi-header");
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("check.c");
    std::fs::write(&source, format!("#include \"okkama_ext.h\"\n#include <stddef.h>\n{structs}{constants}{sync}{attach}")).unwrap();
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let output = Command::new(&cc)
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-fsyntax-only", "-I"])
        .arg(header_dir())
        .arg(&source)
        .output()
        .unwrap_or_else(|e| panic!("this test needs a C compiler (`{cc}`, or set CC): {e}"));
    assert!(output.status.success(), "the header disagrees with the Rust definitions ({}):\n{}",
        source.display(), String::from_utf8_lossy(&output.stderr));
}

/// The header without comments, one space between tokens: what a C compiler reads.
fn declarations(header: &str) -> String {
    let mut text = String::new();
    let mut rest = header;
    while let Some(at) = rest.find("/*") {
        text.push_str(&rest[..at]);
        text.push(' ');
        rest = &rest[at + 2..];
        rest = &rest[rest.find("*/").expect("a closed comment") + 2..];
    }
    text.push_str(rest);
    let text: String = text.lines().map(|l| l.split("//").next().unwrap()).collect::<Vec<_>>().join("\n");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// FNV-1a, 64 bits: enough to notice any change; the crate has no dependencies to bring a cryptographic hash.
fn fnv1a(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

const EXTRAS_BEGIN: &str = "/* Extras (#1321) begin.";
const EXTRAS_END: &str = "/* Extras (#1321) end. */";

/// The header split into ABI 1 (everything outside the extras section) and the extras section (#1321).
fn split_extras(header: &str) -> (String, &str) {
    let begin = header.find(EXTRAS_BEGIN).expect("the header's extras section");
    let end = header.find(EXTRAS_END).expect("the end of the extras section") + EXTRAS_END.len();
    assert!(begin < end && header[end..].find(EXTRAS_BEGIN).is_none(), "one extras section");
    (format!("{}{}", &header[..begin], &header[end..]), &header[begin..end])
}

/// ABI 1 as released (Okkama 0.6.8 to 0.7.9): the header's declarations, comments and the extras section (#1321)
/// aside. header.rs above keeps the header and the Rust definitions together and src/lib.rs pins the layouts; this
/// pins the header itself, so a change made to both sides at once still fails here. A change to the declarations is
/// a new wire ABI: raise OKKAMA_EXT_ABI and give the new ABI its own reference; never change ABI 1's. Extras are
/// additions by name and do not touch it.
#[test]
fn abi_1_is_the_released_abi_1() {
    const ABI_1: u64 = 13_883_779_889_942_409_171; // v0.6.8, v0.7.0, v0.7.3 and v0.7.9 give this value too
    let header = std::fs::read_to_string(header_dir().join("okkama_ext.h")).unwrap();
    let (abi_1, _) = split_extras(&header);
    assert_eq!(OKKAMA_EXT_ABI, 1, "a new wire ABI needs its own reference");
    assert_eq!(fnv1a(&declarations(&abi_1)), ABI_1, "the declarations of okkama_ext.h differ from ABI 1's:\n{}",
        declarations(&abi_1));
}

/// The extras of each revision (#1321): the entries after the header, in order. A new revision appends one row
/// holding the previous row's entries and its own; a row never changes once released. Revision 0 (the 0.7.10 work
/// before #1289) has none; revision 1 (#1289) the cancellation notification.
const EXTRAS_REVISIONS: &[(u32, &[&str])] = &[(0, &[]), (1, &["cancel_watch", "cancel_unwatch"]),
    (2, &["cancel_watch", "cancel_unwatch", "bytes_retain", "bytes_release", "bytes_alloc", "bytes_finish", "bytes_discard"])];

/// The extras section declares the table, its revision, the attach type and the optional export, and nothing else;
/// the table is the header and the current revision's entries, one pointer each, appended to every earlier
/// revision's (a removed, reordered or retyped entry fails here or in the layout checks above).
#[test]
fn extras_only_ever_append() {
    let header = std::fs::read_to_string(header_dir().join("okkama_ext.h")).unwrap();
    let (_, extras) = split_extras(&header);
    let extras = declarations(extras);
    let table = extras.split("typedef struct okk_extras {").nth(1).and_then(|t| t.split("} okk_extras;").next())
        .expect("okk_extras in the extras section");
    let fields: Vec<&str> = table.split(';').map(str::trim).filter(|f| !f.is_empty()).collect();
    assert_eq!(fields.first(), Some(&"uint32_t size, revision"), "the extras header");
    let entries: Vec<String> = fields[1..].iter().map(|f| {
        let name = f.split("(*").nth(1).and_then(|n| n.split(')').next());
        name.unwrap_or_else(|| panic!("an extras entry is a function pointer: {f}")).to_owned()
    }).collect();
    let (latest, current) = EXTRAS_REVISIONS.last().unwrap();
    assert_eq!(*latest, OKK_EXTRAS_REVISION, "a row per revision");
    assert_eq!(&entries, current, "the entries of revision {latest}");
    for pair in EXTRAS_REVISIONS.windows(2) {
        assert_eq!(pair[1].0, pair[0].0 + 1, "revisions count up by one");
        assert!(pair[1].1.starts_with(pair[0].1), "revision {} keeps revision {}'s entries first", pair[1].0, pair[0].0);
    }
    assert_eq!(size_of::<okk_extras>(), 8 + entries.len() * size_of::<usize>(), "header and one pointer per entry");
    // Apart from the table's entries, the section is exactly this: no other declaration rides along.
    let skeleton = extras.replacen(&format!("typedef struct okk_extras {{{table}}} okk_extras;"),
        "typedef struct okk_extras { … } okk_extras;", 1);
    assert_eq!(skeleton, format!("#define OKK_EXTRAS_REVISION {OKK_EXTRAS_REVISION} \
        typedef void (*okk_notify)(void *); typedef struct okk_extras {{ … }} okk_extras; typedef uint32_t (*okk_attach)(const okk_extras *); \
        uint32_t okkama_extension_attach(const okk_extras *extras);"));
}

#[test]
fn declarations_ignore_comments_and_spacing() {
    assert_eq!(declarations("/* a */ int  x; // b\n/* c\n d */ int\ty;"), "int x; int y;");
    assert_ne!(fnv1a("int x;"), fnv1a("int y;"));
}
