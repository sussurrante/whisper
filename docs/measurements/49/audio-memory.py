#!/usr/bin/env python3
"""Peak resident set of the released CLI against the audio's duration (#49).

usage: audio-memory.py CLI MODEL SOURCE_AUDIO WORKDIR RUNS   (one JSON line per run on stdout)

The source is looped to 10, 30 and 60 minutes, as 16 kHz mono WAV and as 44.1 kHz stereo MP3 (ffmpeg).
Each run is a fresh process; the figure is its `ru_maxrss`.
"""
import json, os, subprocess, sys

cli, model, source, work, runs = sys.argv[1:5] + [int(sys.argv[5])]
formats = {"wav-16k-mono": ("wav", ["-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"]),
           "mp3-44k-stereo": ("mp3", ["-ar", "44100", "-ac", "2", "-c:a", "libmp3lame", "-b:a", "128k"])}
for kind, (extension, encoding) in formats.items():
    for minutes in (10, 30, 60):
        path = os.path.join(work, f"{minutes}.{extension}")
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-stream_loop", "-1", "-i", source, "-t", str(minutes * 60),
                        *encoding, path], check=True)
        for run in range(1, runs + 1):
            load = os.getloadavg()[0]
            child = subprocess.Popen([cli, "transcribe", "--model", model, path], stdout=subprocess.PIPE)
            out = child.stdout.read()
            _, status, usage = os.wait4(child.pid, 0)
            envelope = json.loads(out)
            assert status == 0 and envelope["ok"], envelope
            print(json.dumps({"format": kind, "minutes": minutes, "run": run, "peak_rss_kib": usage.ru_maxrss,
                              "file_bytes": os.path.getsize(path), "load_average_before": load}), flush=True)
        os.remove(path)
