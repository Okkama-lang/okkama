"""Normative references (`spec_refs`): resolution, anchors and the order of authority.

#1400, owner ruling DEC-01 (2026-12-12): owner rulings come first (the issue text, `docs/map/decisions.md`, the
discrepancy ledger), then `docs/agents/language.md`, then the Bible appendices, then the Bible chapters. The
compiler is evidence, never an oracle, and `docs/OkkamaBook.md` is narrative only.

A reference is one of:

* `#NNNN` -- an issue of the Okkama repository that records an owner ruling;
* `path` or `path#anchor` -- a file of the repository (`docs/...`, `std/...`, `conformance/...`) or of the
  suite (`contracts/...`). An anchor of a Markdown file names one of its headings: the heading's leading
  section number (`3.4`, `16.3`, `A.1`, `D-016`) or its GitHub slug (`exhaustiveness`);
* `okkama-docs:path` -- a document of the sibling documents repository (`../okkama-docs`), checked when that
  checkout is present and not an authority of the language;
* anything else -- free text naming an external standard (`RFC 8259`), allowed outside the language scope only.

A language-scope contract cites authorities only, each Markdown one with an anchor. A case that gives evidence
for a language-scope contract cites only references that resolve, at least one of them an authority.
"""

import os
import re

ISSUE_RE = re.compile(r"^#[0-9]+$")
PATH_SUFFIXES = (".md", ".ok", ".ebnf", ".json", ".py", ".t", ".toml", ".txt", ".rs")

# Repository paths (relative to the repository root) that state the language (DEC-01).
AUTHORITY_FILES = (
    "docs/map/decisions.md",
    "conformance/contracts/DISCREPANCY-LEDGER.md",
    "docs/agents/language.md",
)
AUTHORITY_DIRS = ("docs/OkkamaBible/chapters/en/",)

_HEADING_RE = re.compile(r"^(#{1,6})\s+(.*?)\s*#*\s*$")
_anchor_cache = {}


def github_slug(text):
    text = text.strip().lower()
    text = re.sub(r"[`*_~\[\]()]", "", text)
    text = re.sub(r"[^\w\- ]", "", text, flags=re.UNICODE)
    return text.replace(" ", "-")


def heading_anchors(path):
    """Every anchor a Markdown file offers: section numbers and slugs of its headings, lower-cased."""
    path = os.path.realpath(path)
    if path in _anchor_cache:
        return _anchor_cache[path]
    keys = set()
    fence = False
    with open(path, encoding="utf-8") as fh:
        for line in fh:
            if line.startswith("```") or line.startswith("~~~"):
                fence = not fence
                continue
            if fence:
                continue
            m = _HEADING_RE.match(line.rstrip("\n"))
            if not m:
                continue
            text = m.group(2)
            first = text.split()[0].rstrip(".").lower() if text.split() else ""
            if first and (re.match(r"^([0-9]+|[a-z])(\.[0-9]+)*$", first) or re.match(r"^[a-z]+-[0-9]+$", first)):
                keys.add(first)
            keys.add(github_slug(text))
    _anchor_cache[path] = keys
    return keys


DOCS_PREFIX = "okkama-docs:"


def looks_like_path(ref):
    head = ref.split("#", 1)[0]
    if ref.startswith(DOCS_PREFIX) or any(ch.isspace() for ch in head):
        return False
    return "/" in head or head.endswith(PATH_SUFFIXES)


class Ref(object):
    """A resolved reference: kind is 'issue', 'path' or 'text'; error is None when it resolves."""

    def __init__(self, raw, kind, repo_path=None, anchor=None, error=None):
        self.raw = raw
        self.kind = kind
        self.repo_path = repo_path
        self.anchor = anchor
        self.error = error

    @property
    def authority(self):
        if self.kind == "issue":
            return True
        if self.kind != "path" or self.error:
            return False
        return self.repo_path in AUTHORITY_FILES or self.repo_path.startswith(AUTHORITY_DIRS)


def resolve(ref, suite_root):
    if not isinstance(ref, str) or not ref.strip():
        return Ref(ref, "text", error="empty reference")
    if ISSUE_RE.match(ref):
        return Ref(ref, "issue")
    if ref.startswith(DOCS_PREFIX):
        docs = os.environ.get("OCS_DOCS_ROOT") or os.path.join(
            os.path.dirname(os.path.dirname(os.path.abspath(suite_root))), "okkama-docs")
        head = ref[len(DOCS_PREFIX):].split("#", 1)[0]
        if os.path.isdir(docs) and not os.path.exists(os.path.join(docs, head)):
            return Ref(ref, "external", error="unknown okkama-docs path %s" % head)
        return Ref(ref, "external")
    if not looks_like_path(ref):
        return Ref(ref, "text")
    repo_root = os.path.dirname(os.path.abspath(suite_root))
    head, _, anchor = ref.partition("#")
    found = None
    for base in (repo_root, suite_root):
        candidate = os.path.normpath(os.path.join(base, head))
        if os.path.exists(candidate) and os.path.realpath(candidate).startswith(os.path.realpath(repo_root)):
            found = candidate
            break
    if found is None:
        return Ref(ref, "path", error="unknown reference path %s" % head)
    repo_path = os.path.relpath(os.path.realpath(found), os.path.realpath(repo_root)).replace(os.sep, "/")
    if anchor:
        if not found.endswith(".md"):
            return Ref(ref, "path", repo_path, anchor, "anchor %r on a file that is not Markdown" % anchor)
        if anchor.lower() not in heading_anchors(found):
            return Ref(ref, "path", repo_path, anchor, "unknown anchor #%s in %s" % (anchor, head))
    return Ref(ref, "path", repo_path, anchor or None)


def check_language_contract_refs(refs, suite_root):
    """Problems with the references of a language-scope contract (each an authority, anchored)."""
    problems = []
    if not refs:
        return ["cites no reference"]
    for raw in refs:
        r = resolve(raw, suite_root)
        if r.error:
            problems.append("stale or unknown reference %r: %s" % (raw, r.error))
        elif not r.authority:
            problems.append("reference %r is not a language authority (DEC-01: owner rulings, "
                            "docs/agents/language.md, the Bible)" % raw)
        elif r.kind == "path" and r.repo_path.endswith(".md") and not r.anchor:
            problems.append("reference %r needs an anchor (a section number or heading)" % raw)
    return problems


def check_language_case_refs(refs, suite_root):
    """Problems with the references of a case that is evidence for a language-scope contract."""
    problems = []
    resolved = [resolve(raw, suite_root) for raw in refs]
    for r in resolved:
        if r.error:
            problems.append("stale or unknown reference %r: %s" % (r.raw, r.error))
        elif r.kind == "text":
            problems.append("reference %r is neither a path nor an issue" % r.raw)
    if not any(r.authority and not r.error for r in resolved):
        problems.append("cites no language authority (DEC-01)")
    return problems


def stale_refs(refs, suite_root):
    """Path-like or okkama-docs references that do not resolve (outside the language scope)."""
    return [raw for raw in refs if (looks_like_path(raw) or raw.startswith(DOCS_PREFIX))
            and resolve(raw, suite_root).error]
