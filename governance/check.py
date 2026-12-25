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


def code_only(text):
    """The text without whole-line comments, so a check for a forbidden command is not tripped by prose about it."""
    return "\n".join(l for l in text.splitlines() if not l.lstrip().startswith("#"))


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

# --- Staged split of the language packages and providers (#69) ----------
# Drafted outside .github/workflows/ on purpose: SPLIT_PUSH_TOKEN is set and covers only whisper-php and
# whisper-laravel, so a live entry for a repo that does not exist yet would turn Split red. The maintainer
# copies the file in once the repos exist (governance/README.md).
NEW_SPLITS = {  # prefix: repo
    "go": "sussurrante/whisper-go",
    "laravel-go": "sussurrante/whisper-laravel-go",
    "laravel-rust": "sussurrante/whisper-laravel-rust",
}
staged_path = GOV / "split-repos" / "split-packages.yml"
staged = load(staged_path)
check(not (ROOT / ".github" / "workflows" / "split-packages.yml").exists() or staged is None or
      (ROOT / ".github" / "workflows" / "split-packages.yml").read_text() == staged_path.read_text(),
      "split-packages.yml: the live copy must be identical to governance/split-repos/split-packages.yml")
if staged:
    text = staged_path.read_text()
    triggers = on_block(staged) or {}
    check("pull_request" not in triggers and "pull_request_target" not in triggers,
          "split-packages.yml: the secret must never be reachable from PR triggers")
    check((staged.get("permissions") or {}) == {"contents": "read"}, "split-packages.yml: permissions must be contents: read only")
    job = (staged.get("jobs") or {}).get("split") or {}
    cond = (job.get("if") or "").replace(" ", "")
    check("github.repository=='sussurrante/whisper'" in cond and "github.ref=='refs/heads/main'" in cond,
          "split-packages.yml: job must be guarded by repository and refs/heads/main")
    check("SPLIT_PUSH_TOKEN" in text and "ready" in text and "exit 1" in text,
          "split-packages.yml: needs the SPLIT_PUSH_TOKEN readiness guard that fails on an unreachable repo")
    check("--force" not in code_only(text) and "+refs" not in code_only(text) and "refs/tags" not in code_only(text),
          "split-packages.yml: no force push and no tag push (tags belong to the release checklist)")
    matrix = {m.get("prefix"): m.get("repo") for m in ((job.get("strategy") or {}).get("matrix") or {}).get("include", [])}
    check(matrix == NEW_SPLITS, f"split-packages.yml: matrix must be exactly {NEW_SPLITS}, found {matrix}")
    check("split-package.sh" in text, "split-packages.yml: must split through .github/scripts/split-package.sh (a plain subtree split would carry conformance-driver/ and the replace line)")
    check("git subtree split" not in code_only(text), "split-packages.yml: must not call git subtree split directly")
    for line in text.splitlines():
        m = re.search(r"uses:\s*(\S+)", line)
        if m and not m.group(1).startswith("./"):
            check(re.fullmatch(r"[\w.-]+/[\w./-]+@[0-9a-f]{40}|actions/checkout@v4", m.group(1)),
                  f"split-packages.yml: action not pinned: {m.group(1)}")

splitter = ROOT / ".github" / "scripts" / "split-package.sh"
if splitter.exists():
    t = code_only(splitter.read_text())
    check("--force" not in t and "git push" not in t, "split-package.sh: computes a commit, never pushes")
    check("conformance-driver" in t, "split-package.sh: the Go split must exclude go/conformance-driver/")
    check(not re.search(r"(rm|exclude).*resources", t), "split-package.sh: must not exclude go/resources/ (the pin file the maintainer commits there is part of the module)")
    check("GIT_COMMITTER_DATE" in t and "GIT_AUTHOR_DATE" in t, "split-package.sh: rewritten commits must keep the original dates (a pure function of history, or the push stops being a fast-forward)")
    check("laravel-go) drop_replace" in t, "split-package.sh: the laravel-go split must drop the replace ../go line (governance/test_split_package.py tests it)")
    check("laravel-rust) drop_rust_path" in t, "split-package.sh: the laravel-rust split must drop the path ../rust (governance/test_split_package.py tests it)")
else:
    failures.append(".github/scripts/split-package.sh: missing")

# The Close PRs guard and its copies cover every split repo, and the repo name gives the pointer's prefix.
if closer_doc:
    cond = (closer_doc.get("jobs", {}).get("close", {}).get("if") or "").replace(" ", "")
    for prefix, repo in NEW_SPLITS.items():
        check(f"github.repository=='{repo}'" in cond, f"close-prs.yml: job must be guarded to {repo}")
        check(repo == f"sussurrante/whisper-{prefix}", f"{repo}: the name must be whisper-{prefix}, or close-prs.yml points to the wrong directory")
        copy = ROOT / prefix / ".github" / "workflows" / "close-prs.yml"
        check(copy.exists() and copy.read_text() == closer.read_text(),
              f"{prefix}/.github/workflows/close-prs.yml must be an identical copy of the governance one")

# The Go split keeps its pin directory; the module path fixes the repo names.
go_mod = (ROOT / "go" / "go.mod").read_text() if (ROOT / "go" / "go.mod").exists() else ""
check("module github.com/sussurrante/whisper-go\n" in go_mod, "go/go.mod: module path must be github.com/sussurrante/whisper-go (the split repo's name)")
lg_mod = (ROOT / "laravel-go" / "go.mod").read_text() if (ROOT / "laravel-go" / "go.mod").exists() else ""
check("module github.com/sussurrante/whisper-laravel-go\n" in lg_mod, "laravel-go/go.mod: module path must be github.com/sussurrante/whisper-laravel-go")
check("replace github.com/sussurrante/whisper-go => ../go" in lg_mod, "laravel-go/go.mod: the replace line the split drops is gone or reworded: update split-package.sh and this check")
lr = (ROOT / "laravel-rust" / "Cargo.toml").read_text() if (ROOT / "laravel-rust" / "Cargo.toml").exists() else ""
check('path = "../rust"' in lr, "laravel-rust/Cargo.toml: the path dependency the split drops is gone or reworded: update split-package.sh and this check")

# The names and setup the maintainer needs are in the release page of the new packages.
pk = ROOT / "docs" / "release-packages.md"
if pk.exists():
    t = pk.read_text()
    for needle in ("sussurrante-whisper-sys", "sussurrante-whisper-core", "sussurrante-whisper", "sussurrante-whisper-laravel-rust",
                   "github.com/sussurrante/whisper-go", "github.com/sussurrante/whisper-laravel-go",
                   "Trusted Publishing", "build.rs", "2026-12-24", "SUSSURRANTE_WHISPER_MIRROR"):
        check(needle in t, f"docs/release-packages.md: must mention '{needle}'")
    check("Unverified" in t or "unverified" in t, "docs/release-packages.md: must mark what is unverified")
else:
    failures.append("docs/release-packages.md: missing")
rv = (ROOT / "docs" / "release-v1.md").read_text()
check("release-packages.md" in rv, "docs/release-v1.md: the ordered checklist must point at release-packages.md")

wiz = GOV / "split-packages-wizard.sh"
if wiz.exists():
    t = wiz.read_text()
    for repo in NEW_SPLITS.values():
        check(repo in t, f"split-packages-wizard.sh: must handle {repo}")
    check("composer.json" not in t, "split-packages-wizard.sh: composer.json is the PHP splits' marker, not Go's or Rust's")
    check("ENV_FILE=/dev/null" in t, "split-packages-wizard.sh: the token must never go to a file")
    check("go.mod" in t and "conformance-driver" in t, "split-packages-wizard.sh: must check the Go split's content (go.mod present, conformance-driver/ absent)")
else:
    failures.append("governance/split-packages-wizard.sh: missing")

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

crates_path = ROOT / ".github" / "workflows" / "release-crates.yml"
crates = load(crates_path)
if crates:
    text = code_only(crates_path.read_text())
    jobs = crates.get("jobs") or {}
    check(list(on_block(crates) or {}) == ["workflow_dispatch"], "release-crates.yml: must only be started by hand")
    check((crates.get("permissions") or {}) == {"contents": "read"}, "release-crates.yml: top-level permissions must be contents: read only")
    oidc = [n for n, j in jobs.items() if "id-token" in (j.get("permissions") or {})]
    check(oidc == ["publish"], f"release-crates.yml: only `publish` may have id-token, found {oidc}")
    job = jobs.get("publish", {})
    check(job.get("environment") == "release", "release-crates.yml: publish must use the `release` environment (required reviewer)")
    check("refs/heads/main" in (job.get("if") or ""), "release-crates.yml: publish must run from main only")
    check("verify" in str(job.get("needs")), "release-crates.yml: publish needs the dry run")
    check("secrets." not in text, "release-crates.yml: must use no secret (Trusted Publishing)")
    for line in text.splitlines():
        m = re.search(r"uses:\s*(\S+)", line)
        if m:
            check(re.search(r"@[0-9a-f]{40}$", m.group(1)) is not None,
                  f"release-crates.yml: action not pinned by commit SHA: {m.group(1)}")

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
