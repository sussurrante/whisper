#!/usr/bin/env python3
"""The gaps between the abort polls of the released Native core (#49).

usage: polls.py CORE_LIBRARY AUDIO RUNS NAME=MODEL...   (one JSON line per run on stdout)

A Timeout is only seen at a poll, so the longest gap (from the call's start to its return) bounds how far
it can overshoot. The callback never aborts; the options are the core's defaults.
"""
import ctypes, json, os, sys, time

lib = ctypes.CDLL(sys.argv[1])
lib.wsp_info.restype = lib.wsp_model_load.restype = lib.wsp_transcribe_file_run.restype = ctypes.c_void_p
CALLBACK = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p)
lib.wsp_model_load.argtypes = [ctypes.c_char_p, ctypes.c_void_p]
lib.wsp_transcribe_file_run.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p, CALLBACK, ctypes.c_void_p]
lib.wsp_string_free.argtypes = lib.wsp_model_free.argtypes = [ctypes.c_void_p]


def take(pointer):
    text = ctypes.string_at(pointer).decode()
    lib.wsp_string_free(pointer)
    return json.loads(text)


info = take(lib.wsp_info())
audio, runs = sys.argv[2], int(sys.argv[3])
for entry in sys.argv[4:]:
    name, path = entry.split("=", 1)
    model = lib.wsp_model_load(path.encode(), None)
    assert model, f"cannot load {path}"
    for run in range(1, runs + 1):
        load = os.getloadavg()[0]
        polls = []

        @CALLBACK
        def poll(_):
            polls.append(time.monotonic())
            return 0

        start = time.monotonic()
        envelope = take(lib.wsp_transcribe_file_run(model, audio.encode(), None, None, poll, None))
        end = time.monotonic()
        assert envelope["ok"], envelope
        times = [start, *polls, end]
        gaps = [b - a for a, b in zip(times, times[1:])]
        print(json.dumps({"model": name, "run": run, "polls": len(polls), "wall_ms": round((end - start) * 1000),
                          "longest_gap_ms": round(max(gaps) * 1000), "load_average_before": load, "info": info}), flush=True)
    lib.wsp_model_free(model)
