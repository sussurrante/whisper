---
status: accepted (2026-12-19, ticket 19)
---

# Output semantics: detect the language in a separate pass, and filter annotation-only segments instead of suppressing non-speech tokens

Spec 1.0 promises the detected language *with its probability*, but whisper.cpp throws away the language softmax inside `whisper_full` and keeps only the argmax. So when no language is given, the Native core computes a mel over the first 30 s only, runs `whisper_lang_auto_detect` on it, and passes the detected language to `whisper_full` explicitly. Detection is one encoder pass either way, so this costs about the same as plain auto, and it needs no engine patch. Measured on `base` with 6 fixtures (a 3-minute English file plus en, de, fr, zh and ja clips), the transcripts were byte-identical to plain auto and the cost was within noise (+0.4 s on the 3-minute file, one run each). The engine is left at `suppress_nst` off. The Native core drops any segment whose whole trimmed text is a single bracketed annotation (`[…]`, `(…)`) or only `♪`/`♫`, so silence yields an empty transcript instead of `"[BLANK_AUDIO]"`. Inline annotations inside speech are kept.

## Considered options

- **`suppress_nst` on (openai-whisper's default):** clean on silence, but measured on the 3-minute fixture it removed every ASCII `"`, changed the wording in about 17 places, and made the model emit a literal U+FFFD where a quote had been.
- **Pass annotations through verbatim:** faithful, but every silent upload reads `[BLANK_AUDIO]`, unlike cloud providers that a `laravel/ai` user may fail over to.
- **Patch whisper.cpp to keep the language softmax:** a local engine patch, against "upstream first". Report the missing getter upstream instead.
- **Drop the probability from spec 1.0:** loses a field the v1 scope promised.

## Consequences

- `language_probability` is non-null only when the SDK actually detected the language. It's null for a forced language, for `.en` models (where auto-detect returns junk and is never run), and for zero-length audio.
- The pre-detection mel must cover only the first 30 s. A whole-file mel would be computed twice, since `whisper_full` recomputes it.
- The Native core's own tests keep a pre-detection = plain auto case (observed identical on 6 fixtures), so an engine bump that breaks this is caught. (Moved there from the conformance suite by ticket 12; ADR 0008.)
- Diagnostics count the dropped segments (`filtered_segments`). Turning the filter off later is a new option, not a breaking change. Changing the default is a spec major.
- Hallucinations on noise (such as `ご視聴ありがとうございました`) are untouched. VAD (1.x) is the remedy.
