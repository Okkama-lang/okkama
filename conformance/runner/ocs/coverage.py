"""Contract inventory loading and contract -> tests -> results traceability."""

import os
import re

from .model import ASPECTS, CONTRACT_RE, CONTRACTS_SCHEMA, SCOPES, CaseError, load_json

CONTRACT_STATUSES = ("mandatory", "unresolved", "deferred", "informative")

# N/A justifications that say nothing about the rule they excuse (#1400, MECH-14). Each N/A names a reason
# specific to its contract, or the aspect is required.
BLANKET_NA = (
    re.compile(r"no fragile cross-feature interaction", re.I),
    re.compile(r"defines no boundary values distinct from its normal behaviou?r", re.I),
    re.compile(r"^n/a:\s*(none|n/?a|not applicable|nothing|no interaction|no boundary|-)\.?$", re.I),
)


def blanket_na(text):
    return any(p.search(text) for p in BLANKET_NA)


def load_contracts(suite_root):
    cdir = os.path.join(suite_root, "contracts")
    contracts = {}
    errors = []
    for fname in sorted(os.listdir(cdir)):
        if not fname.endswith(".json"):
            continue
        path = os.path.join(cdir, fname)
        data = load_json(path)
        if data.get("schema") != CONTRACTS_SCHEMA:
            continue  # other inventories (stdlib API listing, ledger) live here too
        inventory_scope = data.get("scope")
        if inventory_scope not in SCOPES:
            errors.append("%s: the inventory needs a scope, one of %s" % (fname, SCOPES))
        for c in data.get("contracts", []):
            cid = c.get("id")
            where = "%s: contract %r" % (fname, cid)
            if not isinstance(cid, str) or not CONTRACT_RE.match(cid):
                errors.append("%s: invalid id" % where)
                continue
            if cid in contracts:
                errors.append("duplicate contract id %s (%s and %s)" % (cid, contracts[cid]["_file"], fname))
                continue
            if c.get("status") not in CONTRACT_STATUSES:
                errors.append("%s: status must be one of %s" % (where, CONTRACT_STATUSES))
            aspects = c.get("aspects")
            if not isinstance(aspects, dict) or set(aspects) != set(ASPECTS):
                errors.append("%s: aspects must state every one of %s" % (where, ASPECTS))
            else:
                for k, v in aspects.items():
                    if v != "required" and not (isinstance(v, str) and v.startswith("n/a:") and len(v) > 8):
                        errors.append("%s: aspect %s must be 'required' or 'n/a: <justification>'" % (where, k))
            scope = c.get("scope")
            if scope not in SCOPES:
                errors.append("%s: scope %r is unknown; use one of %s" % (where, scope, SCOPES))
            elif scope != inventory_scope:
                why = c.get("scope_rationale")
                if not (isinstance(why, str) and len(why.strip()) >= 12):
                    errors.append("%s: scope %s differs from its inventory's %s and needs a scope_rationale"
                                  % (where, scope, inventory_scope))
            if isinstance(aspects, dict):
                for k, v in sorted(aspects.items()):
                    if isinstance(v, str) and v.startswith("n/a:") and blanket_na(v):
                        errors.append("%s: aspect %s has a blanket N/A (%r); give a reason specific to the rule "
                                      "or require the aspect" % (where, k, v))
            if c.get("status") == "unresolved" and not c.get("discrepancies"):
                errors.append("%s: unresolved contracts must cite discrepancy-ledger entries" % where)
            if not c.get("title"):
                errors.append("%s: missing title" % where)
            c = dict(c)
            c["_file"] = fname
            contracts[cid] = c
    return contracts, errors


def compute(contracts, cases, results=None):
    """Return (matrix, problems). results: {case_id: record} optional."""
    problems = {"orphan_mappings": [], "gaps": [], "unresolved": [], "uncovered_contracts": [],
                "deferred": [], "duplicate_mappings": []}
    by_contract = {cid: {a: [] for a in ASPECTS} for cid in contracts}
    for case in cases:
        seen = set()
        for entry in case["contracts"]:
            cid = entry["contract"]
            if cid in seen:
                problems["duplicate_mappings"].append("%s maps %s twice" % (case.id, cid))
            seen.add(cid)
            if cid not in contracts:
                problems["orphan_mappings"].append("%s -> %s (no such contract)" % (case.id, cid))
                continue
            for aspect in entry["aspects"]:
                by_contract[cid][aspect].append(case)

    matrix = []
    for cid in sorted(contracts):
        c = contracts[cid]
        row = {"contract": cid, "title": c.get("title"), "status": c.get("status"),
               "family": c.get("family"), "scope": c.get("scope"), "spec_refs": c.get("spec_refs", []),
               "discrepancies": c.get("discrepancies", []), "aspects": {}}
        any_case = False
        for aspect in ASPECTS:
            requirement = c["aspects"][aspect] if isinstance(c.get("aspects"), dict) else "required"
            cs = by_contract[cid][aspect]
            mand = [x for x in cs if x.mandatory]
            any_case = any_case or bool(cs)
            cell = {"requirement": requirement,
                    "cases": [x.id for x in cs],
                    "mandatory_cases": [x.id for x in mand]}
            if results is not None:
                cell["results"] = {x.id: results.get(x.id, {}).get("status", "NOT_RUN") for x in cs}
            if c.get("status") == "mandatory" and requirement == "required" and not mand:
                problems["gaps"].append("%s [%s]" % (cid, aspect))
                cell["gap"] = True
            row["aspects"][aspect] = cell
        if results is not None:
            sts = [results.get(x.id, {}).get("status", "NOT_RUN")
                   for a in ASPECTS for x in by_contract[cid][a] if x.mandatory]
            if not sts:
                row["observed"] = "NO_MANDATORY_CASES"
            elif all(s == "PASS" for s in sts):
                row["observed"] = "ALL_PASS"
            elif any(s == "FAIL" for s in sts):
                row["observed"] = "VIOLATED"
            else:
                row["observed"] = "INCOMPLETE"
        if c.get("status") == "unresolved":
            problems["unresolved"].append("%s (%s)" % (cid, ", ".join(c.get("discrepancies", []))))
        if c.get("status") == "deferred":
            problems["deferred"].append(cid)
        if c.get("status") == "mandatory" and not any_case:
            problems["uncovered_contracts"].append(cid)
        matrix.append(row)
    return matrix, problems
