"""The incremental check of a change to the language scope (#1400, slice 10).

`ocs changed --base REF` compares the suite with the suite at a git revision (the pull request's base) and
fails when the change leaves a new or changed core rule without its tests in the same change:

* a new or changed `scope: language` contract has a required aspect with no evidence case;
* a new or changed case that is a language negative has no `rejection.line` or no `control_of`;
* a case id or a language contract present at the base is gone, and neither the discrepancy ledger nor a
  current case or contract mentions it (an unexplained removal, SPECIFICATION 3).

It prints the new and changed case ids, so that a run can be narrowed to them (`--print-cases`). It reads
only git objects and files; it runs nothing.
"""

import hashlib
import json
import os
import subprocess

from . import coverage as cov
from . import language as lang
from .model import ASPECTS


class ChangeError(Exception):
    pass


def _git(repo, *args, binary=False):
    p = subprocess.run(["git", "-C", repo] + list(args), stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if p.returncode != 0:
        raise ChangeError("git %s: %s" % (" ".join(args), p.stderr.decode("utf-8", "replace").strip()))
    return p.stdout if binary else p.stdout.decode("utf-8")


def _blob(data):
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()


def _canon(contract):
    return json.dumps({k: v for k, v in contract.items() if k != "_file"}, sort_keys=True)


def base_state(repo, base, suite_rel):
    """Contracts {id: canonical json, scope} and cases {id: signature} of the suite at `base`."""
    contracts, cases = {}, {}
    listing = _git(repo, "ls-tree", "-r", base, "--", suite_rel + "/contracts", suite_rel + "/cases")
    by_dir = {}
    for line in listing.splitlines():
        meta, path = line.split("\t", 1)
        blob = meta.split()[2]
        if path.startswith(suite_rel + "/contracts/") and path.endswith(".json"):
            try:
                doc = json.loads(_git(repo, "show", "%s:%s" % (base, path)))
            except ValueError:
                continue
            if doc.get("schema") != "ocs-contracts/2":
                continue
            for c in doc.get("contracts", []):
                contracts[c.get("id")] = (_canon(c), c.get("scope"))
        elif path.startswith(suite_rel + "/cases/"):
            rel = path[len(suite_rel) + len("/cases/"):]
            parts = rel.split("/")
            if len(parts) < 3:
                continue
            case_dir = "/".join(parts[:2])
            by_dir.setdefault(case_dir, {})["/".join(parts[2:])] = blob
    for case_dir, files in by_dir.items():
        if "case.json" not in files:
            continue
        try:
            data = json.loads(_git(repo, "show", "%s:%s/cases/%s/case.json" % (base, suite_rel, case_dir)))
        except ValueError:
            continue
        cases[data.get("id")] = json.dumps(sorted(files.items()))
    return contracts, cases


def current_signature(case):
    files = {}
    for dirpath, _, names in os.walk(case.dir):
        for name in names:
            full = os.path.join(dirpath, name)
            with open(full, "rb") as fh:
                files[os.path.relpath(full, case.dir).replace(os.sep, "/")] = _blob(fh.read())
    return json.dumps(sorted(files.items()))


def check(suite_root, base, profile, rep, contracts, stdlib_root):
    repo = _git(suite_root, "rev-parse", "--show-toplevel").strip()
    suite_rel = os.path.relpath(os.path.realpath(suite_root), os.path.realpath(repo)).replace(os.sep, "/")
    base_contracts, base_cases = base_state(repo, base, suite_rel)
    scope = lang.Scope(profile, contracts, rep.cases, stdlib_root)
    language = scope.contracts
    changed_contracts = sorted(cid for cid in language
                               if cid not in base_contracts or base_contracts[cid][0] != _canon(contracts[cid]))
    changed_cases = sorted(c.id for c in rep.cases
                           if c.id not in base_cases or base_cases[c.id] != current_signature(c))
    by_id = {c.id: c for c in rep.cases}

    # Text that may explain a removal: the ledger, every current case and contract.
    ledger_path = os.path.join(suite_root, "contracts", "discrepancy-ledger.json")
    explaining = open(ledger_path, encoding="utf-8").read() if os.path.isfile(ledger_path) else ""
    explaining += "".join(json.dumps(c.data) for c in rep.cases)
    explaining += "".join(_canon(c) for c in contracts.values())

    errors, notes = [], []
    for cid in changed_contracts:
        c = language[cid]
        for a in ASPECTS:
            if c["aspects"].get(a) == "required" and not scope.evidence[cid][a]:
                errors.append("%s %s: required aspect %s has no evidence case in this change" % (
                    "new contract" if cid not in base_contracts else "changed contract", cid, a))
        if not any(cid in by_id[k].contract_ids() for k in changed_cases):
            notes.append("changed contract %s has no new or changed case in this change" % cid)
    negatives = {c.id for c in scope.negatives()}
    for cid in changed_cases:
        if cid in negatives:
            case = by_id[cid]
            if "line" not in case["expect"]["rejection"]:
                errors.append("language negative %s has no rejection.line" % cid)
            if not case.get("control_of"):
                errors.append("language negative %s has no control_of (its positive control)" % cid)
    for cid in sorted(set(base_cases) - set(by_id)):
        if cid and cid not in explaining:
            errors.append("case %s was removed and nothing explains it (name it in the ledger or a successor's notes)" % cid)
    for cid, (_, sc) in sorted(base_contracts.items()):
        if sc == "language" and cid not in contracts and cid not in explaining:
            errors.append("language contract %s was removed and nothing explains it (name it in the ledger)" % cid)
    return {"base": base, "changed_contracts": changed_contracts, "changed_cases": changed_cases,
            "errors": errors, "notes": notes}
