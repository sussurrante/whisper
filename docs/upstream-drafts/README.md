# Upstream report drafts (#51)

Nothing here has been posted. An agent drafted these from the pinned sources and our code; the maintainer rewrites each one in their own words, repeats the checks they care about, and posts it (ADR 0001, ADR 0011, hard rule 5). After posting, replace the "not yet reported (draft: ...)" cell of the report's row in [`../upstream.md`](../upstream.md) with the issue link.

| Draft | Post to | Register row | Posting notes |
|---|---|---|---|
| [`whispercpp-language-probabilities.md`](whispercpp-language-probabilities.md) | ggml-org/whisper.cpp, issue (feature request) | "`whisper_full` discards the language softmax" | whisper.cpp forbids AI-written reports: the file is an evidence pack. Cite #2640. |
| [`whispercpp-abort-inside-encoder.md`](whispercpp-abort-inside-encoder.md) | ggml-org/whisper.cpp: a comment on #3718 (closed as stale) or a new issue linking it | "`whisper_full` polls the abort callback only after a whole encoder pass" | Same policy. #3888 / PR #4077 already fixed the detection half inside `whisper_full`. |
| [`laravel-ai-nullable-transcription-timeout.md`](laravel-ai-nullable-transcription-timeout.md) | laravel/ai, issue; then a small PR if welcomed | "laravel/ai's transcription request timeout is a non-nullable `int`" | Shape A (nullable at the builder) is chosen; B stays as the alternative. |
| [`laravel-ai-transcription-response-language.md`](laravel-ai-transcription-response-language.md) | laravel/ai, issue; then a small PR if welcomed | "`TranscriptionResponse` has no field for the detected language" | Our subclass no longer collides with a future field (fixed 2026-12-22); the draft says how. |
| [`laravel-docs-ai-extend.md`](laravel-docs-ai-extend.md) | laravel/docs has issues disabled: a laravel/ai issue, or a docs PR | "`Ai::extend` runs the creator through `MultipleInstanceManager`" | Closure-binding note is framework behaviour; no separate framework report. |

Suggested order: the two whisper.cpp drafts first (the engine pin is the long pole), then the laravel/ai ones. Re-run the "prior art" searches in each draft before posting: they were done on 2026-12-22.

How the claims were checked: each draft lists what was verified and how, and what was not. The reproductions are inline (a C++ program against the v1.9.6 static libraries; PHP scripts against laravel/ai 1.3.0 and 1.7.0). The scratch installs were deleted afterwards, so rebuild from the commands in each file.

## Maintainer notes (2026-12-22)

`maintainer-notes/` holds the checked facts, prior art and example text prepared for the maintainer. They are source material, not text to post: Laravel's contribution guide rejects AI-generated issue and PR descriptions, and whisper.cpp forbids AI-written reports. The maintainer writes each one in their own words. Nothing has been posted.
