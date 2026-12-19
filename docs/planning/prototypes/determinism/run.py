#!/usr/bin/env python3
"""Runs whisper-cli over a matrix and stores one normalised record per run.

Usage: run.py <stage> [--jobs N]
Records land in results/<stage>/<run-id>.json. Existing records are skipped.
"""
import argparse, itertools, json, os, re, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent
MODELS = ["tiny", "tiny-q5_1", "base", "base-q5_1"]
FIXTURES = sorted(p.stem for p in (ROOT / "fixtures").glob("*.wav"))
MODES = {
    "strict": ["-bs", "1", "-nf"],          # greedy, T=0, no temperature fallback
    "fallback": ["-bs", "1"],               # greedy, T=0, fallback +0.2 up to 1.0
    "beam": [],                             # whisper-cli default: beam 5, fallback on
}
# build name -> (bin dir, extra args)
BUILDS = {
    "native": ("build-native/bin", []),
    "native-nofa": ("build-native/bin", ["-nfa"]),
    "rel-alderlake": ("variants/alderlake", []),
    "rel-haswell": ("variants/haswell", []),
    "rel-sandybridge": ("variants/sandybridge", []),
    "rel-sse42": ("variants/sse42", []),
    "rel-noomp": ("variants/noomp-alderlake", []),
}
# CI override: WD_BUILDS='{"mac-cpu": ["build-cpu/bin", []], ...}'
if os.environ.get("WD_BUILDS"):
    BUILDS = {k: tuple(v) for k, v in json.loads(os.environ["WD_BUILDS"]).items()}


def stages():
    m, f = MODELS, FIXTURES
    return {
        # repeated runs of one config: is a single build+thread count reproducible?
        "repeat": [dict(build="native", threads=4, mode=md, model=mo, fixture=fx, rep=r)
                   for md in ("strict", "fallback") for mo in m for fx in f for r in range(3)],
        "threads": [dict(build="native", threads=t, mode=md, model=mo, fixture=fx, rep=0)
                    for t in (1, 2, 8, 16) for md in ("strict", "fallback") for mo in m for fx in f],
        "builds": [dict(build=b, threads=4, mode=md, model=mo, fixture=fx, rep=0)
                   for b in BUILDS if b != "native" for md in ("strict", "fallback") for mo in m for fx in f],
        "beam": [dict(build=b, threads=t, mode="beam", model=mo, fixture=fx, rep=0)
                 for b, t in (("native", 4), ("native", 1), ("rel-sandybridge", 4)) for mo in m for fx in f],
        # cross-arch on CI: every build at t4 (strict+fallback) and t1 strict; "-light" builds t4 strict only
        "ci": [dict(build=b, threads=t, mode=md, model=mo, fixture=fx, rep=0)
               for b in BUILDS
               for t, md in ((4, "strict"),) + (() if b.endswith("-light") else ((4, "fallback"), (1, "strict")))
               for mo in m for fx in f],
    }


def run_id(c):
    return f"{c['build']}__t{c['threads']}__{c['mode']}__{c['model']}__{c['fixture']}__r{c['rep']}"


def execute(c, outdir):
    out = outdir / (run_id(c) + ".json")
    if out.exists():
        return
    bindir, extra = BUILDS[c["build"]]
    with tempfile.TemporaryDirectory() as td:
        of = Path(td) / "o"
        cmd = [str(ROOT / bindir / "whisper-cli"), "-m", f"models/ggml-{c['model']}.bin",
               "-f", f"fixtures/{c['fixture']}.wav", "-l", "auto", "-t", str(c["threads"]),
               "-ojf", "-of", str(of)] + MODES[c["mode"]] + extra
        p =subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True,
                           env={**os.environ, "LD_LIBRARY_PATH": str(ROOT / bindir)})
        rec = dict(config=c, cmd=cmd, rc=p.returncode)
        err = p.stderr
        m = re.search(r"auto-detected language: (\S+) \(p = ([0-9.]+)\)", err)
        rec["lang"], rec["lang_p"] = (m.group(1), float(m.group(2))) if m else (None, None)
        m = re.search(r"fallbacks =\s*(\d+) p /\s*(\d+) h", err)
        rec["fallbacks"] = [int(m.group(1)), int(m.group(2))] if m else None
        m = re.search(r"total time =\s*([0-9.]+) ms", err)
        rec["total_ms"] = float(m.group(1)) if m else None
        m = re.search(r"system_info: (.*)", err)
        rec["system_info"] = m.group(1).strip() if m else None
        m = re.search(r"flash attn = (\d)", err)
        rec["flash_attn"] = int(m.group(1)) if m else None
        m = re.search(r"load_backend: loaded CPU backend from (\S+)", err)
        rec["cpu_backend"] = os.path.basename(m.group(1)) if m else None
        js = Path(str(of) + ".json")
        if p.returncode == 0 and js.exists():
            d = json.loads(js.read_text())
            rec["segments"] = [dict(t0=s["offsets"]["from"], t1=s["offsets"]["to"], text=s["text"],
                                    tokens=[dict(id=t["id"], t0=t["offsets"]["from"], t1=t["offsets"]["to"], p=t["p"])
                                            for t in s.get("tokens", [])])
                               for s in d["transcription"]]
        else:
            rec["stderr_tail"] = err[-2000:]
    out.write_text(json.dumps(rec))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("stage")
    ap.add_argument("--jobs", type=int, default=4)
    a = ap.parse_args()
    cfgs = stages()[a.stage]
    print(f"{a.stage}: {len(cfgs)} runs", flush=True)
    outdir = ROOT / "results" / a.stage
    outdir.mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(a.jobs) as ex:
        for i, _ in enumerate(ex.map(lambda c: execute(c, outdir), cfgs), 1):
            if i % 25 == 0:
                print(f"{a.stage}: {i}/{len(cfgs)}", flush=True)
    print(f"{a.stage}: done {len(cfgs)}", flush=True)


if __name__ == "__main__":
    sys.exit(main())
