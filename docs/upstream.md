# Upstream gap register

Every workaround for an _upstream gap_ (see [`CONTEXT.md`](../CONTEXT.md)) gets one row here, in the same change that adds the workaround. Drafts of upstream reports live in `docs/upstream-drafts/`; the maintainer posts them (ADR 0001, ADR 0011).

| Gap | Upstream | Workaround (where) | Remove when |
|---|---|---|---|
| `whisper_full_params` and `whisper_context_params` are by-value structs that grow mid-struct with no SOVERSION bump | [#3](https://github.com/sussurrante/whisper/issues/3), ADR 0002; not yet reported | The C shim (`core/whisper-sys/shim/shim.c`) alone builds them, assigns every field and `_Static_assert`s their sizes; the engine is pinned to a source commit (`core/whisper-sys/engine.pin`) asserted at build time (#32) | Upstream offers a stable, versioned params API |
| `whisper_full` discards the language softmax and keeps only the argmax, so spec 1.0's `language_probability` can't be read | ADR 0007; not yet reported | Language pre-detection: `whisper_pcm_to_mel` over the first 30 s plus `whisper_lang_auto_detect`, then the detected language is passed to `whisper_full` (`wsp_shim_detect_language`, #32) | Upstream exposes the detected language's probability after `whisper_full` |
| A tag build reports `whisper_version()` as `<x.y.z>-dev` unless `WHISPER_BUILD_IS_DEV=OFF`, and the string never identifies a commit | [#13](https://github.com/sussurrante/whisper/issues/13); not yet reported | The pin is the source commit, asserted by `core/whisper-sys/build.rs`, which also builds with `WHISPER_BUILD_IS_DEV=OFF` (#32) | The engine's version string identifies the commit it was built from |
