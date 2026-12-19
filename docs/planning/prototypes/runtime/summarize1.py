#!/usr/bin/env python3
import json, statistics as st, collections
rows = [r for r in (json.loads(l) for l in open('raw/item1.jsonl')) if r['rcs'] == [0]*len(r['rcs'])]
g = collections.defaultdict(list)
for r in rows:
    key = (r['exp'], r.get('clip'), r['cores'], r['build'], r['threads'], r.get('procs', 1))
    g[key].append(r)
def f(xs): return f"{st.median(xs):.2f} ({min(xs):.2f}–{max(xs):.2f})"
print("| exp | clip | cores | build | threads | procs | n | wall s median (range) | user+sys CPU s median | CPU/wall | vs t=2 (same build/clip/cores) |")
print("|---|---|---|---|---|---|---|---|---|---|---|")
base = {}
for k, v in g.items():
    if k[0] == 'sweep' and k[4] == 2: base[(k[1], k[2], k[3])] = st.median(r['wall'] for r in v)
for k in sorted(g, key=lambda k: (k[0], k[1], k[2], k[3], k[5], k[4])):
    v = g[k]; w = [r['wall'] for r in v]; cpu = [r['user'] + r['sys'] for r in v]
    b = base.get((k[1], k[2], k[3])); sl = f"{st.median(w)/b:.2f}×" if b and k[0] == 'sweep' else ""
    to = " (TIMEOUT)" if any(r['timed_out'] for r in v) else ""
    print(f"| {k[0]} | {k[1]} | {k[2]} | {k[3]} | {k[4]} | {k[5]} | {len(v)} | {f(w)}{to} | {st.median(cpu):.1f} | {st.median(cpu)/st.median(w):.2f} | {sl} |")
