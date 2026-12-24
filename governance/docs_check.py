#!/usr/bin/env python3
"""Checks the user and contributor docs (#49). Run from anywhere: python3 -I governance/docs_check.py

Standard library only. Exits non-zero and prints every failure. What it checks:
- a package README (php/, laravel/) has no relative link: they break in the split repos and on Packagist;
- an absolute link into this repository points at a path that exists;
- a relative link in the root README, CONTRIBUTING.md and docs/*.md resolves;
- no comparison wording the project cannot back (#22 Q12) and no cross-language identity claim;
- a mention of Package overhead links bench/README.md, where its published figure will be;
- the per-model RSS and KV-cache tables in docs/operations.md equal docs/measurements/37's (the figures are quoted, never retyped);
- every `docs/upstream-drafts/...` path a row of docs/upstream.md names exists, no row still says a draft is to be written, and every draft file is listed in docs/upstream-drafts/README.md (#68).
"""
import pathlib
import re
import sys

REPO_URL = "https://github.com/sussurrante/whisper/"
LINK = re.compile(r"(?<!\!)\[[^\]]*\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)|!\[[^\]]*\]\(([^)\s]+)\)")
PACKAGE_READMES = ("php/README.md", "laravel/README.md", "rust/README.md", "go/README.md", "laravel-go/README.md", "laravel-rust/README.md")
BANNED = ("faster than", "quicker than", "outperform", "blazing", "byte-for-byte identical", "bit-identical", "byte-identical across", "identical across languages", "identical across targets", "identical on every")


def links(text):
    text = re.sub(r"```.*?```", "", text, flags=re.S)
    text = re.sub(r"`[^`\n]*`", "", text)
    for m in LINK.finditer(text):
        yield m.group(1) or m.group(2)


def is_external(url):
    return re.match(r"^[a-z][a-z0-9+.-]*:", url) is not None or url.startswith("#")


def table(text, header_word):
    """The first Markdown table whose header row contains header_word: {first cell: {column: cell}}."""
    lines = text.splitlines()
    for i, line in enumerate(lines):
        if line.startswith("|") and header_word in line:
            head = [c.strip() for c in line.strip().strip("|").split("|")]
            rows = {}
            for row in lines[i + 2:]:
                if not row.startswith("|"):
                    break
                cells = [c.strip() for c in row.strip().strip("|").split("|")]
                rows[cells[0]] = dict(zip(head, cells))
            return rows
    return {}


def check_docs(root):
    root = pathlib.Path(root)
    failures = []

    def read(rel):
        p = root / rel
        return p.read_text() if p.exists() else None

    user_docs = ["README.md", "CONTRIBUTING.md", *PACKAGE_READMES]
    user_docs += sorted(str(p.relative_to(root)) for p in (root / "docs").glob("*.md"))

    for rel in user_docs:
        text = read(rel)
        if text is None:
            continue
        here = (root / rel).parent
        for url in links(text):
            if rel in PACKAGE_READMES and not is_external(url):
                failures.append(f"{rel}: relative link {url} (use an absolute GitHub URL: the split repos and Packagist do not carry the monorepo)")
                continue
            if url.startswith(REPO_URL):
                m = re.match(r"^(?:blob|tree)/[^/]+/([^#?]*)", url[len(REPO_URL):])
                if m and m.group(1) and not (root / m.group(1)).exists():
                    failures.append(f"{rel}: link {url} points at a path that does not exist ({m.group(1)})")
            elif not is_external(url):
                target = url.split("#")[0].split("?")[0]
                if target and not (here / target).exists():
                    failures.append(f"{rel}: relative link {url} does not resolve")
        low = text.lower()
        for phrase in BANNED:
            if phrase in low:
                failures.append(f"{rel}: '{phrase}' is a claim the project does not measure (#22 Q12, ADR 0005)")
        if "Package overhead" in text and "bench/README.md" not in text:
            failures.append(f"{rel}: mentions Package overhead without linking bench/README.md (its published figure is pending there)")

    ops, measured = read("docs/operations.md"), read("docs/measurements/37/README.md")
    ref_rss = {}
    if ops is not None and measured is not None:
        for word in ("RSS after first call", "self at load"):
            ref, quoted = table(measured, word), table(ops, word)
            if not ref:
                failures.append(f"docs/measurements/37/README.md: no table with a header containing '{word}' (renamed? the docs check finds tables by it)")
            if not quoted:
                failures.append(f"docs/operations.md: no table with a header containing '{word}' (renamed? the docs check finds tables by it)")
            if word == "RSS after first call":
                ref_rss = ref
            for model, cells in quoted.items():
                if model not in ref:
                    failures.append(f"docs/operations.md: model {model} is quoted but docs/measurements/37 has no figure for it")
                    continue
                for col, value in cells.items():
                    if col in ref[model] and value != ref[model][col]:
                        failures.append(f"docs/operations.md: {model} {col} is {value}, docs/measurements/37 says {ref[model][col]}")
    # The upstream gap register points at drafts that exist; the drafts index lists every draft.
    register = read("docs/upstream.md")
    if register is not None:
        if "draft to be written" in register:
            failures.append("docs/upstream.md: still says 'draft to be written' (write the draft and point its row at it)")
        for path in sorted(set(re.findall(r"`(docs/upstream-drafts/[^`\s]+\.md)`", register))):
            if not (root / path).exists():
                failures.append(f"docs/upstream.md: draft {path} does not exist")
    index = read("docs/upstream-drafts/README.md")
    drafts_dir = root / "docs" / "upstream-drafts"
    if drafts_dir.is_dir():
        for draft in sorted(drafts_dir.glob("*.md")):
            if draft.name != "README.md" and (index is None or f"]({draft.name})" not in index):
                failures.append(f"docs/upstream-drafts/README.md: does not list {draft.name}")
    # The Laravel README's list of measured resident sizes: `model` N MiB.
    lara = read("laravel/README.md")
    if lara is not None and ref_rss:
        col = next((c for c in next(iter(ref_rss.values())) if c.startswith("RSS after first call")), None)
        for line in lara.splitlines():
            if line.startswith("- **Memory**"):
                for model, value, unit in re.findall(r"`([a-z0-9.-]+)` (\d+) (MiB|MB)\b", line):
                    if unit != "MiB":
                        failures.append(f"laravel/README.md: {model} {value} {unit}: resident sizes are MiB")
                    elif model not in ref_rss or ref_rss[model].get(col) != value:
                        failures.append(f"laravel/README.md: {model} {value} MiB, docs/measurements/37 says {ref_rss.get(model, {}).get(col)}")
    return failures


if __name__ == "__main__":
    found = check_docs(pathlib.Path(__file__).resolve().parent.parent)
    for f in found:
        print("FAIL:", f)
    sys.exit(1 if found else 0)
