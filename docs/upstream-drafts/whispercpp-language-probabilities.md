# whisper.cpp: `whisper_full` computes the language probabilities and throws them away

> **Evidence pack, not a post.** ggml-org/whisper.cpp's [AI usage policy](https://github.com/ggml-org/whisper.cpp/blob/master/CONTRIBUTING.md) (item 4) forbids AI-written bug reports and feature requests. Everything below is facts, line references and a reproduction an agent checked against the pinned source; the maintainer reads it, repeats the checks they care about, and writes the issue in their own words. Do not paste this text. Include no diff (ADR 0001: a PR only for a small change the maintainer wrote).

Status: **reported 2026-12-23 as [ggml-org/whisper.cpp#4271](https://github.com/ggml-org/whisper.cpp/issues/4271)** (written by the maintainer, not from this file) (ADR 0001, ADR 0007, #16 Q16 and #15 Q12 ask for a report). Register row: [`docs/upstream.md`](../upstream.md), "`whisper_full` discards the language softmax".

## Where to post

An issue on `ggml-org/whisper.cpp` (feature request). Before writing it, read these, which an agent found on 2026-12-22 (read-only searches):

- [#2640 "How to get the probs?"](https://github.com/ggml-org/whisper.cpp/issues/2640) (closed, Dec 2024). The same question. ggerganov (MEMBER) answered: "The probs are currently not exposed. The API could be updated to expose them by storing them in `whisper_state`." Nobody did. Cite it and propose that shape.
- [#3954](https://github.com/ggml-org/whisper.cpp/issues/3954) (open): reuse the encoder output of the language detection for the first window. Related, not the same: it would remove the second encoder pass that `whisper_full` runs after detecting.
- [#3888](https://github.com/ggml-org/whisper.cpp/issues/3888) / [PR #4077](https://github.com/ggml-org/whisper.cpp/pull/4077) (merged 2026-09-23): `whisper_full`'s own detection now honours `abort_callback`. Not this gap, but it matters for the removal condition below.
- No open issue or PR for exposing the probabilities turned up (`gh search issues` / `gh search prs` on "lang_probs", "language probabilities", "language probability"). Repeat the search before posting.

## What is true (verified against the v1.9.6 source)

The pin is tag `v1.9.6`, commit `96ec4d9823e9d0211944172da35f9f29134af990` (`core/whisper-sys/engine.pin`; `gh api repos/ggml-org/whisper.cpp/commits/v1.9.6` returns that commit). Line numbers are `src/whisper.cpp` and `include/whisper.h` of that commit.

1. `whisper_full_with_state` (the body of `whisper_full`) allocates `std::vector<float> probs(whisper_lang_max_id() + 1, 0.0f)` as a local when the language is `NULL`, empty or `"auto"` or `detect_language` is set (line 7005), passes it to `whisper_lang_auto_detect_internal`, and reads `probs[...]` once, for the `WHISPER_LOG_INFO("%s: auto-detected language: %s (p = %f)\n", ...)` line (line 7022). The vector is destroyed when the block ends.
2. What survives is `state->lang_id`, read through `whisper_full_lang_id` / `whisper_full_lang_id_from_state` (header lines 634 and 637; implementation line 8130: `return state->lang_id;`). There is no getter for a probability.
3. The only public function that returns the probabilities is `whisper_lang_auto_detect` / `whisper_lang_auto_detect_with_state` (header lines 378 and 384, `float * lang_probs`). It needs a mel first (`whisper_pcm_to_mel` or `whisper_set_mel`, header comment) and runs an encoder pass and a one-token decode of its own. A caller that wants both a transcript and the probability therefore has to run detection separately and then call `whisper_full` with the language, or call `whisper_full` and then detect again.
4. `whisper_lang_auto_detect_with_state` passes `nullptr, nullptr` as the abort callback (line 4249), so that separate call cannot be aborted (see the abort draft).
5. Upstream's own server example does the second call: `examples/server/server.cpp` lines 1083 to 1096 call `whisper_lang_auto_detect(ctx, 0, params.n_threads, lang_probs.data())` after the transcription to fill `detected_language_probability` and `language_probabilities` in `verbose_json`. (Checked in the pinned tree and on master, commit `c331e9ca30b539cb5104150cabd654b6d6cd011c`, 2026-12-11.) Master's `whisper_full` still keeps `probs` as a local (checked 2026-12-22: `probs` at line 6995, the log line at 7016).

## Minimal reproduction

The log line is the only place the value appears. This program runs `whisper_full` with `language = "auto"`, prints `whisper_full_lang_id`, and captures the log line. Run on 2026-12-22, `base` model, the repository's 11 s `jfk.wav`, 4 threads, CPU only:

```
whisper_full_lang_id -> 0 (en); the probability is only in the log line: whisper_full_with_state: auto-detected language: en (p = 0.958845)
```

The full program, which also reports abort polls (used by the abort draft), is in [`whispercpp-abort-inside-encoder.md`](whispercpp-abort-inside-encoder.md#reproduction); its `log_cb` and the last `printf` are the relevant part. Build the engine as in that file.

## What our code does about it

- ADR 0007 chose pre-detection because the probability is part of spec 1.0 (`language_probability`): the Native core computes a mel over the first 30 s, calls `whisper_lang_auto_detect`, and passes the detected language to `whisper_full`. The alternative "patch whisper.cpp to keep the language softmax" was rejected as a local engine change against "upstream first".
- `wsp_shim_detect_language`, `core/whisper-sys/shim/shim.cpp` lines 254 to 270 (`whisper_pcm_to_mel` at 263, `whisper_lang_auto_detect` at 264, the probability read at 265).
- Called from `core/whisper-core/src/model.rs` (about lines 250 to 256, through `Context::detect_language` in `core/whisper-core/src/engine.rs`), which checks the run's Timeout and the host's abort hook before and after it because the call has no abort poll.
- Test that guards the trick: `pre_detection_gives_the_same_transcript_as_plain_auto` in `core/whisper-core/tests/library.rs` (ADR 0007: identical on 6 fixtures).
- Cost: detection runs one encoder pass and `whisper_full` encodes the first window again, the same two passes as plain `auto` (the reproduction shows two passes of about 600 ms each for `base`; #3954 is about removing the second).

## Proposed shape

Follow ggerganov's suggestion in #2640: store the probabilities in `whisper_state` when `whisper_full_with_state` detects, and add read accessors next to `whisper_full_lang_id`, for example a function that returns the probability of the detected language and one that copies all `whisper_lang_max_id() + 1` values into a caller's array (mirroring `whisper_lang_auto_detect`'s `float * lang_probs`). Both would return a failure value (a negative number or NaN, the maintainer's choice of convention) when the state did not detect (forced language, `.en` model, no audio). Names and conventions are upstream's to pick; the maintainer should ask, not insist.

No ABI risk worth raising: new functions and a new member of the opaque `whisper_state`. The structs the issue [#3](https://github.com/sussurrante/whisper/issues/3) worries about (`whisper_full_params`, `whisper_context_params`) are untouched.

Offer, only if welcomed and only if the maintainer writes it: a small PR (a member, the store, two accessors, a test with a multilingual model).

## What would let us remove the workaround

The register row's removal condition: the accessors exist in a release we pin. Then the Native core:

- passes `language = "auto"` (or leaves it unset) to `whisper_full` and reads the probability afterwards;
- drops `wsp_shim_detect_language` and the separate mel pass;
- gets the abort polling of `whisper_full`'s own detection (PR #4077) instead of the public call that cannot be aborted.

That is an engine upgrade (ADR 0002), so it needs a core minor with a drift report; the pre-detection = plain auto test above then becomes a test of nothing and is deleted with it.

## What the agent did not verify

- Behaviour on GPU backends, Core ML and other builds: the reproduction is CPU only, Linux x86-64.
- That no private branch or unmerged PR exists for this; only the searches above were done.
