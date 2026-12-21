#!/usr/bin/env python3
"""Print the directory whisper-sys's build script wrote `libwsp_engine.a` to, read from
`cargo build --message-format=json-render-diagnostics` output (#40). Cargo names the build
directory with a hash and a cached target holds stale ones, so a glob can find the wrong
object; the build's own `build-script-executed` message cannot.
Usage: find-static-object.py <cargo-json-output-file>"""
import json
import os
import sys

dirs = set()
with open(sys.argv[1]) as f:
    for line in f:
        if not line.startswith("{"):
            continue
        m = json.loads(line)
        if m.get("reason") == "build-script-executed" and "whisper-sys" in m.get("package_id", ""):
            dirs.add(m["out_dir"])
if len(dirs) != 1:
    sys.exit(f"expected one whisper-sys out_dir, found {sorted(dirs)}")
(d,) = dirs
if not os.path.isfile(os.path.join(d, "libwsp_engine.a")):
    sys.exit(f"no libwsp_engine.a in {d}")
print(d)
