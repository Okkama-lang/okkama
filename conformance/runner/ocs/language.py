"""The language-only report and gate (#1400, MECH-02 and MECH-20).

Contracts carry a `scope`; only `scope: language` contracts are obligations here. A case is *evidence* for a
language contract when it is mandatory, maps to the contract, imports no standard module outside the
allow-list of the gate profile (owner ruling DEC-09) and needs no environment outside the profile's list. A
case that fails either test is *cross-surface*: it stays in the release gate but proves no language rule
until it has a pure twin.

The report gives, per contract, aspect and engine, one verdict:

    missing-mapping   a required aspect has no evidence case
    not-run           evidence cases exist but the engine's results have no record of them
    skipped           a record says NOT_RUN or BLOCKED
    unsupported       a record says UNSUPPORTED
    failing           a record says FAIL, TIMEOUT, CRASH or HARNESS_ERROR
    passing           every evidence case of the aspect is PASS

The gate (`ocs gate --profile language-core`) passes only when every engine the profile names has a run of
the same suite tree and implementation revision, every required aspect is passing on every engine, no
language contract is unresolved or deferred, the inventory and its references validate, and every language
negative names its diagnostic line and its positive control (MECH-16).
"""

import json
import os
import re

from .model import ASPECTS

VERDICTS = ("missing-mapping", "failing", "unsupported", "skipped", "not-run", "passing")
STATUS_VERDICT = {
    "PASS": "passing",
    "FAIL": "failing", "TIMEOUT": "failing", "CRASH": "failing", "HARNESS_ERROR": "failing",
    "UNSUPPORTED": "unsupported",
    "NOT_RUN": "skipped", "BLOCKED": "skipped",
}

_IMPORT_RE = re.compile(r'^\s*import\s+"([^"]+)"', re.M)
_STD_PATH_RE = re.compile(r"\bstd\.([a-z_][a-z0-9_]*(?:\.[a-z_][a-z0-9_]*)*)\.[A-Z]")


def worst(verdicts):
    for v in VERDICTS:
        if v in verdicts:
            return v
    return "passing"


def case_ok_files(case):
    files = list(case["sources"])
    for s in case.get("support", []):
        p = os.path.join(case.dir, s)
        if os.path.isdir(p):
            for dirpath, _, names in os.walk(p):
                files.extend(os.path.relpath(os.path.join(dirpath, n), case.dir) for n in sorted(names)
                             if n.endswith(".ok"))
        elif s.endswith(".ok"):
            files.append(s)
    return files


def std_imports(case, stdlib_root):
    """Standard-library modules a case reaches, by import or by a `std.` path."""
    mods = set()
    for rel in case_ok_files(case):
        with open(os.path.join(case.dir, rel), encoding="utf-8", errors="replace") as fh:
            text = fh.read()
        here = os.path.dirname(os.path.join(case.dir, rel))
        for path in _IMPORT_RE.findall(text):
            bare = path[:-3] if path.endswith(".ok") else path
            if os.path.exists(os.path.join(here, bare + ".ok")):
                continue  # a module of the case itself
            if case.get("harness") and bare.startswith("conformance/"):
                continue  # the suite's harness module
            if os.path.isfile(os.path.join(stdlib_root, bare + ".ok")):
                mods.add(bare)
        for dotted in _STD_PATH_RE.findall(text):
            mods.add(dotted.replace(".", "/"))
    return mods


class Scope(object):
    """The language scope of one suite tree under one gate profile."""

    def __init__(self, profile, contracts, cases, stdlib_root):
        self.profile = profile
        self.allow = set(profile.data.get("std_allow_list", []))
        self.environments = set(profile.data.get("environment_within", []))
        self.engines = list(profile.data.get("engines", []))
        self.contracts = {cid: c for cid, c in contracts.items() if c.get("scope") == "language"}
        self.cases = cases
        self.cross_surface = {}
        self.evidence = {}  # contract -> aspect -> [case]
        for cid in self.contracts:
            self.evidence[cid] = {a: [] for a in ASPECTS}
        self.excluded = {}  # contract -> aspect -> [(case id, why)]
        for case in cases:
            if not case.mandatory or not any(e["contract"] in self.contracts for e in case["contracts"]):
                continue
            why = self.cross_surface_reasons(case, stdlib_root)
            if why:
                self.cross_surface[case.id] = why
            for entry in case["contracts"]:
                cid = entry["contract"]
                if cid not in self.contracts:
                    continue
                for aspect in entry["aspects"]:
                    if why:
                        self.excluded.setdefault(cid, {}).setdefault(aspect, []).append((case.id, "; ".join(why)))
                    else:
                        self.evidence[cid][aspect].append(case)

    def cross_surface_reasons(self, case, stdlib_root):
        why = []
        outside = sorted(std_imports(case, stdlib_root) - self.allow)
        if outside:
            why.append("imports %s (outside the DEC-09 allow-list)" % ", ".join(outside))
        env = sorted(set(case.environment) - self.environments)
        if env:
            why.append("needs environment %s" % ", ".join(env))
        return why

    def required_cases(self):
        """Every evidence case of a language contract, by id."""
        out = {}
        for cid, aspects in self.evidence.items():
            for cs in aspects.values():
                for case in cs:
                    out[case.id] = case
        return out

    def gaps(self):
        out = []
        for cid in sorted(self.contracts):
            c = self.contracts[cid]
            for a in ASPECTS:
                if c["aspects"].get(a) == "required" and not self.evidence[cid][a]:
                    out.append("%s [%s]" % (cid, a))
        return out

    def negatives(self):
        return [c for c in self.required_cases().values() if c["expect"]["outcome"] == "reject"]

    def oracle_obligations(self):
        neg = self.negatives()
        no_line = sorted(c.id for c in neg if "line" not in c["expect"]["rejection"])
        no_control = sorted(c.id for c in neg if not c.get("control_of"))
        return no_line, no_control

    def builtin_gaps(self, registry):
        """Rows of the builtin registry that no evidence case of their contracts calls (MECH-12)."""
        from .builtins import calls
        if not registry:
            return []
        texts = {}
        out = []
        for row in registry.get("rows", []):
            function = "function" in row["receivers"]
            found = False
            for cid in row["contracts"]:
                for cs in self.evidence.get(cid, {}).values():
                    for case in cs:
                        if case.id not in texts:
                            texts[case.id] = "\n".join(open(os.path.join(case.dir, f), encoding="utf-8",
                                                             errors="replace").read() for f in case_ok_files(case))
                        if calls(texts[case.id], row["name"], function):
                            found = True
                            break
                    if found:
                        break
                if found:
                    break
            if not found:
                out.append(row["name"])
        return out

    def open_status(self):
        return sorted("%s (%s)" % (cid, c.get("status")) for cid, c in self.contracts.items()
                      if c.get("status") in ("unresolved", "deferred"))


def run_engine(summary):
    info = summary.get("adapter", {}).get("info", {}) or {}
    return summary.get("engine") or info.get("engine") or summary.get("adapter", {}).get("name")


def run_revision(summary):
    """The implementation a run measured. A source fingerprint, when the adapter reports one, is the identity:
    runs on different runners may restore probes cached at different commits of the same sources."""
    info = summary.get("adapter", {}).get("info", {}) or {}
    revision = info.get("revision")
    if isinstance(revision, dict) and revision.get("source_fingerprint"):
        return json.dumps({"source_fingerprint": revision["source_fingerprint"]})
    return json.dumps(revision, sort_keys=True)


def group_runs(loaded):
    """[(summary, records)] -> {engine: {"runs": [summary], "records": {id: record}}}."""
    engines = {}
    for summary, records in loaded:
        e = engines.setdefault(run_engine(summary), {"runs": [], "records": {}})
        e["runs"].append(summary)
        for cid, rec in records.items():
            # A run filtered to some families records NOT_RUN for the rest: an executed record of another
            # run of the same engine wins over that placeholder.
            if rec.get("status") == "NOT_RUN" and cid in e["records"]:
                continue
            e["records"][cid] = rec
    return engines


def aspect_verdict(cases, records):
    if not cases:
        return "missing-mapping", {}
    per_case = {}
    for case in cases:
        rec = records.get(case.id)
        per_case[case.id] = STATUS_VERDICT.get(rec["status"], "failing") if rec else "not-run"
    return worst(per_case.values()), per_case


def build_report(scope, engines, suite_tree, suite_git, registry=None):
    """The language report as a JSON-serialisable document."""
    names = sorted(engines)
    rows = []
    totals = {e: {v: 0 for v in VERDICTS} for e in names}
    for cid in sorted(scope.contracts):
        c = scope.contracts[cid]
        row = {"contract": cid, "title": c.get("title"), "status": c.get("status"), "family": c.get("family"),
               "spec_refs": c.get("spec_refs", []), "aspects": {}, "verdict": {}}
        for a in ASPECTS:
            req = c["aspects"].get(a)
            cell = {"requirement": req, "cases": [x.id for x in scope.evidence[cid][a]],
                    "cross_surface": [list(x) for x in scope.excluded.get(cid, {}).get(a, [])], "engines": {}}
            if req == "required":
                for e in names:
                    v, per_case = aspect_verdict(scope.evidence[cid][a], engines[e]["records"])
                    cell["engines"][e] = {"verdict": v, "cases": per_case}
            row["aspects"][a] = cell
        for e in names:
            vs = [row["aspects"][a]["engines"][e]["verdict"] for a in ASPECTS if row["aspects"][a]["engines"]]
            row["verdict"][e] = worst(vs) if vs else "passing"
            totals[e][row["verdict"][e]] += 1
        rows.append(row)
    no_line, no_control = scope.oracle_obligations()
    runs = {e: [{"suite_tree_sha256": r.get("suite_tree_sha256"), "suite_git": r.get("suite_git"),
                 "implementation": (r.get("adapter", {}).get("info", {}) or {}).get("revision"),
                 "adapter": r.get("adapter", {}).get("name"), "overrides": r.get("adapter", {}).get("overrides"),
                 "profile": r.get("profile"), "started_utc": r.get("started_utc")} for r in engines[e]["runs"]]
            for e in names}
    return {
        "schema": "ocs-language-report/1",
        "scope": "language",
        "suite_tree_sha256": suite_tree,
        "suite_git": suite_git,
        "gate_profile": scope.profile.name,
        "engines_required": scope.engines,
        "engines_reported": names,
        "runs": runs,
        "contracts_in_scope": len(scope.contracts),
        "required_aspects": sum(1 for c in scope.contracts.values() for a in ASPECTS
                                if c["aspects"].get(a) == "required"),
        "missing_mappings": scope.gaps(),
        "cross_surface_cases": {k: v for k, v in sorted(scope.cross_surface.items())},
        "negatives": len(scope.negatives()),
        "negatives_without_line": no_line,
        "negatives_without_control": no_control,
        "open_contracts": scope.open_status(),
        "builtins_without_a_calling_case": scope.builtin_gaps(registry),
        "totals": totals,
        "contracts": rows,
    }


def render_report_md(doc):
    out = ["# Okkama language report", ""]
    out.append("- Suite tree: `%s` (git %s)" % (doc["suite_tree_sha256"][:16], json.dumps(doc["suite_git"])))
    out.append("- Gate profile: `%s`; engines required: %s; engines reported: %s" % (
        doc["gate_profile"], ", ".join(doc["engines_required"]) or "none",
        ", ".join(doc["engines_reported"]) or "none"))
    for e, runs in sorted(doc["runs"].items()):
        impls = sorted({json.dumps(r["implementation"], sort_keys=True) for r in runs})
        trees = sorted({(r["suite_tree_sha256"] or "")[:16] for r in runs})
        out.append("- Engine `%s`: %d run(s), implementation %s, suite tree %s, started %s to %s" % (
            e, len(runs), " / ".join(impls), ", ".join("`%s`" % t for t in trees),
            min(r["started_utc"] or "" for r in runs), max(r["started_utc"] or "" for r in runs)))
    out.append("- Contracts in scope: %d; required aspects: %d; missing mappings: %d" % (
        doc["contracts_in_scope"], doc["required_aspects"], len(doc["missing_mappings"])))
    out.append("- Language negatives: %d; without `rejection.line`: %d; without `control_of`: %d" % (
        doc["negatives"], len(doc["negatives_without_line"]), len(doc["negatives_without_control"])))
    out.append("- Cross-surface cases (not counted as language evidence): %d" % len(doc["cross_surface_cases"]))
    if doc.get("builtins_without_a_calling_case"):
        out.append("- Builtin actions no language case calls: %s" % ", ".join(doc["builtins_without_a_calling_case"]))
    if doc["open_contracts"]:
        out.append("- Unresolved or deferred language contracts: %s" % ", ".join(doc["open_contracts"]))
    out.append("")
    out.append("A mapping is not a pass, and a count is not coverage: each verdict below names the state of the "
               "evidence for one rule on one engine.")
    out.append("")
    if doc["engines_reported"]:
        out.append("| Engine | " + " | ".join(VERDICTS) + " |")
        out.append("|---|" + "---|" * len(VERDICTS))
        for e in doc["engines_reported"]:
            out.append("| %s | %s |" % (e, " | ".join(str(doc["totals"][e][v]) for v in VERDICTS)))
        out.append("")
    fams = {}
    for row in doc["contracts"]:
        fams.setdefault(row.get("family") or row["contract"].split(".")[0], []).append(row)
    engines = doc["engines_reported"]
    for fam in sorted(fams):
        out.append("## %s" % fam)
        out.append("")
        head = "| Contract | Aspect | Cases |" + "".join(" %s |" % e for e in engines)
        out.append(head)
        out.append("|---|---|---|" + "---|" * len(engines))
        for row in fams[fam]:
            first = True
            for a in ASPECTS:
                cell = row["aspects"][a]
                label = ("`%s` %s<br>%s" % (row["contract"], row["title"], "<br>".join(row["spec_refs"]))) if first else ""
                first = False
                if cell["requirement"] != "required":
                    out.append("| %s | %s | %s |%s" % (label, a, cell["requirement"].replace("|", "/"),
                                                       "".join(" n/a |" for _ in engines)))
                    continue
                cases = ", ".join("`%s`" % x for x in cell["cases"]) or "**none**"
                if cell["cross_surface"]:
                    cases += " (cross-surface, not counted: %s)" % ", ".join("`%s`" % x[0] for x in cell["cross_surface"])
                out.append("| %s | %s | %s |%s" % (label, a, cases, "".join(
                    " %s |" % cell["engines"][e]["verdict"] for e in engines)))
        out.append("")
    if doc["missing_mappings"]:
        out.append("## Missing mappings")
        out.append("")
        out.extend("- " + g for g in doc["missing_mappings"])
        out.append("")
    if doc["cross_surface_cases"]:
        out.append("## Cross-surface cases")
        out.append("")
        out.extend("- `%s`: %s" % (k, "; ".join(v)) for k, v in sorted(doc["cross_surface_cases"].items()))
        out.append("")
    return "\n".join(out) + "\n"


def gate_reasons(scope, engines, current_tree, contract_errors, registry=None):
    """Every reason the language gate is not passed; an empty list is a pass."""
    reasons = []
    runs = [r for e in engines.values() for r in e["runs"]]
    if not runs:
        return ["no results"]
    trees = {r.get("suite_tree_sha256") for r in runs}
    if trees != {current_tree}:
        reasons.append("results come from suite trees %s but the current suite tree is %s" % (
            sorted((t or "?")[:12] for t in trees), current_tree[:12]))
    revisions = {run_revision(r) for r in runs}
    if len(revisions) != 1:
        reasons.append("results come from different implementation revisions: %s" % sorted(revisions))
    for e in scope.engines:
        if e not in engines:
            reasons.append("engine %s has no run" % e)
    if contract_errors:
        reasons.append("language contract inventory invalid: %d problems (run `ocs validate`)" % len(contract_errors))
    if scope.open_status():
        reasons.append("unresolved or deferred language contracts: %s" % ", ".join(scope.open_status()))
    gaps = scope.gaps()
    if gaps:
        reasons.append("missing mapping: %d required aspects of language contracts have no evidence case (%s%s)" % (
            len(gaps), ", ".join(gaps[:5]), ", ..." if len(gaps) > 5 else ""))
    unbuilt = scope.builtin_gaps(registry)
    if unbuilt:
        reasons.append("builtin registry: %d builtin actions have no language case that calls them (%s%s)" % (
            len(unbuilt), ", ".join(unbuilt[:8]), ", ..." if len(unbuilt) > 8 else ""))
    required = scope.required_cases()
    for e in scope.engines:
        if e not in engines:
            continue
        counts = {}
        for cid in required:
            rec = engines[e]["records"].get(cid)
            st = rec["status"] if rec else "NOT_RUN"
            counts[st] = counts.get(st, 0) + 1
        passed = counts.get("PASS", 0)
        if passed != len(required):
            reasons.append("engine %s: %d/%d language cases PASS (%s)" % (e, passed, len(required), ", ".join(
                "%d %s" % (n, s) for s, n in sorted(counts.items()) if s != "PASS")))
    no_line, no_control = scope.oracle_obligations()
    if no_line or no_control:
        reasons.append("oracle obligations incomplete: %d language negatives without rejection.line, "
                       "%d without control_of" % (len(no_line), len(no_control)))
    return reasons
