#!/usr/bin/env python3
"""Item 1: oversubscription. Appends JSON lines to raw/item1.jsonl.
P-core physical cores used (one SMT thread each): 1,3,6,8 (siblings 2,4,7,9 unused)."""
import os, sys, json, subprocess, time, resource
P = "docs/planning/prototypes"
D = P + "/determinism"
BIN = {"omp": D + "/build-release/bin/whisper-cli", "noomp": D + "/build-release-noomp/bin/whisper-cli"}
MODEL = D + "/models/ggml-base.bin"
CLIP = {"11s": D + "/fixtures/en_clean.wav", "3m": D + "/fixtures/en_long_3m.wav"}
OUT = open(P + "/runtime/raw/item1.jsonl", "a")

def cmd(build, clip, t, cores):
    return ["taskset", "-c", cores, BIN[build], "-m", MODEL, "-f", CLIP[clip], "-t", str(t), "-l", "en", "-nt", "-np"]

def run_group(label, cmds, env_extra=None, timeout=600):
    env = dict(os.environ); env.update(env_extra or {})
    r0 = resource.getrusage(resource.RUSAGE_CHILDREN)
    t0 = time.monotonic()
    procs = [subprocess.Popen(c, env=env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) for c in cmds]
    timed_out = False
    for p in procs:
        try: p.communicate(timeout=max(1, timeout - (time.monotonic() - t0)))
        except subprocess.TimeoutExpired:
            timed_out = True
            for q in procs: q.kill()
            p.communicate()
    wall = time.monotonic() - t0
    r1 = resource.getrusage(resource.RUSAGE_CHILDREN)
    rec = dict(label, wall=round(wall, 3), user=round(r1.ru_utime - r0.ru_utime, 3), sys=round(r1.ru_stime - r0.ru_stime, 3),
               rcs=[p.returncode for p in procs], timed_out=timed_out)
    OUT.write(json.dumps(rec) + "\n"); OUT.flush()
    print(rec, flush=True)

def sweep(clip, cores, build, threads, reps, env=None, tag=None, timeout=600):
    for t in threads:
        for i in range(reps):
            run_group(dict(exp="sweep", clip=clip, cores=cores, build=tag or build, threads=t, rep=i),
                      [cmd(build, clip, t, cores)], env, timeout)

which = sys.argv[1]
C2, C4 = "1,3", "1,3,6,8"
if which == "a":   # 2 cores, 11 s clip
    for t in (1, 2, 4, 8, 16):
        pass
    sweep("11s", C2, "omp", (1, 2, 4, 8, 16), 3)
    sweep("11s", C2, "omp", (1, 2, 4, 8, 16), 3, {"OMP_WAIT_POLICY": "passive"}, "omp-passive")
    sweep("11s", C2, "noomp", (1, 2, 4), 3)
    sweep("11s", C2, "noomp", (8, 16), 3, timeout=900)
if which == "b":   # 2 cores, 3 min
    sweep("3m", C2, "omp", (1, 2, 4, 8, 16), 3)
    sweep("3m", C2, "omp", (2, 16), 3, {"OMP_WAIT_POLICY": "passive"}, "omp-passive")   # reduced for time budget
    sweep("3m", C2, "noomp", (1, 2), 3)
    sweep("3m", C2, "noomp", (4,), 1, timeout=900)
if which == "c":   # 4 cores allowed
    for b, env, tag in (("omp", None, "omp"), ("omp", {"OMP_WAIT_POLICY": "passive"}, "omp-passive"), ("noomp", None, "noomp")):
        sweep("11s", C4, b, (4, 8, 16), 3 if b == "omp" or tag == "omp-passive" else 2, env, tag, timeout=900)
if which == "d":   # N workers
    for b, env, tag in (("omp", None, "omp"), ("omp", {"OMP_WAIT_POLICY": "passive"}, "omp-passive"), ("noomp", None, "noomp")):
        for t, n in ((4, 4), (1, 4), (4, 1)):
            for i in range(3):
                run_group(dict(exp="workers", clip="11s", cores=C4, build=tag, threads=t, procs=n, rep=i),
                          [cmd(b, "11s", t, C4) for _ in range(n)], env, 900)
