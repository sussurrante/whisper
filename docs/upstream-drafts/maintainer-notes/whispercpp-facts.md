# whisper.cpp: fact sheet for the maintainer (two reports)

Not a report. ggml-org/whisper.cpp's `CONTRIBUTING.md` (AI Usage Policy, item 4) says it is "strictly prohibited to use AI to write your posts for you (bug reports, feature requests, pull request descriptions, ...)", and `AGENTS.md` asks for short, direct, human communication and for searching existing issues first. So: write each report yourself, short, in your own words. Nothing here is meant to be pasted. There is no issue template (`.github` holds only `actions` and `workflows`). Repeat the source checks you care about; line numbers below were re-read today (2026-12-22).

Sources compared: tag `v1.9.6` = `96ec4d9823e9d0211944172da35f9f29134af990` (our pin) and `master` = `c331e9ca30b539cb5104150cabd654b6d6cd011c` (2026-12-11). All files are `src/whisper.cpp` / `include/whisper.h` unless noted. Format: v1.9.6 line / master line.

---

## Report 1: the language probabilities are computed and thrown away

**The gap, in one sentence.** `whisper_full` runs language detection when the language is unset/`"auto"`, computes the softmax over all languages, writes one line to the log, and discards it; no public function returns it after `whisper_full`.

**Verified facts**
- In `whisper_full_with_state`, when `params.language` is null, empty, `"auto"` or `detect_language` is set, a local `std::vector<float> probs(whisper_lang_max_id() + 1, 0.0f)` is created (7005 / 6995) and filled by `whisper_lang_auto_detect_internal(...)` (7014 / 7008).
- The only read of `probs` is the log line `"%s: auto-detected language: %s (p = %f)"` (7022 / 7016). The vector dies at the end of the block.
- What survives: `state->lang_id`, returned by `whisper_full_lang_id_from_state` / `whisper_full_lang_id` (impl 8129-8130 / 8131-8132; header 634, 637 / 638, 641). No probability getter exists in the header on either version.
- The only public way to get probabilities is `whisper_lang_auto_detect` / `whisper_lang_auto_detect_with_state` (header 378, 384 / 382, 388; `float * lang_probs`). It needs a mel already computed and runs its own encoder pass plus a one-token decode. So a caller who wants both transcript and probability runs detection separately and then `whisper_full` again (a second encoder pass for the first window; this is the cost #3954 is about).
- `whisper_lang_auto_detect_with_state` passes `nullptr, nullptr` as abort callback (4249 / 4251), so that call cannot be aborted.
- Upstream's own server does exactly that second call: `examples/server/server.cpp` 1083-1096, identical on both versions (`whisper_lang_auto_detect(ctx, 0, ...)` after transcription, to fill `detected_language_probability` and `language_probabilities` in `verbose_json`).
- Master delta worth knowing: `whisper_full_with_state` now detects at `lang_offset_ms` derived from `params.offset_ms` (6995-7008 on master), while the server's separate call still uses offset 0. Not the topic, but it means "detect again later" can disagree with what `whisper_full` detected.

**Repro summary.** Run `whisper_full` with `language = "auto"` on a 16 kHz mono WAV (11 s JFK clip, `base` model, CPU, 4 threads), call `whisper_full_lang_id` (gives 0 / `en`), install a `whisper_log_set` callback: the probability appears only in the log line (`p = 0.958845`). Full program: `docs/upstream-drafts/whispercpp-abort-inside-encoder.md` in the sussurrante/whisper repo (it serves both reports). Measured by an earlier agent run on 2026-12-22; I did not re-run it today, only re-read the source.

**Existing threads**
- #2640 "How to get the probs?" (closed completed, Dec 2024). ggerganov (MEMBER): "The probs are currently not exposed. The API could be updated to expose them by storing them in `whisper_state`." Nobody did it. **This is the design already blessed; a new issue should cite it.**
- #3954 (open, stale-marked, active again: comment 2026-12-15 with M4 Pro numbers): reuse the language-detection encoder output for the first window. Related (it would remove the second pass) but a different change; a probability accessor does not depend on it.
- #3888 / PR #4077 (merged 2026-09-23): `whisper_full`'s own detection now honours `abort_callback`. Not this gap.
- #3936 (merged): `encoder_begin_callback` on the detection path.
- #1996 "return language code with transcription" (closed stale) and #3603 (closed): about the server's JSON output, not the C API.
- No open issue or PR for exposing probabilities after `whisper_full` (searched issues and PRs for "lang_probs", "language probabilities", "language probability", "detected language", "whisper_full_lang", "probs", today).

**What would be new:** a concrete request for #2640's suggestion (store in `whisper_state`, read through accessors next to `whisper_full_lang_id`), with the use case (get transcript and probability in one pass, without a separate public detection call that cannot be aborted). **Not claimed by me:** the exact API names, error convention, behaviour on GPU/Core ML (repro is CPU only, Linux x86-64).

---

## Report 2: `abort_callback` is polled only after a whole encoder pass / decoder step

**The gap, in one sentence.** The abort callback is asked once at the end of `whisper_encode_internal` and once at the end of each `whisper_decode_internal`, never during a pass, so a cancel waits for the pass (about 0.6 s for `base`, tens of seconds for large models).

**Verified facts**
- `ggml_graph_compute_helper` has two overloads. The `ggml_cgraph *` one (150-170 / 150-170) takes an abort callback and installs it with `ggml_backend_set_abort_callback` (159-162). The `ggml_backend_sched_t` one (172-193) has no abort parameter and never installs one.
- Every graph computation in the encoder (conv 2451 / 2453, encoder 2495 / 2497, cross 2511 / 2513) and decoder (3008 / 3010) uses the `sched` overload. The callback overload is called only in the matmul benchmark (8620, 8625 / 8646, 8651) with `nullptr, nullptr`. (The VAD graph, 5330 / 5332, also uses the `sched` overload.)
- `whisper_encode_internal` and `whisper_decode_internal` receive `abort_callback` and use it once each, as the last statement: `return !(abort_callback && abort_callback(abort_callback_data));` (2519 and 3041 / 2521 and 3043).
- ggml's CPU backend can poll per graph node (`ggml/src/ggml-cpu/ggml-cpu.c` 3159-3160 / 3307-3308; the callback comes from the backend context, `ggml-cpu.cpp` 186-187, set by `ggml_backend_cpu_set_abort_callback`, 272). whisper.cpp never sets it on the scheduler's backends, so for `whisper_full` that per-node check never fires. (Read from source, not run.)
- The header comment on the params says `// called each time before ggml computation starts` (`whisper.h` 573 / 577), but the implementation asks after the computation.
- Detection inside `whisper_full` is now polled (PR #4077, `whisper_lang_auto_detect_internal` receives `params.abort_callback`, 7014 / 7008), but only at the end of its encoder pass and its one-token decode, so the same gap applies. Public `whisper_lang_auto_detect*` has no abort at all (see Report 1).

**Repro summary (earlier agent run, 2026-12-22, Intel Core Ultra 7 155H, 4 threads, CPU, OpenMP off; not re-run today).** `whisper_full` with `language = "auto"`, `base`, 11 s clip, callback that logs time per call and returns false: 33 calls. Calls 1 and 2 (end of detection encoder, end of detection decode) at 681 and 686 ms; call 3 (end of first transcription encoder) at 1355 ms, i.e. a 669 ms gap with no poll between; afterwards one poll per about 5 ms (decoder steps). Three more runs gave gaps of 609, 603, 576 ms. With the callback returning true on its first call, `whisper_full` returned `-3` after 588 ms (the whole detection pass). Earlier, noisier measurements: longest gap 1.5 to 1.8 s for `base` and 37 to 45 s for `large-v3-turbo` on a contended machine (n = 2). The maintainer should re-measure on a machine they control before quoting any number.

**Existing threads**
- **#3718** "abort_callback and encoder_begin_callback do not interrupt mid-computation (mid-transcription)": same root cause, same proposed fix (forward the callback into `ggml_graph_compute_helper`). Opened 2026-03-24; closed NOT_PLANNED 2026-09-07 by the stale bot (label `stale`, no maintainer reply, no PR). A contributor (Digipom, 2026-09-14) asked to reopen it: "Forwarding the abort callback to ggml_graph_compute_helper lets us cancel it immediately ... a really big difference on slower devices." No answer.
- #3799 "Support cancellation/abort for whisper.android transcription": same need, closed stale 2026-09-06, no discussion.
- #3888 / PR #4077: the detection half, merged. A commenter (renvins, 2026-09-20) wrote they were "working on the other `abort_callback` half"; no PR for it exists (open PRs searched for "abort", "abort_callback", "cancel", "interrupt": only #3909, an `addon.node` AbortSignal binding).
- #3936 (merged), `encoder_begin_callback` on the detection path.

**What would be new** (beyond #3718, which the stale bot closed): the measured poll gap with the poll times above; the source finding that the `sched` overload never installs the callback although the CPU backend could poll per node (items 1, 2 and 4); the mismatch with the header comment; and a note that PR #4077 fixed only where the callback is passed, not when it is asked. Likely best form: a short comment on #3718 asking to reopen, or a fresh short issue linking it. Your call; a comment that adds numbers and the source finding is more than the existing thread has.

**Not verified by me, and not claimed:** that installing the callback on each scheduler backend works on GPU backends (what an abort inside a split leaves the scheduler in is an open question for upstream); that the per-node poll fires once the callback is set (reasoning from source). I did not try the change on any backend.

---

## Posting notes
- Search again right before posting: `gh search issues`/`gh search prs --repo ggml-org/whisper.cpp` on "abort_callback", "lang_probs", "language probabilit". The stale bot has been closing old issues in bulk (Sept 2026), so an old thread being closed does not mean it was rejected.
- If you offer a PR, whisper.cpp requires that you write the code and the PR description yourself and disclose any AI use; new contributors are limited to one open PR.
- After posting, put the link into the matching row of `docs/upstream.md`.
