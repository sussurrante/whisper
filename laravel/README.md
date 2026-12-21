# Whisper for laravel/ai

The Laravel provider: local Whisper transcription for [`laravel/ai`](https://github.com/laravel/ai), over the [PHP Whisper SDK](../php). Nothing leaves the machine and there is no API key.

```bash
composer require sussurrante/whisper-laravel
php artisan whisper:install
```

```php
use Laravel\Ai\Transcription;

$response = Transcription::fromStorage('x.mp3')->generate(provider: 'whisper');

$response->text;
$response->language ?? null;   // 'en'; see Failover
$response->languageProbability;
$response->transcript;         // the SDK's Transcript: segments in ms, Diagnostics
```

No `config/ai.php` edit is needed: `laravel/ai` falls back to `['driver' => 'whisper']` for the name `whisper`. `whisper:install` fetches the verified Native core and the default model into `storage/whisper` (idempotent; `--model=small` adds models; `--force` re-verifies the models first and fetches again any that fail).

## Configuration

`php artisan vendor:publish --tag=whisper-config` publishes `config/whisper.php`, whose settings all read `WHISPER_*` environment variables: `adapter` (`auto`, `ffi`, `process`), `cache_root` (default `storage/whisper`), `core_dir`, `ffmpeg`, `threads`, `timeout`, `model`, `preload`, `log_channel`, and `mirror`, `hf_endpoint`, `hf_token`, `offline` (so they survive `config:cache`).

A `config/ai.php` provider entry with `'driver' => 'whisper'` may override only `models.transcription.default`, `threads` and `timeout`. The model is, in order: the `model:` argument (an id, or a path if it contains `/`), the entry's `models.transcription.default`, `whisper.model`, the registry default.

`->language('it')` passes through (`'auto'` detects). `->withProviderOptions([...])` accepts `prompt` and `threads`; any other key is `invalid_options`. Options given as an array go to every provider of a failover list, so for a list pass a closure: `->withProviderOptions(fn (Provider $p) => $p instanceof WhisperProvider ? ['prompt' => '...'] : [...])`.

## Timeouts

`laravel/ai` always passes a request timeout and defaults it to 30, so **a request timeout of 30 counts as unset** (an explicit `->timeout(30)` is lost until laravel/ai makes it nullable). Otherwise the Timeout is: the request timeout, then the provider entry's `timeout`, then `whisper.timeout` (default none: the queue job's `timeout` is the guard). Under the FFI adapter a Timeout is best effort (it can wait for one encoder pass); under the process adapter it is a hard kill ([ADR 0009](../docs/adr/0009-laravel-provider-timeout-and-failover-semantics.md)).

## Failover

A failure that is about this provider's environment or abilities fails over (and is logged at `warning`): the Native core and model groups, `audio_unsupported`, `timeout`, `core_crashed`, `inference_failed`, `internal`, and `diarize(true)` (`UnsupportedFeature`, category `invalid_options`). They arrive as `WhisperUnavailable`, which keeps `category()` and `getPrevious()`. The usage group, `audio_unreadable`, `audio_corrupt`, `decoder_failed` and `aborted` are rethrown unchanged. Catch `WhisperException` and check `category()`: `catch (ModelException)` misses `model_missing`, which arrives wrapped.

The response of another provider has no `language`: read `$response->language ?? null`.

## Queues and Octane

One `Whisper` per process is bound to `Transcriber`; it holds the loaded model. `'preload' => true` (`WHISPER_PRELOAD`) loads `whisper.model` when a queue worker or an Octane worker starts, never under FPM. A worker that swaps models logs it once at `info`; give each model its own queue.

## Testing

```php
Transcription::fake([WhisperTranscriptionResponse::fake('Hello', language: 'en')]);

$fake = Whisper::fake()->queue(new Transcript(...));   // laravel/ai's real path and this package's mapping run, with no native code
$fake->assertTranscribed(fn (Audio $a, array $options) => $options['language'] === 'it');
```

`Whisper` is `Sussurrante\Whisper\Laravel\Facades\Whisper`.
