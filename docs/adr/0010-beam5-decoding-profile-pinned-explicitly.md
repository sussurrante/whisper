---
status: accepted (2026-12-19, ticket 24)
---

# The Native core pins whisper-cli's beam-5 decoding profile, every field explicitly

whisper.cpp's output depends on the whole `whisper_full_params` and `whisper_context_params` structs, not on a few flags. Beam vs greedy changed the text in 13 of 16 configurations (ticket 08), and upstream can change a default in any release. The Native core therefore applies one **Decoding profile**, fixed per Native core version, with every field assigned explicitly. The profile is **beam search with 5 beams plus temperature fallback**, which is `whisper-cli`'s default profile, rather than the library's greedy default that the prototypes used.

Beam was chosen because:
- it is the default of `whisper-cli`, openai-whisper's CLI and faster-whisper, so the benchmark baseline is plain `whisper-cli`;
- in the one small sample (x86 only), its text for quantized models did not change with the thread count, while greedy's did (ticket 08, beam row: q5_1 16/16 identical). That matters because the thread count defaults to `min(4, available cores)`;
- its memory cost is paid on the first call, so it is predictable.

**Quality is unmeasured.** The determinism fixtures have no reference transcripts, and the side-by-side was mixed: beam fixed the commas on `en_clean` but was worse on `tiny-q5_1` `en_noisy`. The speed timings were single runs that included the model load, so they support no conclusion either.

## The profile (whisper.cpp v1.9.6, commit `96ec4d98`)

The transcription options fill `language`, `initial_prompt` and `n_threads`. The Decoding profile is every other field.

| Field | Value | Note |
|---|---|---|
| `strategy` | `WHISPER_SAMPLING_BEAM_SEARCH` | |
| `beam_search.beam_size` | 5 | `patience` −1 (not implemented upstream) |
| `greedy.best_of` | 5 | decoders sampled at T > 0 (fallback) |
| `temperature` / `temperature_inc` | 0.0 / 0.2 | fallback on; reproducible because the RNG is re-seeded per call |
| `entropy_thold` / `logprob_thold` / `no_speech_thold` | 2.4 / −1.0 / 0.6 | |
| `no_context` | true | **forced:** false would condition a job on the previous job's text on the same Loaded model, breaking run-independence |
| `n_max_text_ctx` | 16384 (effectively 224 tokens) | history conditioning between 30 s windows *within* one call, below T 0.5 (openai's `condition_on_previous_text`) |
| `initial_prompt` | the `prompt` option, or NULL | |
| `carry_initial_prompt` | false | the prompt conditions the start of the transcription only; the spec states this |
| `language` | the `language` option, or the pre-detected language (ADR 0007) | `detect_language` false |
| `n_threads` | the `threads` option | |
| `suppress_blank` / `suppress_nst` | true / false | `suppress_nst` per ADR 0007 |
| `max_initial_ts` / `length_penalty` | 1.0 / −1 | |
| `translate`, `single_segment`, `no_timestamps`, `token_timestamps`, `split_on_word`, `tdrz_enable`, `debug_mode`, `vad`, grammar | false / none | |
| `max_len`, `max_tokens`, `audio_ctx`, `offset_ms`, `duration_ms` | 0 | |
| `suppress_regex`, `prompt_tokens`, `logits_filter_callback`, `new_segment_callback`, `encoder_begin_callback`, `progress_callback` | NULL | |
| `abort_callback` | the core's poll in every transcription (the timeout and the host's abort hook); NULL in the profile test, which has no call | never changes a successful transcript; ticket 36 |
| `print_*` | false | no output effect |
| context `use_gpu` / `flash_attn` / `dtw_token_timestamps` | false / true / false | |
| `thold_pt` / `thold_ptsum` / `grammar_penalty` / `n_grammar_rules` / `i_start_rule` | 0.01 / 0.01 / 100.0 / 0 / 0 | upstream's values, assigned explicitly (no effect while token timestamps and grammar are off); added by #32 |
| `vad_params` | threshold 0.5, min speech 250 ms, min silence 100 ms, max speech FLT_MAX s, pad 30 ms, overlap 0.1 s | upstream's values, assigned explicitly (inert while `vad` is false); added by #32 |
| context `gpu_device` / `dtw_aheads_preset` / `dtw_n_top` / `dtw_aheads` / `dtw_mem_size` | 0 / none / −1 / empty / 128 MiB | upstream's values, assigned explicitly (inert while `use_gpu` and `dtw_token_timestamps` are false); added by #32 |

## Enforcement

- The shim assigns every field of both structs explicitly and never relies on an upstream default.
- `static_assert` on `sizeof` of both structs in the shim, plus the SHA-256 of the pinned `include/whisper.h` asserted at build time (#32), so an engine bump that adds or moves a field fails the build until someone reviews the profile.
- A Native core test dumps the effective structs and compares them with this table (later, the spec appendix).
- The Native core reads no environment variable that affects output, except that its embedded OpenMP runtime reads the host's `OMP_*` and `KMP_*`: a cap on the thread count (`OMP_THREAD_LIMIT`, `KMP_ALL_THREADS`) changes the effective threads, and Diagnostics report the effective count (ADR 0004). The prototype's `WSP_SUPPRESS_NST`, `WSP_MAXLEN` and `WSP_PREDETECT` hooks don't carry over.

## Versioning and exposure

No field becomes a transcription option in spec 1.0: the options stay model, language, prompt and threads (ticket 11). The profile is fixed per Native core version. Changing any value is a core minor with a drift report (ADR 0008). The spec carries the table as an appendix keyed by core version, and Diagnostics adds nothing, because the core version identifies the profile. A per-call `beam_size` option, if anyone asks for one, would be a later spec minor.

## Benchmark baseline

The matching `whisper-cli` invocation adds no decoding flags:

```sh
whisper-cli -m <model> -f <audio.wav> -t <threads> -l <lang|auto> -ng -fa -oj -np
```

- `-ng` and `-fa` match the CLI defaults on a CPU-only build. They're stated anyway, so the comparison survives a change in the CLI's defaults.
- Never pass `-ojf`, `-owts`, `-ml`, `-sow` or `-nt`: they turn on token timestamps or change segmentation and text.
- Compare after applying the same annotation filter (ADR 0007) to the CLI's output. Pre-detection was measured identical to plain auto.
- *Note, 2026-12-23 (not a change of decision):* on an encoded fixture (the MP3 copy of `en_long_3m`) the benchmark does not require the baseline's text to equal the core's. `whisper-cli` decodes the MP3 itself and gets 16-bit samples that differ from the core's by rounding (1 LSB in 2,765 of 2.88M samples; the core's samples equal ffmpeg's within float noise), which changes the decoding; the core's own WAV fed to the CLI reproduces the core's text. The bench reports that difference and still requires the three core adapters to produce the same text everywhere, and the baseline to agree on every WAV fixture. See [`bench/README.md`](../../bench/README.md).
- The CLI passes `initial_prompt = ""` where the Native core passes NULL. In the engine both produce zero prompt tokens; the bench asserts it.

## Considered options

- **The library's greedy (best_of 5 on fallback):** this is what every prototype measured, and it needs less memory until the first fallback. It diverges from `whisper-cli`'s default, and its quantized-model text moved with the thread count.
- **Strict greedy (fallback off):** the cheapest option, but it loses the rescue from repetition loops.
- **History conditioning off (`n_max_text_ctx = 0`):** fewer hallucination loops on long audio, but worse continuity across window edges. Kept on, as in openai's default.
- **Carrying the prompt into every window:** useful for vocabulary lists, but it uses up the history budget and differs from what `prompt` means in OpenAI's API.
- **Leaving fields at upstream defaults:** an engine bump could silently change output within a core patch.

## Consequences

- **Re-verify under beam:** every prototype ran greedy. Before spec 1.0 freezes, the build effort re-runs ticket 16's 200-job memory check and ticket 13's FFI/CLI/library identity check with this profile.
- **Memory (measured in #37):** the self-attention KV cache is rebuilt at (decoders + 2)× = 7× on the first call and never shrinks (the 1× cache from load is freed). Measured allocations after the first beam-5 call, on top of the model: `tiny` 22.0 MB, `base` 44.0 MB, `small` 132.1 MB, `medium` 352.3 MB, `large-v3-turbo` 73.4 MB, `large-v3` 587.2 MB; the cross-attention cache is separate and allocated at load. Total RSS growth on the first call, with the model loaded: 65, 93, 186, 388, 187 and 607 MB. Only unquantised models were measured. Tables and method: [docs/measurements/37/](../measurements/37/README.md). `doctor` and the docs size workers with them.
- **Silence under beam** (checked in ticket 08's beam runs): `base` and `base-q5_1` give no segments, while `tiny` and `tiny-q5_1` give one `[BLANK_AUDIO]` segment. No run gave a segment with empty text, so the annotation filter (ADR 0007) still turns silence into an empty transcript with no segments. The Native core's tests should keep a silence case per model size.
