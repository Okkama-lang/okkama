#!/usr/bin/env python3
"""Runner self-tests: deliberate failures must never become PASS.

Run: python3 runner-tests/test_runner.py   (from the conformance directory)

Each test builds a throwaway mini-suite (the real runner code plus synthetic
cases, contracts and profiles) and drives the real `ocs` command line against
runner-tests/fake_adapter.py, whose behaviour models one class of wrong
implementation or broken adapter.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SUITE = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(SUITE, "runner"))

from ocs import model  # noqa: E402
from ocs.judge import Observation, judge, validate_response  # noqa: E402

LEVEL_DIR = "L00-bootstrap"
SRC_OK = "module app v1.0.0;\n\nmain() is int {\n    0;\n}\n"
LANG_REF = "docs/agents/language.md#1"
NA = {"boundary": "n/a: synthetic contract", "invalid": "n/a: synthetic contract",
      "interaction": "n/a: synthetic contract"}


def contract(cid, scope="language", status="mandatory", **aspects):
    a = dict(NA)
    a["normal"] = "required"
    a.update(aspects)
    c = {"id": cid, "title": cid.lower(), "status": status, "scope": scope, "spec_refs": [LANG_REF], "aspects": a}
    if scope != "language":
        c["scope_rationale"] = "synthetic contract outside the language"
    return c


def base_case(cid, **over):
    d = {
        "schema": "ocs-case/2", "id": "L00." + cid, "title": "t " + cid, "purpose": "self-test",
        "level": "L00", "contracts": [{"contract": "T.ONE", "aspects": ["normal"]}],
        "mode": "run", "sources": ["main.ok"], "entry": "main.ok",
        "expect": {"outcome": "success", "exit_status": 0, "stdout": {"text": "hello\n"}},
        "spec_refs": [LANG_REF], "budget": {"timeout_s": 20},
        "provenance": {"origin": "runner self-test", "expected_basis": "synthetic"},
        "status": "mandatory",
    }
    d.update(over)
    return d


class MiniSuite(object):
    def __init__(self):
        # The suite sits in a repository: references resolve against its parent directory.
        self.base = os.path.realpath(tempfile.mkdtemp(prefix="ocs-selftest-"))
        self.root = os.path.join(self.base, "conformance")
        os.makedirs(os.path.join(self.base, "docs", "agents"))
        with open(os.path.join(self.base, "docs", "agents", "language.md"), "w") as fh:
            fh.write("# Language\n\n## 1. Lexical structure\n\n### Exhaustiveness\n")
        os.makedirs(self.root)
        shutil.copytree(os.path.join(SUITE, "runner"), os.path.join(self.root, "runner"),
                        ignore=shutil.ignore_patterns("__pycache__"))
        shutil.copy(os.path.join(SUITE, "ocs"), os.path.join(self.root, "ocs"))
        rel = json.load(open(os.path.join(SUITE, "release.json")))
        rel["stdlib"]["default_root"] = "stdlib"
        json.dump(rel, open(os.path.join(self.root, "release.json"), "w"))
        os.makedirs(os.path.join(self.root, "stdlib"))
        for lv in model.LEVELS.values():
            os.makedirs(os.path.join(self.root, "cases", lv))
        os.makedirs(os.path.join(self.root, "harness", "okkama", "conformance"))
        os.makedirs(os.path.join(self.root, "fixtures"))
        os.makedirs(os.path.join(self.root, "defects"))
        os.makedirs(os.path.join(self.root, "contracts"))
        os.makedirs(os.path.join(self.root, "profiles"))
        os.makedirs(os.path.join(self.root, "adapters", "fake"))
        shutil.copy(os.path.join(HERE, "fake_adapter.py"), os.path.join(self.root, "adapters", "fake", "fake_adapter.py"))
        json.dump({"schema": "ocs-adapter-config/2", "protocol": "ocs-adapter/2", "name": "fake",
                   "command": [sys.executable, "{adapter_dir}/fake_adapter.py"], "pass_env": ["PATH"]},
                  open(os.path.join(self.root, "adapters", "fake", "adapter.json"), "w"))
        json.dump({"schema": "ocs-ledger/2", "description": "self-test", "implementation_observed": "fake",
                   "entries": [{"id": "D-999", "subject": "synthetic", "sources": [], "observed": "", "intended_contract": "",
                                "authority": "", "conformance_expectation": "", "resolution": "unresolved", "cases": [], "contracts": []}]},
                  open(os.path.join(self.root, "contracts", "discrepancy-ledger.json"), "w"))
        self.contracts([contract("T.ONE")])
        self.profile("everything", "release-member", {"levels": list(model.LEVELS), "environment_within":
                                                      ["stdout", "stderr", "sqlite"]})
        self.profile("full-release", "release-gate", {"levels": list(model.LEVELS)}, members=["everything"])
        self.profile("language-core", "language-gate", {"levels": list(model.LEVELS)},
                     engines=["jit", "interp"], std_allow_list=["io/stdout"],
                     environment_within=["stdout", "stderr"])

    def contracts(self, items, scope="language"):
        json.dump({"schema": "ocs-contracts/2", "family": "T", "scope": scope, "contracts": items},
                  open(os.path.join(self.root, "contracts", "t.json"), "w"))

    def profile(self, name, kind, select, members=None, **extra):
        doc = {"schema": "ocs-profile/2", "name": name, "kind": kind, "description": "self-test", "select": select}
        if members:
            doc["members"] = members
        doc.update(extra)
        json.dump(doc, open(os.path.join(self.root, "profiles", name + ".json"), "w"))

    def add(self, slug, data, files=None):
        d = os.path.join(self.root, "cases", LEVEL_DIR, slug)
        os.makedirs(d, exist_ok=True)
        for rel, text in (files or {"main.ok": SRC_OK}).items():
            p = os.path.join(d, rel)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            open(p, "w").write(text)
        json.dump(data, open(os.path.join(d, "case.json"), "w"))
        return d

    def ocs(self, *args, behavior=None, extra_env=None):
        cmd = [sys.executable, os.path.join(self.root, "ocs")] + list(args)
        if behavior is not None:
            cmd += ["--adapter-env", "OCS_FAKE_BEHAVIOR=" + behavior]
        for k, v in (extra_env or {}).items():
            cmd += ["--adapter-env", "%s=%s" % (k, v)]
        return subprocess.run(cmd, cwd=self.root, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              universal_newlines=True, timeout=300)

    def run_case(self, cid, behavior, extra_env=None, extra=()):
        out = os.path.join(self.root, "reports", "out-%s-%s" % (cid, behavior))
        p = self.ocs("run", "--adapter", "adapters/fake/adapter.json", "--profile", "full-release",
                     "--case", "L00." + cid, "--out", out, "--quiet", "--keep", "none", *extra,
                     behavior=behavior, extra_env=extra_env)
        recs = {}
        path = os.path.join(out, "results.jsonl")
        if not os.path.exists(path):
            raise AssertionError("no results: " + p.stdout)
        with open(path) as fh:
            for line in fh:
                r = json.loads(line)
                recs[r["id"]] = r
        return recs["L00." + cid], recs, p

    def run_engine(self, name, engine, behavior="success", extra_env=None, extra=()):
        """A run of the whole mini suite by one engine of the fake implementation."""
        out = os.path.join(self.root, "reports", name)
        env = {"OCS_FAKE_ENGINE": engine}
        env.update(extra_env or {})
        p = self.ocs("run", "--adapter", "adapters/fake/adapter.json", "--profile", "full-release", "--out", out,
                     "--quiet", "--keep", "none", *extra, behavior=behavior, extra_env=env)
        if not os.path.exists(os.path.join(out, "results.jsonl")):
            raise AssertionError("no results: " + p.stdout)
        return out

    def close(self):
        shutil.rmtree(self.base, ignore_errors=True)


class CoverageFreshness(unittest.TestCase):
    def test_check_detects_stale_or_missing_files_without_writing(self):
        suite = MiniSuite()
        try:
            suite.add("covered", base_case("covered"))
            self.assertEqual(suite.ocs("coverage").returncode, 0)
            self.assertEqual(suite.ocs("coverage", "--check").returncode, 0)
            for name in ("matrix.json", "COVERAGE.md"):
                path = os.path.join(suite.root, "coverage", name)
                with open(path, "a") as fh:
                    fh.write("stale")
                result = suite.ocs("coverage", "--check")
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(name, result.stdout)
                with open(path) as fh:
                    self.assertTrue(fh.read().endswith("stale"))
                suite.ocs("coverage")
                os.unlink(path)
                self.assertNotEqual(suite.ocs("coverage", "--check").returncode, 0)
                self.assertFalse(os.path.exists(path))
                suite.ocs("coverage")
            # Changing an input also invalidates the snapshot. Incomplete coverage can still be current.
            suite.contracts([contract("T.ONE"), contract("T.TWO")])
            self.assertNotEqual(suite.ocs("coverage", "--check").returncode, 0)
            self.assertNotEqual(suite.ocs("coverage").returncode, 0)
            self.assertEqual(suite.ocs("coverage", "--check").returncode, 0)
        finally:
            shutil.rmtree(suite.base)


class RunnerBehaviour(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        s = cls.suite = MiniSuite()
        s.add("success", base_case("success"))
        s.add("reject", base_case("reject", expect={"outcome": "reject", "rejection": {"stages": ["parse"], "categories": ["syntax"]}}))
        s.add("runtime", base_case("runtime", expect={"outcome": "failure", "failure": {"stages": ["runtime"], "categories": ["runtime"]},
                                                      "stdout": {"text": ""}}))
        s.add("uncaught", base_case("uncaught", expect={"outcome": "failure", "failure": {"stages": ["runtime"], "categories": ["uncaught-error"],
                                                                                          "error_type": "Broken"}}))
        s.add("async", base_case("async", expect={"outcome": "success", "exit_status": 0, "stdout": {"text": "started\ndone\n"}}))
        s.add("artifact", base_case("artifact", expect={"outcome": "success", "exit_status": 0, "stdout": {"text": ""},
                                                        "artifacts": [{"path": "out.txt", "text": "payload\n"}]}))
        s.add("timeout", base_case("timeout", budget={"timeout_s": 2}))
        s.add("fixture", base_case("fixture", requires={"fixtures": ["missing-fixture"]}))
        s.add("needs-sqlite", base_case("needs-sqlite", requires={"environment": ["sqlite"]}))
        s.add("partial", base_case("partial", expect={"outcome": "success", "exit_status": 0, "stdout": {"partial_order": {
            "lines": ["a", "b", "c"], "before": [["a", "c"]]}, "justification": "concurrent writers"}}))
        s.add("check", base_case("check", mode="check", expect={"outcome": "success"}))

    @classmethod
    def tearDownClass(cls):
        cls.suite.close()

    def status(self, cid, behavior, **kw):
        rec, _, p = self.suite.run_case(cid, behavior, **kw)
        return rec["status"], rec, p

    def assertStatus(self, cid, behavior, expected, **kw):
        st, rec, p = self.status(cid, behavior, **kw)
        self.assertEqual(st, expected, "%s/%s -> %s %s\n%s" % (cid, behavior, st, rec.get("reasons"), p.stdout[-2000:]))
        return rec

    # Positive controls: without them a runner that fails everything would pass these tests.
    def test_control_success(self):
        self.assertStatus("success", "success", "PASS")

    def test_control_reject(self):
        self.assertStatus("reject", "reject-syntax-parse", "PASS")

    def test_control_uncaught(self):
        self.assertStatus("uncaught", "uncaught-right-type", "PASS")

    def test_control_runtime(self):
        self.assertStatus("runtime", "runtime-error", "PASS")

    def test_control_artifact(self):
        self.assertStatus("artifact", "artifact-ok", "PASS")

    def test_control_check_mode(self):
        self.assertStatus("check", "accept", "PASS")

    # Wrong program observations.
    def test_wrong_output(self):
        self.assertStatus("success", "wrong-output", "FAIL")

    def test_no_trimming(self):
        self.assertStatus("success", "extra-trailing-space", "FAIL")

    def test_no_line_ending_normalisation(self):
        self.assertStatus("success", "crlf-output", "FAIL")

    def test_unexpected_stderr(self):
        self.assertStatus("success", "unexpected-stderr", "FAIL")

    def test_wrong_exit_status(self):
        self.assertStatus("success", "wrong-exit", "FAIL")

    def test_invalid_program_executes(self):
        self.assertStatus("reject", "success", "FAIL")

    def test_wrong_error_category(self):
        self.assertStatus("reject", "reject-semantic-check", "FAIL")

    def test_wrong_error_stage(self):
        rec = self.assertStatus("reject", "reject-syntax-check", "FAIL")
        self.assertTrue(any("stage" in r for r in rec["reasons"]))

    def test_failure_exit_status(self):
        # DEC-06: a failing run's exit status is normative when the case states it.
        self.suite.add("runtime-one", base_case("runtime-one", expect={"outcome": "failure", "failure": {
            "stages": ["runtime"], "categories": ["runtime"], "exit_status": 1}, "stdout": {"text": ""}}))
        self.assertStatus("runtime-one", "runtime-error", "PASS")
        self.suite.add("runtime-two", base_case("runtime-two", expect={"outcome": "failure", "failure": {
            "stages": ["runtime"], "categories": ["runtime"], "exit_status": 2}, "stdout": {"text": ""}}))
        self.assertStatus("runtime-two", "runtime-error", "FAIL")

    def test_runtime_error_is_not_uncaught_error(self):
        self.assertStatus("uncaught", "runtime-error", "FAIL")

    def test_wrong_uncaught_type(self):
        self.assertStatus("uncaught", "uncaught-other-type", "FAIL")

    def test_missing_async_completion(self):
        self.assertStatus("async", "missing-async-completion", "FAIL")

    def test_artifact_corruption(self):
        self.assertStatus("artifact", "artifact-corrupt", "FAIL")

    def test_artifact_missing(self):
        self.assertStatus("artifact", "artifact-missing", "FAIL")

    def test_partial_order_accepts_permitted_schedule(self):
        self.assertStatus("partial", "partial-order", "PASS", extra_env={"OCS_FAKE_STDOUT": "b\\na\\nc\\n"})

    def test_partial_order_rejects_violation(self):
        self.assertStatus("partial", "partial-order", "FAIL", extra_env={"OCS_FAKE_STDOUT": "c\\nb\\na\\n"})

    def test_partial_order_rejects_missing_line(self):
        self.assertStatus("partial", "partial-order", "FAIL", extra_env={"OCS_FAKE_STDOUT": "a\\nc\\n"})

    # Execution problems never satisfy an expected language error.
    def test_timeout(self):
        rec = self.assertStatus("timeout", "timeout", "TIMEOUT")
        self.assertLess(rec["elapsed_s"], 30)

    def test_timeout_is_not_runtime_error(self):
        st, _, _ = self.status("runtime", "timeout", extra=("--timeout-scale", "0.1"))
        self.assertEqual(st, "TIMEOUT")

    def test_crash(self):
        self.assertStatus("success", "crash", "CRASH")

    def test_crash_is_not_expected_error(self):
        self.assertStatus("runtime", "crash", "CRASH")

    def test_internal_error_is_crash_not_runtime_error(self):
        self.assertStatus("runtime", "internal-error", "CRASH")

    # Adapter protocol violations.
    def test_malformed_response(self):
        self.assertStatus("success", "malformed", "HARNESS_ERROR")

    def test_missing_response(self):
        self.assertStatus("success", "no-response", "HARNESS_ERROR")

    def test_verdict_from_adapter_rejected(self):
        self.assertStatus("success", "verdict", "HARNESS_ERROR")

    def test_wrong_protocol(self):
        self.assertStatus("success", "wrong-protocol", "HARNESS_ERROR")

    def test_lying_exit_status(self):
        self.assertStatus("success", "lying-exit", "HARNESS_ERROR")

    def test_failure_with_zero_exit(self):
        self.assertStatus("runtime", "failed-exit-zero", "HARNESS_ERROR")

    def test_acceptance_in_run_mode(self):
        self.assertStatus("success", "accept-in-run-mode", "HARNESS_ERROR")

    def test_unsupported_mode(self):
        self.assertStatus("success", "unsupported", "UNSUPPORTED")

    # Environment and isolation.
    def test_missing_fixture_blocks(self):
        self.assertStatus("fixture", "success", "BLOCKED")

    def test_unavailable_environment_blocks(self):
        self.assertStatus("needs-sqlite", "success", "BLOCKED", extra=("--unavailable", "sqlite"))

    def test_source_isolation(self):
        before = open(os.path.join(self.suite.root, "cases", LEVEL_DIR, "success", "main.ok")).read()
        self.assertStatus("success", "modify-source", "PASS")
        after = open(os.path.join(self.suite.root, "cases", LEVEL_DIR, "success", "main.ok")).read()
        self.assertEqual(before, after)

    def test_omitted_execution_is_not_run(self):
        _, recs, p = self.suite.run_case("success", "success")
        self.assertEqual(recs["L00.reject"]["status"], "NOT_RUN")
        self.assertNotEqual(p.returncode, 0, "a run with NOT_RUN mandatory cases must not exit 0")


class GateBehaviour(unittest.TestCase):
    def test_gate_requires_everything(self):
        s = MiniSuite()
        try:
            s.add("one", base_case("one"))
            s.add("two", base_case("two"))
            out = os.path.join(s.root, "reports", "partial")
            s.ocs("run", "--adapter", "adapters/fake/adapter.json", "--profile", "full-release", "--case", "L00.one",
                  "--out", out, "--quiet", behavior="success")
            g = s.ocs("gate", "--results", out)
            self.assertNotEqual(g.returncode, 0)
            self.assertIn("NOT PASSED", g.stdout)
            self.assertIn("1/2 PASS", g.stdout)
            # Positive control: complete run with complete coverage passes the gate.
            full = os.path.join(s.root, "reports", "full")
            s.ocs("run", "--adapter", "adapters/fake/adapter.json", "--profile", "full-release", "--out", full, "--quiet",
                  behavior="success")
            g = s.ocs("gate", "--results", full)
            self.assertEqual(g.returncode, 0, g.stdout)
            self.assertIn("PASSED", g.stdout)
            # A coverage gap blocks the gate even when every case passes.
            s.contracts([contract("T.ONE"), contract("T.TWO", invalid="required")])
            full2 = os.path.join(s.root, "reports", "full2")
            s.ocs("run", "--adapter", "adapters/fake/adapter.json", "--profile", "full-release", "--out", full2, "--quiet",
                  behavior="success")
            g = s.ocs("gate", "--results", full2)
            self.assertNotEqual(g.returncode, 0)
            self.assertIn("coverage obligations incomplete", g.stdout)
            # Results from a different suite tree (changed expectations) are refused.
            g = s.ocs("gate", "--results", full)
            self.assertIn("suite trees", g.stdout)
            # Unresolved contracts block the gate.
            c = contract("T.ONE", status="unresolved")
            c["discrepancies"] = ["D-999"]
            s.contracts([c])
            full3 = os.path.join(s.root, "reports", "full3")
            s.ocs("run", "--adapter", "adapters/fake/adapter.json", "--profile", "full-release", "--out", full3, "--quiet",
                  behavior="success")
            g = s.ocs("gate", "--results", full3)
            self.assertIn("unresolved normative contracts", g.stdout)
            # A milestone profile is never reported as a release claim.
            s.profile("frontend", "milestone", {"levels": list(model.LEVELS), "modes": ["parse", "check"]})
            g = s.ocs("gate", "--profile", "frontend", "--results", full3)
            self.assertIn("not a release claim", g.stdout)
        finally:
            s.close()


class DiscoveryBehaviour(unittest.TestCase):
    def validate(self, setup):
        s = MiniSuite()
        try:
            setup(s)
            p = s.ocs("validate")
            return p.returncode, p.stdout
        finally:
            s.close()

    def test_clean_suite_validates(self):
        rc, out = self.validate(lambda s: s.add("ok", base_case("ok")))
        self.assertEqual(rc, 0, out)

    def test_duplicate_ids(self):
        def setup(s):
            s.add("a", base_case("same"))
            s.add("b", base_case("same"))
        rc, out = self.validate(setup)
        self.assertNotEqual(rc, 0)
        self.assertIn("duplicate case id", out)

    def test_undiscovered_source(self):
        def setup(s):
            s.add("ok", base_case("ok"))
            d = os.path.join(s.root, "cases", LEVEL_DIR, "forgotten")
            os.makedirs(d)
            open(os.path.join(d, "main.ok"), "w").write(SRC_OK)
        rc, out = self.validate(setup)
        self.assertNotEqual(rc, 0)
        self.assertIn("undiscovered", out)

    def test_unlisted_support_module(self):
        def setup(s):
            s.add("ok", base_case("ok"), files={"main.ok": SRC_OK, "helper.ok": SRC_OK})
        rc, out = self.validate(setup)
        self.assertNotEqual(rc, 0)
        self.assertIn("neither a declared source nor support", out)

    def test_invalid_expected_data(self):
        def setup(s):
            s.add("ok", base_case("ok", expect={"outcome": "success", "exit_status": 300, "stdout": {"text": ""}}))
        rc, out = self.validate(setup)
        self.assertNotEqual(rc, 0)
        self.assertIn("exit_status", out)

    def test_orphan_contract_mapping(self):
        def setup(s):
            s.add("ok", base_case("ok", contracts=[{"contract": "T.MISSING", "aspects": ["normal"]}]))
        rc, out = self.validate(setup)
        self.assertNotEqual(rc, 0)
        self.assertIn("orphan contract mapping", out)

    def test_mandatory_case_outside_profiles(self):
        def setup(s):
            s.add("ok", base_case("ok", requires={"environment": ["tls"]}))
        rc, out = self.validate(setup)
        self.assertNotEqual(rc, 0)
        self.assertIn("selected by no release-member profile", out)

    def test_unknown_ledger_reference(self):
        def setup(s):
            s.add("ok", base_case("ok"))
            c = contract("T.ONE", status="unresolved")
            c["discrepancies"] = ["D-404"]
            s.contracts([c])
        rc, out = self.validate(setup)
        self.assertNotEqual(rc, 0)
        self.assertIn("unknown ledger entry D-404", out)

    def test_level_mismatch(self):
        def setup(s):
            c = base_case("ok")
            c["id"] = "L01.ok"
            c["level"] = "L01"
            s.add("ok", c)
        rc, out = self.validate(setup)
        self.assertNotEqual(rc, 0)
        self.assertIn("does not match directory", out)


class ContractInventoryValidation(unittest.TestCase):
    """#1400 slice 1: scopes, references and N/A rationales are validated (MECH-01, MECH-02, MECH-14)."""

    def validate(self, items=None, case=None, inventory_scope="language", files=None):
        s = MiniSuite()
        try:
            s.add("ok", case or base_case("ok"))
            if items is not None:
                s.contracts(items, scope=inventory_scope)
            for rel, text in (files or {}).items():
                path = os.path.join(s.base, rel)
                os.makedirs(os.path.dirname(path), exist_ok=True)
                open(path, "w").write(text)
            p = s.ocs("validate")
            return p.returncode, p.stdout
        finally:
            s.close()

    def test_control_anchored_reference_validates(self):
        c = contract("T.ONE")
        c["spec_refs"] = ["docs/agents/language.md#1", "docs/agents/language.md#exhaustiveness", "#1400"]
        rc, out = self.validate([c])
        self.assertEqual(rc, 0, out)

    def test_broken_anchor_fails(self):
        c = contract("T.ONE")
        c["spec_refs"] = ["docs/agents/language.md#11.9"]
        rc, out = self.validate([c])
        self.assertNotEqual(rc, 0)
        self.assertIn("unknown anchor #11.9", out)

    def test_dead_document_fails(self):
        c = contract("T.ONE")
        c["spec_refs"] = ["docs/okkama-spec-11072026.md#11.9"]
        rc, out = self.validate([c])
        self.assertNotEqual(rc, 0)
        self.assertIn("unknown reference path docs/okkama-spec-11072026.md", out)

    def test_unanchored_authority_fails(self):
        c = contract("T.ONE")
        c["spec_refs"] = ["docs/agents/language.md"]
        rc, out = self.validate([c])
        self.assertNotEqual(rc, 0)
        self.assertIn("needs an anchor", out)

    def test_narrative_document_is_not_an_authority(self):
        c = contract("T.ONE")
        c["spec_refs"] = ["docs/OkkamaBook.md#once-let"]
        rc, out = self.validate([c], files={"docs/OkkamaBook.md": "# Book\n\n## once let\n"})
        self.assertNotEqual(rc, 0)
        self.assertIn("is not a language authority", out)

    def test_stale_case_reference_fails(self):
        rc, out = self.validate(case=base_case("ok", spec_refs=[LANG_REF, "docs/okkama-spec-11072026.md#3"]))
        self.assertNotEqual(rc, 0)
        self.assertIn("case L00.ok: stale or unknown reference", out)

    def test_unknown_scope_fails(self):
        c = contract("T.ONE")
        c["scope"] = "core"
        rc, out = self.validate([c])
        self.assertNotEqual(rc, 0)
        self.assertIn("scope 'core' is unknown", out)

    def test_missing_scope_fails(self):
        c = contract("T.ONE")
        del c["scope"]
        rc, out = self.validate([c])
        self.assertNotEqual(rc, 0)
        self.assertIn("scope None is unknown", out)

    def test_out_of_scope_contract_needs_rationale(self):
        c = contract("T.ONE", scope="tooling")
        del c["scope_rationale"]
        rc, out = self.validate([c])
        self.assertNotEqual(rc, 0)
        self.assertIn("needs a scope_rationale", out)
        rc, out = self.validate([contract("T.ONE", scope="tooling")])
        self.assertEqual(rc, 0, out)

    def test_blanket_interaction_na_fails(self):
        c = contract("T.ONE", interaction="n/a: no fragile cross-feature interaction is identified in the audited sources")
        rc, out = self.validate([c])
        self.assertNotEqual(rc, 0)
        self.assertIn("blanket N/A", out)

    def test_blanket_boundary_na_fails(self):
        c = contract("T.ONE", boundary="n/a: the contract defines no boundary values distinct from its normal behaviour")
        rc, out = self.validate([c])
        self.assertNotEqual(rc, 0)
        self.assertIn("aspect boundary has a blanket N/A", out)

    def test_control_of_must_name_a_passing_case(self):
        neg = base_case("neg", mode="check", expect={"outcome": "reject", "rejection": {
            "stages": ["check"], "categories": ["semantic"]}}, control_of="L00.missing")
        s = MiniSuite()
        try:
            s.add("ok", base_case("ok"))
            s.add("neg", neg)
            p = s.ocs("validate")
            self.assertNotEqual(p.returncode, 0)
            self.assertIn("control_of names unknown case L00.missing", p.stdout)
            neg["control_of"] = "L00.ok"
            s.add("neg", neg)
            p = s.ocs("validate")
            self.assertEqual(p.returncode, 0, p.stdout)
        finally:
            s.close()


class LanguageGateBehaviour(unittest.TestCase):
    """#1400 slice 2 (MECH-02, MECH-20): the language gate fails for each missing piece of evidence and
    passes for a complete fixture. Every fixture runs the fake implementation's two engines."""

    def gate(self, s, runs, profile="language-core"):
        args = ["gate", "--profile", profile]
        for r in runs:
            args += ["--results", r]
        g = s.ocs(*args)
        return g.returncode, g.stdout

    def both(self, s, interp_behavior=None, interp_env=None, interp_extra=(), behavior="success", env=None):
        jit = s.run_engine("jit", "jit", behavior=behavior, extra_env=env)
        interp = s.run_engine("interp", "interp", behavior=interp_behavior or behavior, extra_env=dict(env or {}, **(interp_env or {})),
                              extra=interp_extra)
        return jit, interp

    def test_complete_fixture_passes(self):
        s = MiniSuite()
        try:
            s.add("one", base_case("one"))
            rc, out = self.gate(s, self.both(s))
            self.assertEqual(rc, 0, out)
            self.assertIn("Language gate language-core: PASSED", out)
        finally:
            s.close()

    def test_missing_mapping_fails(self):
        s = MiniSuite()
        try:
            s.contracts([contract("T.ONE"), contract("T.TWO")])
            s.add("one", base_case("one"))
            rc, out = self.gate(s, self.both(s))
            self.assertNotEqual(rc, 0)
            self.assertIn("missing mapping: 1 required aspects of language contracts have no evidence case (T.TWO [normal])", out)
        finally:
            s.close()

    def test_missing_engine_run_fails(self):
        s = MiniSuite()
        try:
            s.add("one", base_case("one"))
            jit, _ = self.both(s)
            rc, out = self.gate(s, [jit])
            self.assertNotEqual(rc, 0)
            self.assertIn("engine interp has no run", out)
        finally:
            s.close()

    def test_unsupported_evidence_fails(self):
        s = MiniSuite()
        try:
            s.add("one", base_case("one"))
            rc, out = self.gate(s, self.both(s, interp_behavior="unsupported"))
            self.assertNotEqual(rc, 0)
            self.assertIn("engine interp: 0/1 language cases PASS (1 UNSUPPORTED)", out)
        finally:
            s.close()

    def test_skipped_evidence_fails(self):
        s = MiniSuite()
        try:
            s.add("one", base_case("one"))
            s.add("two", base_case("two"))
            rc, out = self.gate(s, self.both(s, interp_extra=("--case", "L00.one")))
            self.assertNotEqual(rc, 0)
            self.assertIn("engine interp: 1/2 language cases PASS (1 NOT_RUN)", out)
            self.assertNotIn("engine jit:", out)
        finally:
            s.close()

    def test_wrong_expected_result_fails(self):
        s = MiniSuite()
        try:
            s.add("one", base_case("one", expect={"outcome": "success", "exit_status": 0, "stdout": {"text": "hellp\n"}}))
            rc, out = self.gate(s, self.both(s))
            self.assertNotEqual(rc, 0)
            self.assertIn("engine jit: 0/1 language cases PASS (1 FAIL)", out)
            self.assertIn("engine interp: 0/1 language cases PASS (1 FAIL)", out)
        finally:
            s.close()

    def test_runs_of_one_engine_by_family_merge(self):
        s = MiniSuite()
        try:
            s.add("one", base_case("one"))
            s.add("two", base_case("two"))
            a = s.run_engine("jit-a", "jit", extra=("--case", "L00.one"))
            b = s.run_engine("jit-b", "jit", extra=("--case", "L00.two"))
            interp = s.run_engine("interp", "interp")
            rc, out = self.gate(s, [a, b, interp])
            self.assertEqual(rc, 0, out)
            rc, out = self.gate(s, [b, interp])
            self.assertIn("engine jit: 1/2 language cases PASS (1 NOT_RUN)", out)
        finally:
            s.close()

    def test_runs_of_different_revisions_fail(self):
        s = MiniSuite()
        try:
            s.add("one", base_case("one"))
            rc, out = self.gate(s, self.both(s, interp_env={"OCS_FAKE_REVISION": "r2"}))
            self.assertNotEqual(rc, 0)
            self.assertIn("different implementation revisions", out)
        finally:
            s.close()

    def test_source_fingerprint_identifies_the_implementation(self):
        # Runners may restore adapter probes cached at different commits of the same sources (CI caches).
        s = MiniSuite()
        try:
            s.add("one", base_case("one"))
            env = {"OCS_FAKE_FINGERPRINT": "f1"}
            rc, out = self.gate(s, self.both(s, env=env, interp_env={"OCS_FAKE_REVISION": "r2"}))
            self.assertEqual(rc, 0, out)
            rc, out = self.gate(s, self.both(s, env=env, interp_env={"OCS_FAKE_FINGERPRINT": "f2"}))
            self.assertIn("different implementation revisions", out)
        finally:
            s.close()

    def test_cross_surface_case_is_not_evidence(self):
        s = MiniSuite()
        try:
            os.makedirs(os.path.join(s.root, "stdlib", "db"))
            open(os.path.join(s.root, "stdlib", "db", "sqlite.ok"), "w").write("module db/sqlite;\n")
            src = 'module app v1.0.0;\n\nimport "db/sqlite";\n\nmain() is int {\n    0;\n}\n'
            s.add("one", base_case("one"), files={"main.ok": src})
            rc, out = self.gate(s, self.both(s))
            self.assertNotEqual(rc, 0)
            self.assertIn("missing mapping: 1 required aspects", out)
            r = s.ocs("report", "--results", os.path.join(s.root, "reports", "jit"), "--out",
                      os.path.join(s.root, "reports", "lang"))
            self.assertEqual(r.returncode, 0, r.stdout)
            doc = json.load(open(os.path.join(s.root, "reports", "lang", "language-report.json")))
            self.assertIn("db/sqlite", doc["cross_surface_cases"]["L00.one"][0])
        finally:
            s.close()

    def test_negatives_need_line_and_control(self):
        s = MiniSuite()
        try:
            s.contracts([contract("T.ONE", invalid="required")])
            s.add("one", base_case("one"))
            neg = base_case("neg", mode="check", contracts=[{"contract": "T.ONE", "aspects": ["invalid"]}],
                            expect={"outcome": "reject", "rejection": {"stages": ["check"], "categories": ["semantic"]}})
            s.add("neg", neg)
            rc, out = self.gate(s, self.both(s, behavior="by-mode"))
            self.assertNotEqual(rc, 0)
            self.assertIn("oracle obligations incomplete: 1 language negatives without rejection.line, 1 without control_of", out)
            # The complete fixture: the negative names its line and its positive control.
            neg["expect"]["rejection"]["line"] = {"file": "main.ok", "line": 4}
            neg["control_of"] = "L00.one"
            s.add("neg", neg)
            jit, interp = self.both(s, behavior="by-mode", env={"OCS_FAKE_LINE": "4"})
            rc, out = self.gate(s, [jit, interp])
            self.assertEqual(rc, 0, out + open(os.path.join(interp, "summary.md")).read())
            # A rejection reported on another line is not the intended check.
            rc, out = self.gate(s, self.both(s, behavior="by-mode", env={"OCS_FAKE_LINE": "3"}))
            self.assertNotEqual(rc, 0)
            self.assertIn("engine jit: 1/2 language cases PASS (1 FAIL)", out)
        finally:
            s.close()

    def test_report_gives_a_verdict_per_contract_and_engine(self):
        s = MiniSuite()
        try:
            s.contracts([contract("T.ONE"), contract("T.TWO")])
            s.add("one", base_case("one"))
            jit, interp = self.both(s, interp_behavior="unsupported")
            out = os.path.join(s.root, "reports", "lang")
            r = s.ocs("report", "--results", jit, "--results", interp, "--out", out)
            self.assertEqual(r.returncode, 0, r.stdout)
            doc = json.load(open(os.path.join(out, "language-report.json")))
            rows = {row["contract"]: row for row in doc["contracts"]}
            self.assertEqual(rows["T.ONE"]["verdict"], {"interp": "unsupported", "jit": "passing"})
            self.assertEqual(rows["T.TWO"]["verdict"], {"interp": "missing-mapping", "jit": "missing-mapping"})
            self.assertEqual(rows["T.ONE"]["aspects"]["normal"]["engines"]["jit"]["cases"], {"L00.one": "passing"})
            self.assertIn("| jit |", open(os.path.join(out, "language-report.md")).read())
            # Without results every mapped case is "not-run", never passing.
            r = s.ocs("report", "--out", out)
            doc = json.load(open(os.path.join(out, "language-report.json")))
            self.assertEqual(doc["engines_reported"], [])
        finally:
            s.close()


class IncrementalCheck(unittest.TestCase):
    """#1400 slice 10: `ocs changed --base REF` fails when a changed core rule comes without its tests."""

    def setUp(self):
        self.s = MiniSuite()
        self.s.add("one", base_case("one"))
        self.git("init", "-q")
        self.git("add", "-A")
        self.git("-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "base")

    def tearDown(self):
        self.s.close()

    def git(self, *args):
        subprocess.run(["git", "-C", self.s.base] + list(args), check=True, stdout=subprocess.PIPE)

    def changed(self):
        p = self.s.ocs("changed", "--base", "HEAD")
        return p.returncode, p.stdout

    def test_unchanged_suite_passes(self):
        rc, out = self.changed()
        self.assertEqual(rc, 0, out)

    def test_new_rule_without_case_fails(self):
        self.s.contracts([contract("T.ONE"), contract("T.TWO")])
        rc, out = self.changed()
        self.assertNotEqual(rc, 0)
        self.assertIn("new contract T.TWO: required aspect normal has no evidence case", out)
        # Positive control: the rule with its case in the same change.
        self.s.add("two", base_case("two", contracts=[{"contract": "T.TWO", "aspects": ["normal"]}]))
        rc, out = self.changed()
        self.assertEqual(rc, 0, out)

    def test_new_negative_needs_line_and_control(self):
        self.s.contracts([contract("T.ONE", invalid="required")])
        neg = base_case("neg", mode="check", contracts=[{"contract": "T.ONE", "aspects": ["invalid"]}],
                        expect={"outcome": "reject", "rejection": {"stages": ["check"], "categories": ["semantic"]}})
        self.s.add("neg", neg)
        rc, out = self.changed()
        self.assertNotEqual(rc, 0)
        self.assertIn("language negative L00.neg has no rejection.line", out)
        self.assertIn("language negative L00.neg has no control_of", out)

    def test_unexplained_removal_fails(self):
        self.s.add("two", base_case("two"))
        self.git("add", "-A")
        self.git("-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "two")
        shutil.rmtree(os.path.join(self.s.root, "cases", LEVEL_DIR, "two"))
        rc, out = self.changed()
        self.assertNotEqual(rc, 0)
        self.assertIn("case L00.two was removed and nothing explains it", out)
        # Explained in a successor's notes, the removal passes.
        self.s.add("one", base_case("one", notes="L00.two was folded into this case"))
        rc, out = self.changed()
        self.assertEqual(rc, 0, out)


class LocationJudging(unittest.TestCase):
    """MECH-16: a rejection names the line its first diagnostic must point at."""

    def judge_with(self, location, line=4):
        d = tempfile.mkdtemp()
        try:
            open(os.path.join(d, "main.ok"), "w").write(SRC_OK)
            data = base_case("x", mode="check", expect={"outcome": "reject", "rejection": {
                "stages": ["check"], "categories": ["semantic"], "line": {"file": "main.ok", "line": line}}})
            model.validate_case_data(data, d)
            failure = {"stage": "check", "category": "semantic", "message": "x"}
            if location is not None:
                failure["location"] = location
            resp = {"protocol": "ocs-adapter/2", "mode": "check", "outcome": "rejected", "failure": failure}
            return judge(model.Case(d, data), Observation(response=resp, process_exit=1, work_dir="/w"))
        finally:
            shutil.rmtree(d)

    def test_matching_line_passes(self):
        self.assertEqual(self.judge_with({"file": "/w/main.ok", "line": 4})[0], "PASS")
        self.assertEqual(self.judge_with({"file": "main.ok", "line": 4})[0], "PASS")

    def test_file_level_diagnostic(self):
        # A diagnostic about the whole file (a module without main) names the file and line 0.
        self.assertEqual(self.judge_with({"file": "/w/main.ok", "line": 0}, line=0)[0], "PASS")
        self.assertEqual(self.judge_with({"file": "/w/main.ok", "line": 3}, line=0)[0], "FAIL")

    def test_other_line_fails(self):
        st, why = self.judge_with({"file": "/w/main.ok", "line": 3})
        self.assertEqual(st, "FAIL")
        self.assertIn("first diagnostic at main.ok line 3", why[0])

    def test_other_file_fails(self):
        st, _ = self.judge_with({"file": "/w/lib.ok", "line": 4})
        self.assertEqual(st, "FAIL")

    def test_missing_location_fails(self):
        st, why = self.judge_with(None)
        self.assertEqual(st, "FAIL")
        self.assertIn("no diagnostic location", why[0])

    def test_line_past_the_end_is_invalid(self):
        with self.assertRaises(model.CaseError):
            self.judge_with({"file": "main.ok", "line": 99}, line=99)

    def test_line_needs_one_stage(self):
        d = tempfile.mkdtemp()
        try:
            open(os.path.join(d, "main.ok"), "w").write(SRC_OK)
            data = base_case("x", mode="check", expect={"outcome": "reject", "rejection": {
                "stages": ["parse", "check"], "categories": ["semantic"], "justification": "j",
                "line": {"file": "main.ok", "line": 1}}})
            with self.assertRaises(model.CaseError):
                model.validate_case_data(data, d)
        finally:
            shutil.rmtree(d)


class ModelValidation(unittest.TestCase):
    def bad(self, **over):
        d = tempfile.mkdtemp()
        try:
            open(os.path.join(d, "main.ok"), "w").write(SRC_OK)
            data = base_case("x", **over)
            with self.assertRaises(model.CaseError):
                model.validate_case_data(data, d)
        finally:
            shutil.rmtree(d)

    def test_unknown_outcome(self):
        self.bad(expect={"outcome": "maybe"})

    def test_reject_at_runtime(self):
        self.bad(expect={"outcome": "reject", "rejection": {"stages": ["runtime"], "categories": ["runtime"]}})

    def test_multi_stage_needs_justification(self):
        self.bad(expect={"outcome": "reject", "rejection": {"stages": ["parse", "check"], "categories": ["syntax"]}})

    def test_success_needs_stdout(self):
        self.bad(expect={"outcome": "success", "exit_status": 0})

    def test_ignore_stdout_on_success(self):
        self.bad(expect={"outcome": "success", "exit_status": 0, "stdout": "ignore"})

    def test_missing_basis(self):
        self.bad(provenance={"origin": "x"})

    def test_bad_id(self):
        self.bad(id="L00.Bad Id")

    def test_unknown_category(self):
        self.bad(expect={"outcome": "failure", "failure": {"stages": ["runtime"], "categories": ["crash"]}})

    def test_error_type_requires_uncaught(self):
        self.bad(expect={"outcome": "failure", "failure": {"stages": ["runtime"], "categories": ["runtime"], "error_type": "X"}})

    def test_unresolved_needs_ledger(self):
        self.bad(status="unresolved")

    def test_response_validation(self):
        self.assertIsNotNone(validate_response({"protocol": "ocs-adapter/2", "mode": "run", "outcome": "completed"}, "run"))
        self.assertIsNotNone(validate_response({"protocol": "ocs-adapter/2", "mode": "run", "outcome": "rejected",
                                                "failure": {"stage": "runtime", "category": "syntax"}}, "run"))
        self.assertIsNone(validate_response({"protocol": "ocs-adapter/2", "mode": "run", "outcome": "completed",
                                             "exit_status": 0}, "run"))

    def test_judge_direct_signal_without_response(self):
        d = tempfile.mkdtemp()
        try:
            case = model.Case(d, base_case("x"))
            st, _ = judge(case, Observation(response=None, process_signal=9))
            self.assertEqual(st, "CRASH")
            st, _ = judge(case, Observation(response=None, response_error="nothing"))
            self.assertEqual(st, "HARNESS_ERROR")
        finally:
            shutil.rmtree(d)


if __name__ == "__main__":
    unittest.main(verbosity=2)
