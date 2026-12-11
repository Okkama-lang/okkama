"""The builtin registry (#1400, MECH-12): every builtin action name of the language has a row naming the
language contracts whose cases must call it.

`contracts/builtins.json` (schema `ocs-builtins/1`) is written from the Bible's appendix B, the authority.
The compiler's own table of names is evidence: when the implementation tree is present, a name in the table
without a row, or a row the table does not know, fails validation, so a builtin cannot be added without a
contract.
"""

import os
import re

from .model import load_json

SCHEMA = "ocs-builtins/1"


def load_registry(suite_root):
    path = os.path.join(suite_root, "contracts", "builtins.json")
    return load_json(path) if os.path.isfile(path) else None


def table_names(suite_root, doc):
    """Names of the implementation's builtin table, or None when the implementation is not in the tree."""
    rel = doc.get("implementation_table")
    path = os.path.join(os.path.dirname(os.path.abspath(suite_root)), rel) if rel else None
    if not path or not os.path.isfile(path):
        return None
    with open(path, encoding="utf-8") as fh:
        m = re.search(r"const NAMES: \[&str; \d+\] = \[(.*?)\];", fh.read(), re.S)
    return re.findall(r'"([a-z_0-9]+)"', m.group(1)) if m else None


def registry_problems(doc, contracts, names):
    problems = []
    if doc.get("schema") != SCHEMA:
        return ["contracts/builtins.json: schema must be %s" % SCHEMA]
    seen = set()
    for row in doc.get("rows", []):
        name = row.get("name")
        if name in seen:
            problems.append("builtin registry: duplicate row %s" % name)
        seen.add(name)
        if not row.get("receivers") or not row.get("contracts"):
            problems.append("builtin registry: row %s needs receivers and contracts" % name)
        for cid in row.get("contracts", []):
            c = contracts.get(cid)
            if c is None:
                problems.append("builtin registry: row %s names unknown contract %s" % (name, cid))
            elif c.get("scope") != "language":
                problems.append("builtin registry: row %s names %s, which is not a language contract" % (name, cid))
    if names is not None:
        for name in sorted(set(names) - seen):
            problems.append("builtin %s is in the compiler's table but has no registry row (contracts/builtins.json)" % name)
        for name in sorted(seen - set(names)):
            problems.append("builtin registry row %s is not in the compiler's table" % name)
    return problems


def calls(text, name, function):
    if re.search(r"\." + re.escape(name) + r"\(", text):
        return True
    return function and re.search(r"(?<![\w.])" + re.escape(name) + r"\(", text) is not None
