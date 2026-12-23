#!/usr/bin/env python3
"""Checks the governance drafts (#50). Run from anywhere: python3 -I governance/check.py

Needs PyYAML. Exits non-zero on the first failing group and prints every failure.
"""
import pathlib
import re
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
    check("TODO(maintainer)" not in t, "CODE_OF_CONDUCT.md: contact placeholder still there")
    check(re.search(r"\*\*[\w.+-]+@[\w-]+(\.[\w-]+)+\*\*", t) is not None, "CODE_OF_CONDUCT.md: no bold contact address")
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

# --- Release workflow and tag ruleset (#40) ------------------------------
import json
import re

rel_path = ROOT / ".github" / "workflows" / "release.yml"
rel = load(rel_path)
if rel:
    text = rel_path.read_text()
    triggers = on_block(rel) or {}
    check("workflow_dispatch" in triggers, "release.yml: needs workflow_dispatch for dry runs")
    check("core-v*" in (triggers.get("push") or {}).get("tags", []), "release.yml: must trigger on pushed core-v* tags")
    check("pull_request" not in triggers and "pull_request_target" not in triggers,
          "release.yml: must not run from pull requests")
    check((rel.get("permissions") or {}) == {"contents": "read"}, "release.yml: top-level permissions must be contents: read only")
    jobs = rel.get("jobs", {})
    writers = [n for n, j in jobs.items() if (j.get("permissions") or {}).get("contents") == "write"]
    check(writers == ["publish"], f"release.yml: only `publish` may have contents: write, found {writers}")
    oidc = [n for n, j in jobs.items() if "id-token" in (j.get("permissions") or {})]
    check(oidc == ["attest"], f"release.yml: only `attest` may have id-token, found {oidc}")
    cond = (jobs.get("publish", {}).get("if") or "").replace(" ", "")
    check("github.event_name=='push'" in cond and "startsWith(github.ref,'refs/tags/core-v')" in cond
          and "dry_run=='false'" in cond,
          "release.yml: publish must run only for a pushed core-v* tag that is not a dry run")
    check(jobs.get("publish", {}).get("environment") == "release",
          "release.yml: publish must use the `release` environment (required reviewer)")
    check("--source-digest" in text, "release.yml: gh attestation verify must pin --source-digest")
    check("needs.plan.outputs.attest" in str(jobs.get("attest", {}).get("if")),
          "release.yml: attest must be opt-in for a dry run (plan's attest output)")
    check("DRY_RUN=1" in (jobs.get("rehearsal", {}).get("steps", [{}])[-1].get("run") or ""),
          "release.yml: the rehearsal must run publish-release.sh with DRY_RUN=1")
    check((jobs.get("rehearsal", {}).get("permissions") or {}) == {"contents": "read"},
          "release.yml: the rehearsal must not be able to write")
    for line in text.splitlines():
        m = re.search(r"uses:\s*(\S+)", line)
        if m and not m.group(1).startswith("./"):
            check(re.fullmatch(r"[\w.-]+/[\w./-]+@[0-9a-f]{40}", m.group(1)),
                  f"release.yml: action not pinned by commit SHA: {m.group(1)}")
    for banned in ("git tag", "git push", "gh release", "npm publish", "cargo publish"):
        check(banned not in text, f"release.yml: must not contain '{banned}' (publishing lives in publish-release.sh)")
    needs_order = ["build", "conformance", "seal", "sealed-verify", "pin", "attest", "verify-attestations"]
    for before, after in zip(needs_order, needs_order[1:]):
        check(before in str(jobs.get(after, {}).get("needs")) or after == "pin",
              f"release.yml: {after} must come after {before}")
    check("conformance" in str(jobs.get("pin", {}).get("needs")), "release.yml: the pin file needs conformance first")
    check("conformance" in str(jobs.get("seal", {}).get("needs")), "release.yml: sealing needs conformance first")
    check("pin" in str(jobs.get("attest", {}).get("needs")), "release.yml: attest needs the pin job")
    check("verify-attestations" in str(jobs.get("publish", {}).get("needs")), "release.yml: publish needs the attestations verified")

pub = ROOT / ".github" / "scripts" / "publish-release.sh"
check(pub.exists() and "DRY_RUN" in pub.read_text(), "publish-release.sh: missing or without a DRY_RUN mode")

ruleset = GOV / "rulesets" / "release-tags.json"
if ruleset.exists():
    rs = json.loads(ruleset.read_text())
    check(rs.get("target") == "tag", "release-tags.json: target must be tag")
    inc = set(rs.get("conditions", {}).get("ref_name", {}).get("include", []))
    for ref in ("refs/tags/core-v*", "refs/tags/php-v*", "refs/tags/laravel-v*", "refs/tags/go/v*"):
        check(ref in inc, f"release-tags.json: must restrict {ref}")
    kinds = {r.get("type") for r in rs.get("rules", [])}
    for kind in ("creation", "update", "deletion"):
        check(kind in kinds, f"release-tags.json: needs the {kind} rule")
    check(rs.get("bypass_actors"), "release-tags.json: the maintainer needs a bypass, or no one can tag")
else:
    failures.append("governance/rulesets/release-tags.json: missing")

# --- PHP SDK matrix workflow (#45) ---------------------------------------
php_path = ROOT / ".github" / "workflows" / "php.yml"
phpwf = load(php_path)
if phpwf:
    check((phpwf.get("permissions") or {}) == {"contents": "read"}, "php.yml: top-level permissions must be contents: read only")
    check("pull_request_target" not in (on_block(phpwf) or {}), "php.yml: must not use pull_request_target")
    for line in php_path.read_text().splitlines():
        m = re.search(r"uses:\s*(\S+)", line)
        if m and not m.group(1).startswith("./"):
            check(re.fullmatch(r"[\w.-]+/[\w./-]+@[0-9a-f]{40}", m.group(1)),
                  f"php.yml: action not pinned by commit SHA: {m.group(1)}")
    matrix = ((phpwf.get("jobs") or {}).get("php") or {}).get("strategy", {}).get("matrix", {})
    check(matrix.get("php") == ["8.3", "8.4", "8.5", "8.6"], "php.yml: the x86-64 matrix must be PHP 8.3 to 8.6")
    check(matrix.get("ffmpeg") == ["present", "absent"], "php.yml: the x86-64 matrix must run with ffmpeg present and absent")
else:
    failures.append(".github/workflows/php.yml: missing")

# --- Laravel provider workflow (#46) -------------------------------------
lv_path = ROOT / ".github" / "workflows" / "laravel.yml"
lvwf = load(lv_path)
if lvwf:
    check((lvwf.get("permissions") or {}) == {"contents": "read"}, "laravel.yml: top-level permissions must be contents: read only")
    check("pull_request_target" not in (on_block(lvwf) or {}), "laravel.yml: must not use pull_request_target")
    for line in lv_path.read_text().splitlines():
        m = re.search(r"uses:\s*(\S+)", line)
        if m and not m.group(1).startswith("./"):
            check(re.fullmatch(r"[\w.-]+/[\w./-]+@[0-9a-f]{40}", m.group(1)),
                  f"laravel.yml: action not pinned by commit SHA: {m.group(1)}")
    legs = [(m.get("php"), m.get("deps")) for m in (((lvwf.get("jobs") or {}).get("package") or {}).get("strategy", {}).get("matrix", {}).get("include") or [])]
    for want in (("8.3", "lowest"), ("8.3", "lowest-13"), ("8.3", "latest"), ("8.6", "latest")):
        check(want in legs, f"laravel.yml: the package matrix lost its leg php {want[0]} / {want[1]} (lowest-13 tests the illuminate ^13.15 floor)")
else:
    failures.append(".github/workflows/laravel.yml: missing")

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
