#!/usr/bin/env python3
"""Generate the Unicode property tables of Okkama Regex Dialect 1 (#1220) from the pinned UCD 17.0.0 files.

The tables back `\\p{…}` and `\\P{…}`: General_Category, Script, Script_Extensions and the binary properties
Alphabetic, White_Space, Uppercase, Lowercase and Emoji, with every alias UCD gives their names and values, keyed
loosely (UAX44-LM3 without the "is" prefix: case, `_`, `-` and spaces ignored). `--check` regenerates in memory and
fails when the committed file differs.
"""
import argparse
import hashlib
import json
import sys
from pathlib import Path

root = Path(__file__).resolve().parents[1]
cli = argparse.ArgumentParser(description=__doc__)
cli.add_argument('--source', type=Path, default=root / 'tools/data/ucd-17.0.0')
cli.add_argument('--output', type=Path,
                 default=root / 'okkama-rs/crates/okkama-runtime-core/src/regex_dialect/unicode.rs')
cli.add_argument('--check', action='store_true', help='compare with the committed output instead of writing it')
args = cli.parse_args()

manifest = json.loads((args.source / 'manifest.json').read_text())
VERSION = manifest['version']
texts = {}
for name, pinned in manifest['files'].items():
    raw = (args.source / name).read_bytes()
    if hashlib.sha256(raw).hexdigest() != pinned['sha256']:
        raise ValueError(name + ': SHA-256 differs from manifest.json')
    text = raw.decode('utf-8')
    head = text.split('\n', 8)
    stamp = name.replace('.txt', '-' + VERSION + '.txt')
    major_minor = 'Version: ' + '.'.join(VERSION.split('.')[:2])
    if not (head[0] == '# ' + stamp or (name == 'emoji-data.txt' and '# ' + major_minor in head)):
        raise ValueError(name + ': not the ' + VERSION + ' file')
    texts[name] = text

LIMIT = 0x110000
BINARY = ['Alphabetic', 'White_Space', 'Uppercase', 'Lowercase', 'Emoji']


def records(name):
    """(first, last, fields) of each data line; fields without the code points and the comment."""
    for line in texts[name].splitlines():
        data = line.split('#', 1)[0].strip()
        if not data:
            continue
        fields = [field.strip() for field in data.split(';')]
        points = fields[0].split('..')
        first = int(points[0], 16)
        last = int(points[-1], 16)
        yield first, last, fields[1:]


def loose(name):
    """UAX44-LM3 without the "is" prefix: ASCII case, `_`, `-` and spaces do not count."""
    return ''.join(c for c in name.lower() if c not in '_- ')


def merged(ranges):
    out = []
    for first, last in sorted(ranges):
        if out and first <= out[-1][1] + 1:
            out[-1] = (out[-1][0], max(out[-1][1], last))
        else:
            out.append((first, last))
    return out


def runs(values):
    """The starts of the runs of equal values over all code points, and their values."""
    starts, of = [], []
    for point, value in enumerate(values):
        if not of or of[-1] != value:
            starts.append(point)
            of.append(value)
    return starts, of


# General_Category: its 30 values (one bit each, in PropertyValueAliases order) and the groups made of them.
categories, groups = [], []
for line in texts['PropertyValueAliases.txt'].splitlines():
    if not line.startswith('gc '):
        continue
    data, _, members = line.partition('#')
    names = [field.strip() for field in data.split(';')[1:]]
    if members.strip():
        groups.append((names, [member.strip() for member in members.split('|')]))
    else:
        categories.append(names)
short_category = [names[0] for names in categories]
if len(categories) != 30:
    raise ValueError('expected the 30 General_Category values')
category_bit = {name: index for index, name in enumerate(short_category)}
category = [category_bit['Cn']] * LIMIT
for first, last, fields in records('DerivedGeneralCategory.txt'):
    for point in range(first, last + 1):
        category[point] = category_bit[fields[0]]
bare = {}


def name_entry(table, name, value):
    key = loose(name)
    if key in table and table[key] != value:
        raise ValueError('two meanings for the loose name ' + repr(name))
    table[key] = value


for index, names in enumerate(categories):
    for name in names:
        name_entry(bare, name, ('Category', 1 << index))
for names, members in groups:
    mask = 0
    for member in members:
        mask |= 1 << category_bit[member]
    for name in names:
        name_entry(bare, name, ('Category', mask))

# The binary properties and their aliases.
binary_ranges = {name: [] for name in BINARY}
for first, last, fields in records('PropList.txt'):
    if fields[0] == 'White_Space':
        binary_ranges['White_Space'].append((first, last))
for first, last, fields in records('DerivedCoreProperties.txt'):
    if fields[0] in ('Alphabetic', 'Uppercase', 'Lowercase'):
        binary_ranges[fields[0]].append((first, last))
for first, last, fields in records('emoji-data.txt'):
    if fields[0] == 'Emoji':
        binary_ranges['Emoji'].append((first, last))
aliases_of = {}
for line in texts['PropertyAliases.txt'].splitlines():
    data = line.split('#', 1)[0].strip()
    if data:
        names = [field.strip() for field in data.split(';')]
        aliases_of[names[1]] = names
for index, name in enumerate(BINARY):
    if not binary_ranges[name]:
        raise ValueError('no code points for ' + name)
    for alias in aliases_of[name]:
        name_entry(bare, alias, ('Binary', index))

# Script: short names in PropertyValueAliases order; Scripts.txt names the long ones, and the rest is Unknown.
scripts, script_names = [], {}
for line in texts['PropertyValueAliases.txt'].splitlines():
    data = line.split('#', 1)[0].strip()
    if not data.startswith('sc '):
        continue
    names = [field.strip() for field in data.split(';')[1:]]
    index = len(scripts)
    scripts.append(names[0])
    for name in names:
        name_entry(script_names, name, index)
if len(scripts) > 256:
    raise ValueError('script indexes no longer fit a byte')
long_index = {}
for line in texts['PropertyValueAliases.txt'].splitlines():
    data = line.split('#', 1)[0].strip()
    if data.startswith('sc '):
        names = [field.strip() for field in data.split(';')[1:]]
        long_index[names[1]] = scripts.index(names[0])
script = [scripts.index('Zzzz')] * LIMIT
for first, last, fields in records('Scripts.txt'):
    for point in range(first, last + 1):
        script[point] = long_index[fields[0]]

# Script_Extensions: the code points ScriptExtensions.txt lists, with their sets; every other code point's set is
# its Script.
extension_sets, extension_ranges = [], []
for first, last, fields in records('ScriptExtensions.txt'):
    members = tuple(sorted(scripts.index(short) for short in fields[0].split()))
    if members not in extension_sets:
        extension_sets.append(members)
    extension_ranges.append((first, last, extension_sets.index(members)))
extension_ranges.sort()
joined = []
for first, last, which in extension_ranges:
    if joined and joined[-1][1] + 1 == first and joined[-1][2] == which:
        joined[-1] = (joined[-1][0], last, which)
    else:
        if joined and first <= joined[-1][1]:
            raise ValueError('overlapping Script_Extensions ranges')
        joined.append((first, last, which))

category_starts, category_of = runs(category)
script_starts, script_of = runs(script)


def rows(items, width=116):
    """Items joined by commas into lines of at most `width` columns, each indented by four spaces."""
    lines, line = [], ''
    for item in items:
        piece = item + ','
        if line and len(line) + 1 + len(piece) > width:
            lines.append('    ' + line)
            line = piece
        else:
            line = piece if not line else line + ' ' + piece
    if line:
        lines.append('    ' + line)
    return '\n'.join(lines)


def array(doc, name, kind, items):
    return '%s\npub static %s: [%s; %d] = [\n%s\n];\n' % (doc, name, kind, len(items), rows(items))


def hex_point(point):
    return '0x%x' % point


def names_table(doc, name, kind, table, value):
    items = ['(%s, %s)' % (json.dumps(key), value(meaning)) for key, meaning in sorted(table.items())]
    return array(doc, name, kind, items)


def property_value(meaning):
    kind, value = meaning
    if kind == 'Category':
        return 'Property::Category(0x%x)' % value
    return 'Property::Binary(%d)' % value


out = ['''//! Unicode %(version)s property tables of Okkama Regex Dialect 1 (#1220): General_Category, Script,
//! Script_Extensions and the binary properties %(binary)s. Generated by
//! tools/generate-unicode-properties.py from the UCD files pinned in tools/data/ucd-%(version)s (manifest.json gives
//! each URL and SHA-256); do not edit. Names are keyed loosely: ASCII lower case, without `_`, `-` and spaces.

use super::Property;

/// The Unicode version of every table here.
pub const UNICODE_VERSION: &str = "%(version)s";
''' % {'version': VERSION, 'binary': ', '.join(BINARY)}]
out.append(array('/// The General_Category values, by their bit in a category mask.', 'CATEGORIES', '&str',
                 [json.dumps(name) for name in short_category]))
out.append(array('/// Where each run of one General_Category starts; the run lasts to the next start.',
                 'CATEGORY_STARTS', 'u32', [hex_point(point) for point in category_starts]))
out.append(array('/// The General_Category of each run, an index into `CATEGORIES`.', 'CATEGORY_OF', 'u8',
                 [str(value) for value in category_of]))
out.append(array('/// The Script values (short names); an index is a script.', 'SCRIPTS', '&str',
                 [json.dumps(name) for name in scripts]))
out.append(array('/// Where each run of one Script starts; the run lasts to the next start.', 'SCRIPT_STARTS',
                 'u32', [hex_point(point) for point in script_starts]))
out.append(array('/// The Script of each run, an index into `SCRIPTS`.', 'SCRIPT_OF', 'u8',
                 [str(value) for value in script_of]))
out.append(array('/// The sets of scripts ScriptExtensions.txt gives, as indexes into `SCRIPTS`.', 'EXTENSION_SETS',
                 '&[u8]', ['&[%s]' % ', '.join(str(member) for member in members) for members in extension_sets]))
out.append(array('/// The code point ranges ScriptExtensions.txt lists, sorted and disjoint: first, last and the\n'
                 '/// index of their set in `EXTENSION_SETS`. Any other code point\'s Script_Extensions is its Script.',
                 'EXTENSIONS', '(u32, u32, u8)',
                 ['(%s, %s, %d)' % (hex_point(first), hex_point(last), which) for first, last, which in joined]))
for index, name in enumerate(BINARY):
    out.append(array('/// The code points with %s, as sorted disjoint ranges.' % name, name.upper(), '(u32, u32)',
                     ['(%s, %s)' % (hex_point(first), hex_point(last))
                      for first, last in merged(binary_ranges[name])]))
out.append(array('/// The binary properties, by the index of `Property::Binary`.', 'BINARY', '&[(u32, u32)]',
                 ['&%s' % name.upper() for name in BINARY]))
out.append(names_table('/// The names `\\p{NAME}` takes, by loose key: General_Category values and groups (as\n'
                       '/// masks) and the binary properties, with all their UCD aliases.',
                       'NAMES', '(&str, Property)', bare, property_value))
out.append(names_table('/// The Script values `\\p{sc=NAME}` and `\\p{scx=NAME}` take, by loose key, with their\n'
                       '/// indexes.',
                       'SCRIPT_NAMES', '(&str, u8)', script_names, str))
text = '\n'.join(out)
if any(len(line) > 120 for line in text.splitlines()):
    raise ValueError('a generated line is longer than 120 columns')
if args.check:
    if args.output.read_text() != text:
        sys.exit(str(args.output) + ' differs from what the pinned UCD files generate')
else:
    args.output.write_text(text)
