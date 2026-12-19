# laravel/

The Laravel provider: a `laravel/ai` transcription provider over the PHP Whisper SDK, published to Packagist as `sussurrante/whisper-laravel` (provisional name) through a read-only split. Never edit the split repository.

- Mapping, failover and timeout semantics: [#15](https://github.com/sussurrante/whisper/issues/15) and [ADR 0009](../docs/adr/0009-laravel-provider-timeout-and-failover-semantics.md).
- It builds the SDK's `Config` from `config/ai.php` and holds no model or decoding logic of its own.
- Format with Pint (`composer format`), syntax-lint with `composer lint`, from `laravel/`. Anything worked around in `laravel/ai` gets a row in [`docs/upstream-gaps.md`](../docs/upstream-gaps.md); never post to the `laravel/ai` tracker, draft into a file.
