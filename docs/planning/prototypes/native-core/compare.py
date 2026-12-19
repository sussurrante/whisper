#!/usr/bin/env python3
"""Byte-compare the raw `result` payload of envelopes (no re-serialisation)."""
import hashlib, sys
def raw_result(path):
    s = open(path, 'rb').read().strip().splitlines()[-1]
    a = s.index(b'"result":') + len(b'"result":'); b = s.rindex(b',"diag":')
    return s[a:b]
rs = {p: raw_result(p) for p in sys.argv[1:]}
ref = next(iter(rs.values()))
for p, r in rs.items():
    print(f"{hashlib.sha256(r).hexdigest()[:16]}  {'SAME' if r == ref else 'DIFF'}  {p}")
sys.exit(0 if all(r == ref for r in rs.values()) else 1)
