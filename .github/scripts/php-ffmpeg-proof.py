#!/usr/bin/env python3
"""Proves what the ffmpeg half of the PHP matrix is: with ffmpeg present the cases that require
`external_decoder` ran (an envelope, not a skip); with it absent every one is an `environment`
skip and none ran. A leg that is green for the wrong reason (ffmpeg hiding on PATH, or the driver
skipping everything) fails here.

usage: php-ffmpeg-proof.py present|absent <cases dir> <driver jsonl>...
"""
import json
import pathlib
import sys

mode, cases_dir, *files = sys.argv[1:]
assert mode in ("present", "absent"), mode
needs = sorted(
    c["id"]
    for c in (json.loads(p.read_text()) for p in pathlib.Path(cases_dir).rglob("*.json"))
    if isinstance(c, dict) and "external_decoder" in c.get("requires", [])
)
if not needs:
    sys.exit("no case requires external_decoder: the proof has nothing to prove")
bad = []
for f in files:
    lines = {}
    for raw in pathlib.Path(f).read_text().splitlines():
        row = json.loads(raw)
        lines[row["case"]] = row
    ran = skipped = 0
    for case in needs:
        row = lines.get(case)
        if row is None:
            bad.append(f"{f}: no line for {case}")
        elif "skipped" in row:
            skipped += 1
            if mode == "present" or row["skipped"] != "environment":
                bad.append(f"{f}: {case} skipped ({row['skipped']}) with ffmpeg {mode}")
        else:
            ran += 1
            if mode == "absent":
                bad.append(f"{f}: {case} ran with ffmpeg absent")
    print(f"{f}: {len(needs)} external_decoder cases, {ran} ran, {skipped} skipped (environment); ffmpeg {mode}")
if bad:
    sys.exit("\n".join(bad))
