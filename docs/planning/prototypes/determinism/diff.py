#!/usr/bin/env python3
"""Compares every run against its baseline (native, 4 threads, rep 0, same model/fixture/mode).

Usage: diff.py [--detail]   -> prints markdown tables; writes results/diff.json
"""
import json, re, sys, unicodedata
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent
BASE = dict(build="native", threads=4, rep=0)


def load():
    recs = []
    for f in (ROOT / "results").glob("*/*.json"):
        if f.name == "diff.json":
            continue
        r = json.loads(f.read_text())
        r["stage"] = f.parent.name
        recs.append(r)
    return recs


def words(text):
    t = unicodedata.normalize("NFC", text).lower()
    t = re.sub(r"[^\w\s']", " ", t)
    return t.split()


def edit(a, b):
    prev = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        cur = [i]
        for j, y in enumerate(b, 1):
            cur.append(min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (x != y)))
        prev = cur
    return prev[-1]


def wer(ref, hyp):
    r, h = words(ref), words(hyp)
    if not r:
        return 0.0 if not h else 1.0
    return edit(r, h) / len(r)


def text(rec):
    return "".join(s["text"] for s in rec.get("segments") or [])


def toks(rec):
    return [t for s in rec.get("segments") or [] for t in s["tokens"]]


def compare(b, r):
    out = dict(ok=r["rc"] == 0)
    tb, tr = text(b), text(r)
    out["text_exact"] = tb == tr
    out["wer"] = wer(tb, tr)
    sb, sr = b.get("segments") or [], r.get("segments") or []
    out["nseg_eq"] = len(sb) == len(sr)
    # boundary deltas over the common prefix of segments whose text matches
    deltas = []
    for x, y in zip(sb, sr):
        if x["text"] != y["text"]:
            break
        deltas += [abs(x["t0"] - y["t0"]), abs(x["t1"] - y["t1"])]
    out["seg_dt_max"] = max(deltas) if deltas else 0
    kb, kr = toks(b), toks(r)
    out["tok_ids_eq"] = [t["id"] for t in kb] == [t["id"] for t in kr]
    if out["tok_ids_eq"]:
        out["tok_dt_max"] = max([abs(x["t0"] - y["t0"]) for x, y in zip(kb, kr)] +
                                [abs(x["t1"] - y["t1"]) for x, y in zip(kb, kr)] + [0])
        out["tok_p_max"] = max([abs(x["p"] - y["p"]) for x, y in zip(kb, kr)] + [0.0])
    else:
        out["tok_dt_max"] = out["tok_p_max"] = None
    out["lang_eq"] = b["lang"] == r["lang"]
    out["lang_p_d"] = abs((b["lang_p"] or 0) - (r["lang_p"] or 0))
    out["fallback_eq"] = b["fallbacks"] == r["fallbacks"]
    return out


def main():
    recs = load()
    idx = {}
    for r in recs:
        c = r["config"]
        idx[(c["build"], c["threads"], c["mode"], c["model"], c["fixture"], c["rep"])] = r
    rows = []
    for r in recs:
        c = r["config"]
        key = ("native", 4, c["mode"], c["model"], c["fixture"], 0)
        b = idx.get(key)
        if b is None or b is r:
            continue
        rows.append(dict(stage=r["stage"], **c, **compare(b, r)))
    (ROOT / "results" / "diff.json").write_text(json.dumps(rows, indent=1))

    def summarise(group_key, title):
        g = defaultdict(list)
        for row in rows:
            g[group_key(row)].append(row)
        print(f"\n### {title}\n")
        print("| group | runs | text exact | seg count eq | max seg Δms | tok ids eq | max tok Δms | max tok Δp | lang eq | max lang-p Δ | fallbacks eq | max WER |")
        print("|---|---|---|---|---|---|---|---|---|---|---|---|")
        for k in sorted(g, key=str):
            rs = g[k]
            n = len(rs)
            pct = lambda f: f"{sum(1 for x in rs if x[f])}/{n}"
            mx = lambda f: max((x[f] for x in rs if x[f] is not None), default=None)
            fmt = lambda v, p=0: "–" if v is None else (f"{v:.{p}f}" if isinstance(v, float) else str(v))
            print(f"| {k} | {n} | {pct('text_exact')} | {pct('nseg_eq')} | {fmt(mx('seg_dt_max'))} | {pct('tok_ids_eq')} | "
                  f"{fmt(mx('tok_dt_max'))} | {fmt(mx('tok_p_max'), 4)} | {pct('lang_eq')} | {fmt(mx('lang_p_d'), 4)} | "
                  f"{pct('fallback_eq')} | {fmt(mx('wer'), 3)} |")

    summarise(lambda r: (r["stage"], r["build"], f"t{r['threads']}", r["mode"]), "By stage / build / threads / mode")
    summarise(lambda r: (r["stage"], r["model"]), "By stage / model")
    summarise(lambda r: (r["stage"], r["fixture"]), "By stage / fixture")
    # explicit pairings (a vs b); "q" = quantized model, "f16" = f16 model
    def pair_rows(name, sel_a, sel_b):
        out = []
        for r in recs:
            c = r["config"]
            if not sel_a(r):
                continue
            kb = sel_b(c)
            b = idx.get(kb)
            if b is None or b is r:
                continue
            out.append(dict(pair=name, prec="q5_1" if "q5" in c["model"] else "f16", **c, **compare(b, r)))
        return out
    P = []
    st = lambda r: r["stage"]
    for t in (1, 4):
        P += pair_rows(f"x86 laptop native t{t} vs EPYC hostbin t{t}", lambda r, t=t: r["config"]["build"] == "linx86-hostbin" and r["config"]["threads"] == t,
                       lambda c: ("native", c["threads"], c["mode"], c["model"], c["fixture"], 0))
    P += pair_rows("x86 laptop native t4 vs EPYC native t4", lambda r: r["config"]["build"] == "linx86-native-light",
                   lambda c: ("native", 4, c["mode"], c["model"], c["fixture"], 0))
    P += pair_rows("x86 laptop native vs mac-cpu (same t)", lambda r: r["config"]["build"] == "mac-cpu",
                   lambda c: ("native", c["threads"], c["mode"], c["model"], c["fixture"], 0))
    P += pair_rows("x86 laptop native vs linarm-native (same t)", lambda r: r["config"]["build"] == "linarm-native",
                   lambda c: ("native", c["threads"], c["mode"], c["model"], c["fixture"], 0))
    P += pair_rows("mac-cpu t4 vs mac-cpu t1", lambda r: r["config"]["build"] == "mac-cpu" and r["config"]["threads"] == 1,
                   lambda c: ("mac-cpu", 4, c["mode"], c["model"], c["fixture"], 0))
    P += pair_rows("mac-cpu t4 vs mac-accel t4", lambda r: r["config"]["build"] == "mac-accel-light",
                   lambda c: ("mac-cpu", 4, c["mode"], c["model"], c["fixture"], 0))
    P += pair_rows("linarm-native vs linarm-release (same t)", lambda r: r["config"]["build"] == "linarm-release",
                   lambda c: ("linarm-native", c["threads"], c["mode"], c["model"], c["fixture"], 0))
    P += pair_rows("linarm-native t4 vs t1", lambda r: r["config"]["build"] == "linarm-native" and r["config"]["threads"] == 1,
                   lambda c: ("linarm-native", 4, c["mode"], c["model"], c["fixture"], 0))
    P += pair_rows("mac-cpu vs linarm-native (same t)", lambda r: r["config"]["build"] == "linarm-native",
                   lambda c: ("mac-cpu", c["threads"], c["mode"], c["model"], c["fixture"], 0))
    P += pair_rows("strict vs fallback (same everything)", lambda r: r["config"]["mode"] == "fallback",
                   lambda c: (c["build"], c["threads"], "strict", c["model"], c["fixture"], c["rep"]))
    P += pair_rows("beam: native t4 vs t1", lambda r: r["config"]["mode"] == "beam" and r["config"]["build"] == "native" and r["config"]["threads"] == 1,
                   lambda c: ("native", 4, "beam", c["model"], c["fixture"], 0))
    P += pair_rows("beam: native vs sandybridge t4", lambda r: r["config"]["mode"] == "beam" and r["config"]["build"] == "rel-sandybridge",
                   lambda c: ("native", 4, "beam", c["model"], c["fixture"], 0))
    P += pair_rows("beam vs strict (native t4)", lambda r: r["config"]["mode"] == "beam" and r["config"]["build"] == "native" and r["config"]["threads"] == 4,
                   lambda c: ("native", 4, "strict", c["model"], c["fixture"], 0))
    rows[:] = P
    summarise(lambda r: (r["pair"], r["prec"]), "Pairings (by precision)")
    if "--detail" in sys.argv:
        print("\n### Non-identical text\n")
        for row in sorted(rows, key=lambda r: -r["wer"]):
            if not row["text_exact"]:
                print(f"- {row['stage']} {row['build']} t{row['threads']} {row['mode']} {row['model']} {row['fixture']} "
                      f"WER={row['wer']:.3f} nseg_eq={row['nseg_eq']} fb_eq={row['fallback_eq']} lang_eq={row['lang_eq']}")


if __name__ == "__main__":
    main()
