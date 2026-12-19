#!/usr/bin/env python3
"""Checks the governance drafts (#50). Run from anywhere: python3 -I governance/check.py

Needs PyYAML. Exits non-zero on the first failing group and prints every failure.
"""
import pathlib
import sys

import yaml

ROOT = pathlib.Path(__file__).resolve().parent.parent
GOV = ROOT / "governance"
DOT = GOV / "dot-github"
failures = []


def check(cond, msg):
    if not cond:
        failures.append(msg)


def load(path):
    try:
        return yaml.safe_load(path.read_text())
    except Exception as e:  # missing or invalid
        failures.append(f"{path.relative_to(ROOT)}: cannot load: {e}")
        return None


def on_block(doc):
    # PyYAML reads the bare key `on` as boolean True.
    return doc.get("on", doc.get(True)) if doc else None


# --- Issue forms ---------------------------------------------------------
cfg = load(DOT / "ISSUE_TEMPLATE" / "config.yml")
if cfg:
    check(cfg.get("blank_issues_enabled") is False, "config.yml: blank_issues_enabled must be false")

bug = load(DOT / "ISSUE_TEMPLATE" / "bug_report.yml")
if bug:
    fields = {b.get("id"): b for b in bug.get("body", []) if b.get("type") != "markdown"}
    for needed in ("doctor", "target", "package_versions"):
        f = fields.get(needed)
        check(f is not None, f"bug_report.yml: missing field id '{needed}'")
        if f:
            check((f.get("validations") or {}).get("required") is True,
                  f"bug_report.yml: field '{needed}' must be required")
    check(bug.get("name") and bug.get("description"), "bug_report.yml: needs name and description")

# --- Code of conduct -----------------------------------------------------
coc = DOT / "CODE_OF_CONDUCT.md"
if coc.exists():
    t = coc.read_text()
    check("Contributor Covenant 3.0 Code of Conduct" in t, "CODE_OF_CONDUCT.md: not the Covenant 3.0 text")
    check(not t.startswith("+++"), "CODE_OF_CONDUCT.md: Hugo front matter left in")
    check("TODO(maintainer)" in t, "CODE_OF_CONDUCT.md: contact placeholder marker missing")
    check("[NOTE:" not in t, "CODE_OF_CONDUCT.md: upstream [NOTE: ...] placeholder left in")
else:
    failures.append("CODE_OF_CONDUCT.md: missing")

# --- SECURITY.md and PR template ----------------------------------------
sec = DOT / "SECURITY.md"
if sec.exists():
    t = sec.read_text()
    check("best effort" not in t.lower(), "SECURITY.md: 'best effort' is on CONTEXT.md's Avoid list")
    for word in ("7 days", "GHSA", "RustSec", "security/advisories/new"):
        check(word in t, f"SECURITY.md: must mention '{word}'")
else:
    failures.append("SECURITY.md: missing")

pr = DOT / "PULL_REQUEST_TEMPLATE.md"
if pr.exists():
    check("AI" in pr.read_text(), "PULL_REQUEST_TEMPLATE.md: AI-disclosure question missing")
else:
    failures.append("PULL_REQUEST_TEMPLATE.md: missing")

# --- Workflows -----------------------------------------------------------
split = load(ROOT / ".github" / "workflows" / "split.yml")
if split:
    text = (ROOT / ".github" / "workflows" / "split.yml").read_text()
    check("SPLIT_PUSH_TOKEN" in text, "split.yml: must reference SPLIT_PUSH_TOKEN")
    check("ready" in text, "split.yml: needs the readiness guard")
    cond = (split.get("jobs", {}).get("split", {}).get("if") or "").replace(" ", "")
    check("github.repository=='sussurrante/whisper'" in cond and "github.ref=='refs/heads/main'" in cond,
          "split.yml: job must be guarded by repository and refs/heads/main")
    check("exit 1" in text, "split.yml: a set token with an unreachable repo must fail, not skip")
    triggers = on_block(split) or {}
    check("pull_request" not in triggers and "pull_request_target" not in triggers,
          "split.yml: the secret must never be reachable from PR triggers")

closer = GOV / "split-repos" / ".github" / "workflows" / "close-prs.yml"
closer_doc = load(closer)
if closer_doc:
    check("pull_request_target" in (on_block(closer_doc) or {}), "close-prs.yml: must use pull_request_target")
    check("actions/checkout" not in closer.read_text(), "close-prs.yml: must never check out PR code")
    cond = (closer_doc.get("jobs", {}).get("close", {}).get("if") or "").replace(" ", "")
    for repo in ("sussurrante/whisper-php", "sussurrante/whisper-laravel"):
        check(f"github.repository=='{repo}'" in cond, f"close-prs.yml: job must be guarded to {repo}")
    check('prefix=""' not in closer.read_text(), "close-prs.yml: no empty-prefix fallback")
    for pkg in ("php", "laravel"):
        copy = ROOT / pkg / ".github" / "workflows" / "close-prs.yml"
        check(copy.exists() and copy.read_text() == closer.read_text(),
              f"{pkg}/.github/workflows/close-prs.yml must be an identical copy of the governance one")

# --- Dependabot ----------------------------------------------------------
dep = load(ROOT / ".github" / "dependabot.yml")
if dep:
    ups = dep.get("updates", [])
    check(ups, "dependabot.yml: no updates")
    for u in ups:
        eco = u.get("package-ecosystem")
        check(u.get("schedule", {}).get("interval") == "monthly", f"dependabot.yml: {eco} not monthly")
        check(u.get("groups"), f"dependabot.yml: {eco} not grouped")
        known = {"php", "laravel", "core", "docs", "repo", "release", "bench", "spec"}
        for lab in u.get("labels", []):
            check(lab in known, f"dependabot.yml: label '{lab}' does not exist in the repo")
    cargo = [u for u in ups if u.get("package-ecosystem") == "cargo"]
    check(cargo, "dependabot.yml: no cargo entry")
    for u in cargo:
        ex = set()
        for g in (u.get("groups") or {}).values():
            ex |= set(g.get("exclude-patterns", []))
        for crate in ("symphonia*", "rubato"):
            check(crate in ex, f"dependabot.yml: cargo groups must exclude output-path crate '{crate}'")

if failures:
    print("FAIL")
    for f in failures:
        print(" -", f)
    sys.exit(1)
print("ok")
