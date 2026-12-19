#!/usr/bin/env python3
"""Consolidated dimension x precision table for the ticket answer."""
import runpy, sys
g = runpy.run_path(str(__import__("pathlib").Path(__file__).with_name("diff.py")), run_name="lib")
recs = g["load"](); cmp = g["compare"]
idx = {(r["config"]["build"], r["config"]["threads"], r["config"]["mode"], r["config"]["model"], r["config"]["fixture"], r["config"]["rep"]): r for r in recs}
X86 = ("native", "rel-alderlake", "rel-haswell", "rel-noomp", "linx86-hostbin", "linx86-native-light")
dims = [
  ("Repeat run (same binary, t4)", lambda k: k[5] > 0, lambda k: (k[0], k[1], k[2], k[3], k[4], 0)),
  ("CPU vendor: Intel laptop → AMD EPYC, same binary, same t", lambda k: k[0] == "linx86-hostbin", lambda k: ("native",) + k[1:]),
  ("x86 compile route: -march=native vs release variants (alderlake, haswell), t4", lambda k: k[0] in ("rel-alderlake", "rel-haswell", "linx86-native-light"), lambda k: ("native",) + k[1:]),
  ("OpenMP → ggml thread pool (t4)", lambda k: k[0] == "rel-noomp", lambda k: ("native",) + k[1:]),
  ("Thread count (1/2/8/16 vs 4), x86", lambda k: k[0] == "native" and k[1] != 4 and k[2] != "beam", lambda k: ("native", 4) + k[2:]),
  ("Thread count (1 vs 4), arm64 (macOS, Linux)", lambda k: k[0] in ("mac-cpu", "linarm-native") and k[1] == 1, lambda k: (k[0], 4) + k[2:]),
  ("Thread count (1 vs 4), beam search, x86", lambda k: k[0] == "native" and k[1] == 1 and k[2] == "beam", lambda k: ("native", 4) + k[2:]),
  ("Older ISA: AVX-only (sandybridge) / SSE4.2 vs AVX2, t4", lambda k: k[0] in ("rel-sandybridge", "rel-sse42"), lambda k: ("native",) + k[1:]),
  ("Flash attention off vs on (t4)", lambda k: k[0] == "native-nofa", lambda k: ("native",) + k[1:]),
  ("Architecture: x86 AVX2 vs arm64 (macOS M2 Pro, Linux Neoverse-N2), same t", lambda k: k[0] in ("mac-cpu", "linarm-native"), lambda k: ("native",) + k[1:]),
  ("arm64 vs arm64: macOS M2 Pro vs Linux Neoverse-N2, same t", lambda k: k[0] == "linarm-native", lambda k: ("mac-cpu",) + k[1:]),
  ("macOS: Accelerate BLAS on vs off (t4)", lambda k: k[0] == "mac-accel-light", lambda k: ("mac-cpu",) + k[1:]),
]
print("| Varied (all else fixed) | prec | n | text exact | max WER | seg count eq | max seg Δ ms | token ids eq | max token Δ ms | max token Δp | lang eq | max lang-p Δ |")
print("|---|---|---|---|---|---|---|---|---|---|---|---|")
for name, sel, base in dims:
    for prec in ("f16", "q5_1"):
        rows = []
        for k, r in idx.items():
            if not sel(k) or (("q5" in k[3]) != (prec == "q5_1")) or ((k[2] == "beam") != ("beam" in name)):
                continue
            b = idx.get(base(k))
            if b is not None and b is not r:
                rows.append(cmp(b, r))
        if not rows:
            continue
        n = len(rows); c = lambda f: f"{sum(1 for x in rows if x[f])}/{n}"
        m = lambda f: max((x[f] for x in rows if x[f] is not None), default=0)
        print(f"| {name} | {prec} | {n} | {c('text_exact')} | {m('wer'):.3f} | {c('nseg_eq')} | {m('seg_dt_max')} | {c('tok_ids_eq')} | {m('tok_dt_max')} | {m('tok_p_max'):.4f} | {c('lang_eq')} | {m('lang_p_d'):.4f} |")
