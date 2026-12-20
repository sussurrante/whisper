#!/usr/bin/env python3
"""Compare the Transcripts two runs of the same reference driver wrote (JSONL, `--out`).
Used to see whether the same binary gives the same bytes on glibc 2.28 (almalinux:8) and on the
runner's newer glibc (#38). Prints every case whose Transcript differs; exits 1 if any."""
import json
import sys


def load(path):
    out = {}
    for line in open(path):
        line = line.strip()
        if not line:
            continue
        v = json.loads(line)
        env = v.get("envelope")
        if env and env.get("ok"):
            out[v["case"]] = env["result"]
    return out


a, b = load(sys.argv[1]), load(sys.argv[2])
both = sorted(set(a) & set(b))
print(f"{len(both)} cases ran in both runs")
bad = 0
for case in both:
    if a[case] == b[case]:
        continue
    bad += 1
    keys = [k for k in a[case] if a[case][k] != b[case].get(k)]
    detail = {k: (a[case][k], b[case][k]) for k in keys if k != "segments"}
    print(f"DIFFERS {case}: {keys} {detail}")
print(f"{bad} of {len(both)} Transcripts differ")
sys.exit(1 if bad else 0)
