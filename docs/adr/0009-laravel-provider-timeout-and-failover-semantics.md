---
status: accepted (2026-12-19, ticket 15)
---

# The Laravel provider treats laravel/ai's 30 s timeout as unset, and fails over by error category through a wrapper

laravel/ai's transcription contracts were built for HTTP providers, and two of them don't fit local inference. First, the request timeout is a non-nullable `int` that defaults to 30 and is always passed, so a provider can't tell `->timeout(30)` from no call at all. Honouring it would cut off any recording that takes longer than 30 s to transcribe. So the Laravel provider honours any request timeout other than 30, and treats 30 as unset, falling back to the provider entry's `timeout`, then the `whisper.timeout` config (default `null`, where the queue job timeout is the guard). Second, laravel/ai fails over only on exceptions implementing its `FailoverableException` interface. The provider sorts SDK errors by category, not by group: an error fails over when it is about this provider's environment or abilities (the Native core and model groups, `audio_unsupported`, `timeout`, `core_crashed`, `inference_failed`, `internal`). It doesn't fail over when the error is about the request or the bytes (usage group, `audio_unreadable`, `audio_corrupt`, `decoder_failed`, `aborted`). Failoverable errors are wrapped in `WhisperUnavailable`, which implements both `FailoverableException` and the SDK's `WhisperException` and keeps the category and the original as `getPrevious()`. Non-failoverable errors are rethrown unchanged. `diarize(true)` has no SDK counterpart, so it raises the provider-only `UnsupportedFeature`, which extends the SDK's `InvalidUsage` (category `invalid_options`) and is also failoverable: the one usage-group error that fails over.


The model-management group (`download_failed`, `verification_failed`, `insufficient_disk_space`, `offline`, `cache_unusable`) is in neither list. It comes from `models()->download()`, not from a transcription (loading never downloads), so the provider rethrows it unchanged; the one that could arise on a call is `cache_unusable` (cache-root resolution), which the provider's explicit cache root avoids (#46).

## Considered options

- **Always ignore the request timeout:** predictable, but `->timeout(120)` would silently do nothing.
- **Always honour it:** breaks long recordings by default, which the v1 scope rejected.
- **A `timeout` provider option instead:** works, but users would have to learn a second knob for something laravel/ai already has a method for.
- **No failover for misconfiguration (missing model, unsupported format):** surfaces mistakes, but defeats the reason anyone configures failover to a cloud provider. Every failover is logged at `warning` instead.
- **Making the SDK's exception classes failoverable:** the SDK is framework-agnostic and must not depend on laravel/ai, and one group (audio) needs both outcomes.

## Consequences

- An explicit `->timeout(30)` is lost until upstream makes the timeout nullable. Then any non-null value is honoured, which is a behaviour change documented in the provider's changelog.
- In the Laravel provider, `catch (ModelException $e)` misses `model_missing`, because it arrives wrapped. Code should catch `WhisperException` and check `category()`. The docs say so.
- With a single provider, laravel/ai still fires `ProviderFailedOver` and then rethrows the wrapper, so callers always see `WhisperUnavailable` for those categories.
- Changing which categories fail over changes behaviour for anyone with a failover list, so it's a major version change for the Laravel provider.
