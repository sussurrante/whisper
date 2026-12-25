# Poll gaps and memory against audio length (#49)

Measured on 2026-12-25 with the **released** Native core 1.0.0 (`sussurrante-whisper-core-1.0.0-linux-x86_64-v3.tar.gz`, archive SHA-256 `486ad7711e5d4a02f92fa236c1c7262245d187b457c04c075cff38d1a4175ca3`), engine whisper.cpp v1.9.6 (`96ec4d9823e9d0211944172da35f9f29134af990`).

**Hardware:** Intel Core Ultra 7 155H (22 logical cores), 30 GiB, Linux x86-64, governor `powersave`, a desktop machine that was not reserved. The load average before each run is in the records; apart from the measurement itself (4 threads) the machine was close to idle. These are not the benchmark's published figures ([`bench/README.md`](../../../bench/README.md)).

**Audio:** the benchmark's `en_long_3m` (180 s of English, public domain, [FIXTURES.md](../../../spec/conformance/fixtures/FIXTURES.md)), with the core's default options.

## Gaps between abort polls

[`polls.py`](polls.py) calls the core through its C ABI with an abort callback that only records the time. 3 runs per model, 4 threads; records in [`polls.jsonl`](polls.jsonl). `medium`, `large-v1` to `large-v3` and the `.en` models were not measured.

| model | longest gap ms (min–max of 3) |
|---|---|
| tiny | 424–531 |
| base | 765–788 |
| small | 2546–2676 |
| large-v3-turbo | 14700–15236 |
| large-v3-turbo-q5_0 | 18153–18447 |

## Peak RSS against audio length

[`audio-memory.py`](audio-memory.py) runs the released CLI (the process adapter) with `tiny` on the recording looped to each length; the figure is the process's `ru_maxrss`, 3 runs each, records in [`audio-memory.jsonl`](audio-memory.jsonl).

| audio | WAV 16 kHz mono, peak RSS MiB | MP3 44.1 kHz stereo, peak RSS MiB |
|---|---|---|
| 10 min | 317 | 317–318 |
| 30 min | 427–428 | 428 |
| 60 min | 696 | 696 |

## Reproduce

```sh
python3 -I audio-memory.py <core>/sussurrante-whisper <ggml-tiny.bin> en_long_3m.wav <workdir> 3 > audio-memory.jsonl
python3 -I polls.py <core>/libsussurrante_whisper.so en_long_3m.wav 3 tiny=<ggml-tiny.bin> base=<…> > polls.jsonl
```
