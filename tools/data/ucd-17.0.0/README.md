# Pinned Unicode Character Database 17.0.0 files

The UCD 17.0.0 files behind the Unicode property classes of Okkama Regex Dialect 1 (`\p{…}`, `\P{…}`, #1220),
downloaded from unicode.org on 2026-12-12. manifest.json gives each file's URL and SHA-256; the generator refuses a
file whose hash differs or whose header names another version. Nothing is fetched at generation or run time.

| File | What the tables take from it |
|---|---|
| `DerivedGeneralCategory.txt` (from `extracted/`) | General_Category of every code point (unlisted: Cn) |
| `Scripts.txt` | Script of every code point (unlisted: Unknown) |
| `ScriptExtensions.txt` | Script_Extensions where it differs from Script |
| `PropertyValueAliases.txt` | the short, long and other names of General_Category values, groups and scripts |
| `PropertyAliases.txt` | the names of the binary properties |
| `PropList.txt` | White_Space |
| `DerivedCoreProperties.txt` | Alphabetic, Uppercase, Lowercase |
| `emoji-data.txt` (from `emoji/`) | Emoji |

Run `python3 tools/generate-unicode-properties.py` to write
`okkama-rs/crates/okkama-runtime-core/src/regex_dialect/unicode.rs`, or with `--check` to compare it. The
runtime-core tests `regex_dialect::tests` read these files again and compare every code point with the tables, and
compare the binary properties with Rust's `char` and General_Category with `unicode.dat`.

A new Unicode version is a new directory with its own manifest, reviewed with the case folding and `unicode.dat`
versions (decisions.md, "Unicode versions per surface").

Licensing: the Unicode License V3 (https://www.unicode.org/license.txt), installed as LICENSE.unicode.
