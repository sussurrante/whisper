# laravel/

The Laravel provider: a `laravel/ai` transcription provider over the PHP Whisper SDK, published to Packagist as `sussurrante/whisper-laravel` (provisional name) through a read-only split. Never edit the split repository.

- Mapping, failover and timeout semantics: [#15](https://github.com/sussurrante/whisper/issues/15) and [ADR 0009](../docs/adr/0009-laravel-provider-timeout-and-failover-semantics.md).
- It builds the SDK's `Config` from `config/ai.php` and holds no model or decoding logic of its own.
- Format with Pint (`composer format`), syntax-lint with `composer lint`, from `laravel/`. Anything worked around in `laravel/ai` gets a row in [`docs/upstream.md`](../docs/upstream.md); never post to the `laravel/ai` tracker, draft into a file.

## Layout and tests (#46)

- `WhisperServiceProvider` registers `Ai::extend('whisper', ...)` (the closure is rebound to `AiManager`: it must not use `$this` or `self::`; a `static` closure cannot be rebound on Laravel 12), merges `config/whisper.php`, binds one SDK `Whisper` to `Transcriber`, and listens for `WorkerStarting` (queue and Octane) and `ProviderFailedOver`. `WhisperProvider` is thin; `WhisperGateway` holds all the mapping and depends only on a `Transcriber`; `Failover` holds ADR 0009's two lists.
- `composer.json` lists `../php` as a path repository (version pinned to `1.0.0`) so the package resolves in the monorepo; Packagist ignores a dependency's `repositories`.
- `composer test` runs PHPUnit: `unit` (gateway against `FakeTranscriber`) and `feature` (Testbench). The real core is exercised by `.github/scripts/laravel-success-bar.sh` (CI `laravel.yml`): a fresh Laravel app, both adapters, each target; run it locally with `CORE_DIR=target/debug` after `cargo build -p sussurrante-whisper-cdylib -p sussurrante-whisper-cli -p xtask -p sussurrante-whisper-conformance --bin mirror`.
- Artisan commands: `whisper:install` (#46); `whisper:models`, `whisper:transcribe` and `whisper:doctor` (#47). `Doctor\Doctor::evaluate(Facts)` holds every rule and is unit-tested; `Doctor\HostFacts` is the seam (the container binds `WhisperHostFacts`, tests bind their own); `Doctor\ProbeRunner` transcribes one second of silence because the effective thread count and the available cores exist only in a transcription's Diagnostics. `Doctor\ModelMemory` embeds #37's measured figures (update it when a model is measured; unmeasured ids are information, never a guess). `CoreState::Unpinned` is a doctor failure: nothing can verify the core. The real core is exercised by the success-bar script (install, models, transcribe, doctor, doctor under `OMP_THREAD_LIMIT=1`).
- **Declared floors are the tested ones (#46).** CI's lowest leg resolves laravel/ai 1.3.0, laravel/framework 12.77 and Testbench 10.0, so the constraints are `laravel/ai ^1.3` and `illuminate/* ^12.77|^13.0` (this supersedes #15 Q24's `^12.18`, which only guaranteed `WorkerStarting`). The success bar runs on the newest `laravel/laravel` only.
