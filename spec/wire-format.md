# Wire format (spec 1.0)

The key words MUST, MUST NOT, SHOULD and MAY are used as in [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119). This document, the JSON Schemas in [`schemas/`](schemas/) and [`errors.json`](errors.json) are normative together; if they disagree, that is a spec bug fixed in a patch. Terms are those of [`CONTEXT.md`](../CONTEXT.md).

All JSON is UTF-8. Names are snake_case. Durations and timestamps are integer milliseconds.

## Transcription options and run parameters

[`options.schema.json`](schemas/options.schema.json) gives the **transcription options**: `model`, `language`, `prompt`, `threads`. [`run.schema.json`](schemas/run.schema.json) gives the **run parameters** that have a wire form: `timeout_ms` and `external_decoder`. The progress and abort hooks are not JSON and have no wire form.

- `threads` is an integer from 1 to 512, the engine's own ceiling; outside it is `invalid_options`.
- An absent key and `null` both mean the default. A package MUST NOT send a key it does not mean.
- `language` is one of the engine's language codes (see [Language codes](#language-codes)); "auto" is `null`.
- `model` is a Model ID or a path (a Custom model).
- `external_decoder` is a path, `false` (off) or `null` (auto-detect). The name `external_decoder` is a 1.0 wire name chosen in #30; the record only calls it the external decoder's location.
- A package MAY use another unit for the timeout at its surface, but MUST convert it exactly to `timeout_ms`.

## Transcript

[`transcript.schema.json`](schemas/transcript.schema.json). Keys MUST appear in the order `text`, `language`, `language_probability`, `duration_ms`, `segments`; each segment's keys in the order `start_ms`, `end_ms`, `text`. The comparator checks key order; the schema cannot.

- Timestamps are the engine's centiseconds multiplied by 10, with no rounding rule, then clamped to the audio: `end_ms = min(end_ms, duration_ms)` and `start_ms = min(start_ms, end_ms)`. The engine rounds times up, so without the clamp the last segment could end after the audio does.
- `duration_ms` is the number of decoded 16 kHz samples divided by 16, floored, after gapless trimming.
- A segment's `text` is the engine's bytes with leading and trailing whitespace trimmed. A segment whose text is empty after trimming MUST be dropped.
- The transcript `text` is the kept segments' untrimmed engine bytes concatenated, then trimmed. UTF-8 is decoded from the concatenated bytes (which repairs a character split across a segment boundary); each segment is decoded on its own. Invalid sequences become U+FFFD. No Unicode normalisation is applied.
- **Annotation-only segments are dropped** ([ADR 0007](../docs/adr/0007-output-semantics-language-predetection-annotation-filter.md)). A segment whose whole trimmed text is one `[…]` or `(…)` annotation, or consists only of `♪` or `♫`, MUST NOT appear in `segments` or in `text`. An annotation inside speech is kept. Each dropped segment adds one to Diagnostics `filtered_segments`. Silence therefore gives an empty transcript with `language` and `duration_ms` set.
- `language` and `language_probability`:
  - a multilingual model and no language given: the detected language and its probability;
  - a forced language: that language and `null`;
  - a `.en` model, registry or custom: `en` and `null`; auto-detection is never run;
  - audio shorter than 100 ms (fewer than 1600 samples) but not empty: no engine call and no segments. `language` is the forced language, `en` for a `.en` model, and otherwise `null`; `language_probability` is `null`. The engine cannot compute a language below that length;
  - zero-length audio: `null` and `null`, with no engine call. This rule wins over those above, but option validation runs first, so `.en` with a forced non-English language is `invalid_options` even on empty audio.
- Language codes: see [Language codes](#language-codes).
- Invariants (checked on every successful result, and guaranteed by the clamp above): `0 <= start_ms <= end_ms <= duration_ms`; segments are ordered by `start_ms`. Contiguity and non-overlap are not promised. Audio shorter than 100 ms yields no segments.

## Audio input

A transcription is given a **file input** (a path), a **buffer input** (bytes in memory) or a **samples input** ([ADR 0002](../docs/adr/0002-rust-native-core-json-abi.md), [#35](https://github.com/sussurrante/whisper/issues/35)). Whatever the input, the result is 16 kHz mono `f32` before the engine sees it.

- **Recognition is by content, never by extension.** A file or buffer is a built-in format when its first bytes are that format's magic *at offset 0*: `RIFF…WAVE`, `fLaC`, `OggS`, `ID3`, or an MPEG audio frame header (11 sync bits, a version other than the reserved one, a layer other than 00). The built-in formats are WAV (PCM), MP3, FLAC and OGG/Vorbis. An OGG container whose codec is not Vorbis (Opus) is not a built-in format.
- **Decode, mixdown and resample are streamed** (only the 16 kHz mono result is held whole) and the result is byte-identical to a whole-buffer decode. Mixdown is the mean of the channels, taken at the source rate before resampling. A 16 kHz source is not resampled. Any other rate is resampled with the Native core's pinned sinc-quality FFT resampler, in fixed chunks whose boundaries do not depend on how the decoder packets fall; the output holds `ceil(n × 16000 / rate)` samples for `n` source samples (integer arithmetic), the resampler's delay trimmed. A source rate below 1 000 Hz or above 384 000 Hz is `audio_unsupported` (the lower bound keeps a few kilobytes of input from expanding to gigabytes: 100 000 samples at 1 Hz would be 1.6 billion at 16 kHz). The output is capped at `i32::MAX` samples, checked while it is produced, before it grows: more is `audio_unsupported`. A sample that is not a finite number (NaN, infinity, or a channel sum that overflows) is `audio_corrupt`, whichever decoder produced it.
- **Gapless**: MP3 encoder delay and padding are trimmed when the stream declares them (a LAME/Info tag), so `duration_ms` follows the audio, not the frames.
- **Errors.** `audio_unreadable`: the path is missing, a directory or unreadable. `audio_unsupported`: no built-in format matched and no External decoder is usable, or the sample rate is out of range. `audio_corrupt`: a built-in format was recognised and then failed to decode, or the data ends before the length the file declares (a WAV data chunk, a FLAC STREAMINFO, an MP3's frame count; for an Ogg file, whose last page is not whole and flagged as the end of the stream; a WAV size of 0xFFFFFFFF means "unknown" and is never checked, while a `data` size of 0 is an empty chunk and what follows it is not audio), or a samples input holds a number that is not finite. A recognised file that fails is **never** retried through the External decoder. `decoder_failed`: the External decoder was needed and could not be run, or exited with an error.

### Samples input

16 kHz mono `f32`, taken as they are: no format detection, no decoding, no resampling. The Diagnostics `decoder` is `samples`. A conformance case with `input.kind: samples` names a 16 kHz mono signed 16-bit PCM WAV fixture, and the package passes that WAV's data chunk with each sample `s` as `s / 32768.0` ([conformance.md](conformance.md#samples-cases)), so the result equals the WAV's own result exactly.

### External decoder

A user-installed ffmpeg, invoked and never linked. It runs only when no built-in format matched. The run parameter `external_decoder` is a path, `false` (never) or `null` (look for `ffmpeg` on `PATH`). The core runs it as `ffmpeg -nostdin -i file:<input> -vn -sn -dn -ac 1 -ar 16000 -f f32le pipe:1` and reads 16 kHz mono `f32` from its stdout as it arrives; a buffer input is first written to a private temporary file, because an M4A with its index at the end cannot be read from a pipe. ffmpeg mixes down and resamples by its own rules, so these inputs are compared under a tolerance class, never exactly. The decoder is started in its own process group, killed with the whole group when the call ends or is stopped, allowed only `file` and `pipe` protocols (`-protocol_whitelist file,pipe`), and its output is capped like any other. A sample it prints that is not finite is `audio_corrupt`. ffmpeg does not report a truncated Opus or ADTS stream as an error (the partial audio is the result), while a truncated M4A gives `decoder_failed`: truncation is detected only for the built-in formats. The Diagnostics `decoder` is `external`.

## Diagnostics

[`diagnostics.schema.json`](schemas/diagnostics.schema.json). The keys are fixed and the values are never compared by the Conformance suite. A package MAY add keys with an `x_` prefix; new standard keys arrive in spec minors.

Timings, all in milliseconds:

- `load_ms`: model initialisation only; `null` when the model was already loaded, that is when the load did not happen inside this call (the CLI reports its own load, the library and the C ABI report `null`).
- `decode_ms`: sniffing, decoding and resampling, including the External decoder when it runs.
- `inference_ms`: everything the engine does, including language pre-detection.
- `core_ms`: the Native core's wall time from receiving the call to returning the envelope (under the process adapter, from the CLI's `main` to the envelope write).

Package overhead is the host's wall time minus `core_ms`. `warnings` is a list of `{code, message}`; spec 1.0 defines the codes `threads_exceed_available_cores` and `multiple_loaded_models`.

**Threads.** An absent `threads` is `min(4, available cores)`. **Available cores** are the cores the process may use: the smaller of its CPU affinity count and its cgroup CPU quota (v2 `cpu.max`, or the v1 CFS quota, taking the tightest ancestor), rounded down, never below 1; on macOS the performance cores. An explicit `threads` above them is honoured and adds a `threads_exceed_available_cores` warning. `threads` and `available_cores` in Diagnostics report the effective values: the host's OpenMP environment (for example `OMP_THREAD_LIMIT`) may lower the effective `threads` below the requested count, and the Transcript follows the effective count.

## Run outcomes

Two run-outcome categories end a transcription that was otherwise going well ([ADR 0009](../docs/adr/0009-laravel-provider-timeout-and-failover-semantics.md), [#16](https://github.com/sussurrante/whisper/issues/16) Q7, Q12, Q13):

- `timeout`: the **Timeout** (`run.timeout_ms`) expired. It is the caller's wall clock over the whole call. The Native core counts it from the moment it receives the call (under the process adapter, from the CLI's `main`, so the model load counts).
- `aborted`: the host's abort hook answered true. The hook is an optional surface (`abort`) with no wire form; the Native core's C ABI takes it as a function pointer and `user_data`. It fires only on the calling thread and MUST NOT throw or unwind. If both apply, the hook wins.

The Native core polls both at the same places: before and after decoding and once per decoded packet inside the decode and resample loop, on every read of the External decoder's output (every 10 ms while it is silent; a stopped run kills the ffmpeg process), while it waits for the Loaded model (a second call queued behind a running one), before and after language pre-detection, and at the engine's own checkpoints during inference (after each encoder pass and during decoding). **What cannot be interrupted today:** the model load, a single decoder packet (or one chunk of the resampler), language detection, the whole-file mel, and a single encoder pass.

So under the FFI adapter and the library adapter the Timeout is **best effort**: the run ends at the first poll after the Timeout expires, and one that finishes before any such poll succeeds. A hook that answers true at the very last poll discards a transcription that had in fact completed. Under the process adapter the host-side kill of the process group at the Timeout is the hard limit, and the core's own polling is a second, softer line. A stopped run leaves the Loaded model usable.

**Hand-off.** A package passes the Native core the time that *remains* of the caller's Timeout as `timeout_ms`, so that work done on the host first (spooling a buffer to a file, a lazy model load) counts against it. The process adapter passes it with the CLI's `--run '{"timeout_ms":…}'` and also enforces the hard kill itself. A `timeout_ms` below 1, or one that is not an integer, is `invalid_options`, and so is an `external_decoder` that is an empty string or anything but a path, `false` or `null`.

A conformance driver that exposes the abort hook runs a case that requires `surface:abort` with a hook that answers true at its first poll, and every other case with no hook.

## Envelope

[`envelope.schema.json`](schemas/envelope.schema.json) ([ADR 0002](../docs/adr/0002-rust-native-core-json-abi.md)). A failure is `{"ok": false, "error": {"code": <error category>, "message": <text>}}`. A success has one of two forms, and they are never mixed:

- the **transcription form**, `{"ok": true, "result": <Transcript>, "diag": <Diagnostics>}`. The Transcript and Diagnostics are siblings: Diagnostics are never inside the Transcript;
- the **operation form**, for model management and core install, with `diag` always `null`. `list` returns `{"models": [{"id", "state"}]}` with `state` one of `present`, `missing`, `stale` ([#19](https://github.com/sussurrante/whisper/issues/19) Q13, [#14](https://github.com/sussurrante/whisper/issues/14)); `verify` returns `{"id", "verified": true}` (a failed verification is the `verification_failed` failure, never `verified: false`); `download`, `prune` and `core_install` return `result: null`.

The operation form and its results are a 1.0 decision taken in #30: the record defines only the three list states, so the rest was chosen here. The `core_install` result was to be refined by the install ticket; #42 kept `result: null` (the install's facts are the cache layout and the mirror's requests, which the `core-install` cases judge), so spec 1.0 stands. Model management (#43) confirmed the cache layout and settled `list`: one `present` or `missing` entry per registry ID, then one `stale` entry per stale file (so an ID can appear twice, for instance `missing` and `stale`), where stale is a file under a hash or ID the registry no longer lists, or a current file of the wrong size; a current `.part` is a download in progress, not stale.

## Error categories

[`errors.json`](errors.json), validated by [`schemas/errors.schema.json`](schemas/errors.schema.json), lists the 26 **error categories** in six groups: usage, audio, model, model management, Native core and run outcome. A package MUST report exactly these codes; the category is the contract and the message never is. Each category is marked `conformance` (asserted by the shared suite) or `package-tested` (cannot be triggered for real without test hooks, so each package tests it with fakes).

## Language codes

[#19](https://github.com/sussurrante/whisper/issues/19) Q19 said "ISO 639-1 codes only". That is amended in #30: the codes are exactly those of whisper.cpp's language table (`g_lang` in `src/whisper.cpp`, v1.9.6), which `language` accepts and a Transcript reports. There are 100: 98 two-letter codes and the two three-letter codes `haw` (Hawaiian) and `yue` (Cantonese). `jw` is the engine's code for Javanese, not the current ISO 639-1 `jv`.

`en` `zh` `de` `es` `ru` `ko` `fr` `ja` `pt` `tr` `pl` `ca` `nl` `ar` `sv` `it` `id` `hi` `fi` `vi` `he` `uk` `el` `ms` `cs` `ro` `da` `hu` `ta` `no` `th` `ur` `hr` `bg` `lt` `la` `mi` `ml` `cy` `sk` `te` `fa` `lv` `bn` `sr` `az` `sl` `kn` `et` `mk` `br` `eu` `is` `hy` `ne` `mn` `bs` `kk` `sq` `sw` `gl` `mr` `pa` `si` `km` `sn` `yo` `so` `af` `oc` `ka` `be` `tg` `sd` `gu` `am` `yi` `lo` `uz` `fo` `ht` `ps` `tk` `nn` `mt` `sa` `lb` `my` `bo` `tl` `mg` `as` `tt` `haw` `ln` `ha` `ba` `jw` `su` `yue`

A forced language outside this list is `invalid_options`. The schemas check only the shape (`^[a-z]{2,3}$`); membership is the Native core's check. A change to the table is a spec minor.
