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

## Artisan commands

| Command | What it does |
|---|---|
| `whisper:install {--model=*} {--force}` | The Native core and the default model (see above). |
| `whisper:models {--prune}` | Lists every registry model as `present`, `missing` or `stale`, with its file; `--prune` removes the stale files. Downloads nothing. |
| `whisper:transcribe {file} {--model=} {--language=} {--provider=whisper} {--json}` | Transcribes one file through `Transcription::fromPath()->generate()`. `--json` prints the Transcript; `-v` adds the Diagnostics. Exits 1 with the error category on a failure. |
| `whisper:doctor {--json} {--no-probe} {--queue=}` | Checks the host and sizes the queue; exits 1 on a failure, 0 otherwise (warnings included). |

`whisper:doctor` **fails** (exit 1) when the Native core is not installed, does not verify, or cannot be verified (a checkout with no pin file); the host has no Native core target (`platform_unsupported`, `cpu_unsupported`); the configured model is missing (`whisper.model`, and the `models.transcription.default` of each `driver => whisper` entry in `config/ai.php`); the cache root is not writable; the test transcription fails; or `auto` finds no adapter that can work. It **warns** when `retry_after` is not above the job timeout, when threads x workers exceed the available cores, when there is no ffmpeg, when the memory available is below what the model needs for every worker, when `adapter` is `ffi` but this PHP cannot use FFI (or only the CLI can: `ffi.enable=preload`), and when the effective thread count is below the requested one. It **informs** about the adapter `auto` would pick and why, the default Timeout, the target and versions.

- **Not checked yet: the job timeout against an expected transcription time.** No per-model transcription-time measurements exist, so doctor prints an info line instead of a warning and invents no timing. Time your own audio with `whisper:transcribe FILE -v`.
- **Per-entry `threads` overrides are not read.** The threads check uses `whisper.threads` (else the default `min(4, available cores)`), not a `threads` set on a `config/ai.php` entry.
- **`--json`** maps information checks to `ok`: each check's `status` is `ok`, `warn` or `fail`.
- **One-second test transcription.** The effective thread count and the available cores are in the Diagnostics of a transcription only, so doctor transcribes a second of silence, which **loads the configured model into the doctor process** (about 3.9 GB for `large-v3`); `--no-probe` avoids that. Anything that throws during the probe, a failing release included, is reported as a failed probe (exit 1). If `OMP_THREAD_LIMIT`, `KMP_ALL_THREADS`, `KMP_DEVICE_THREAD_LIMIT`, `OMP_DYNAMIC` or `OMP_MAX_ACTIVE_LEVELS` cap the team, the Transcript follows the lower count, and doctor warns and names them. It reads the environment of *its own process*: a queue worker, Octane or FPM may have another.
- **Workers and job timeouts** are visible only in Horizon's config (`horizon.defaults` and `horizon.environments`; `--queue=transcribe` counts the supervisors serving that queue). A plain `queue:work` has them on its command line, which doctor cannot read.
- **Memory** uses the measured resident size of a loaded model after its first call ([#37](../docs/measurements/37/README.md)): `tiny` 177 MB, `base` 284 MB, `small` 752 MB, `medium` 2076 MB, `large-v3-turbo` 1811 MB, `large-v3` 3914 MB, per worker, plus about 0.4 GB per hour of audio. Other models (quantised, `.en`, `large-v1`, `large-v2`, a path) were not measured, so doctor does not compare them.
- **It can't see FPM's php.ini** (`ffi.enable`, `disable_functions`, `memory_limit`) or the environment of FPM, Octane and queue workers: it runs in the command line.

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
