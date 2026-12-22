# Whisper for laravel/ai

The Laravel provider: local Whisper transcription for [`laravel/ai`](https://github.com/laravel/ai), over the [PHP Whisper SDK](https://github.com/sussurrante/whisper/blob/main/php/README.md). Nothing leaves the machine and there is no API key.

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

**Nothing is released yet**: there is no Native core release, so `whisper:install` has nothing to fetch until the first one (see the [PHP README](https://github.com/sussurrante/whisper/blob/main/php/README.md)). Requires PHP `^8.3`, `laravel/ai` `^1.3` and Laravel (`illuminate/*`) `^12.77` or `^13.0`; the environments and targets the project stands behind are in the [support matrix](https://github.com/sussurrante/whisper/blob/main/docs/support-matrix.md). The Native core is Linux x86-64, Linux arm64 and macOS arm64 only.

No `config/ai.php` edit is needed: `laravel/ai` falls back to `['driver' => 'whisper']` for the name `whisper`. `whisper:install` fetches the verified Native core and the default model into `storage/whisper` (idempotent; `--model=small` adds models; `--force` re-verifies the models first and fetches again any that fail).

## Artisan commands

| Command | What it does |
|---|---|
| `whisper:install {--model=*} {--force}` | The Native core and the default model (see above). |
| `whisper:models {--prune}` | Lists every registry model as `present`, `missing` or `stale`, with its file; `--prune` removes the stale files. Downloads nothing. |
| `whisper:transcribe {file} {--model=} {--language=} {--provider=whisper} {--json}` | Transcribes one file through `Transcription::fromPath()->generate()`. `--json` prints the Transcript; `-v` adds the Diagnostics. Exits 1 with the error category on a failure. |
| `whisper:doctor {--json} {--no-probe} {--queue=}` | Checks the host and sizes the queue; exits 1 on a failure, 0 otherwise (warnings included). |

`whisper:doctor` **fails** (exit 1) when the Native core is not installed, does not verify, or cannot be verified (a checkout with no pin file); the host has no Native core target (`platform_unsupported`, `cpu_unsupported`); the configured model is missing (`whisper.model`, and the `models.transcription.default` of each `driver => whisper` entry in `config/ai.php`); the cache root is not writable; the test transcription fails; or `auto` finds no adapter that can work. It **warns** when `retry_after` is not above the job timeout, when threads x workers exceed the available cores, when there is no ffmpeg, when the memory available is below what the model needs for every worker, when `adapter` is `ffi` but this PHP cannot use FFI (or only the CLI can: `ffi.enable=preload`), and when the effective thread count is below the requested one. It **informs** about the adapter `auto` would pick and why, the default Timeout, the target and versions.

- **Not checked yet: the job timeout against an expected transcription time.** No per-model transcription-time measurements exist, so doctor prints an info line instead of a warning and invents no timing. That is the decided plan: a warning arrives in a minor release, after the benchmark's figures are published. Time your own audio with `whisper:transcribe FILE -v`.
- **Per-entry `threads` overrides are not read.** The threads check uses `whisper.threads` (else the default `min(4, available cores)`), not a `threads` set on a `config/ai.php` entry.
- **`--json`** maps information checks to `ok`: each check's `status` is `ok`, `warn` or `fail`.
- **One-second test transcription.** The effective thread count and the available cores are in the Diagnostics of a transcription only, so doctor transcribes a second of silence, which **loads the configured model into the doctor process** (3914 MiB resident for `large-v3` after its first call); `--no-probe` avoids that. Anything that throws during the probe, a failing release included, is reported as a failed probe (exit 1). If `OMP_THREAD_LIMIT`, `KMP_ALL_THREADS`, `KMP_DEVICE_THREAD_LIMIT`, `OMP_DYNAMIC` or `OMP_MAX_ACTIVE_LEVELS` cap the team, the Transcript follows the lower count, and doctor warns and names them. It reads the environment of *its own process*: a queue worker, Octane or FPM may have another.
- **Workers and job timeouts** are visible only in Horizon's config (`horizon.defaults` and `horizon.environments`; `--queue=transcribe` counts the supervisors serving that queue). A plain `queue:work` has them on its command line, which doctor cannot read.
- **Memory** uses the measured resident size of a loaded model after its first call ([#37](https://github.com/sussurrante/whisper/blob/main/docs/measurements/37/README.md)): `tiny` 177 MiB, `base` 284 MiB, `small` 752 MiB, `medium` 2076 MiB, `large-v3-turbo` 1811 MiB, `large-v3` 3914 MiB, per worker (one sample each, GitHub Actions 4-vCPU Linux x86-64 runner, whisper.cpp v1.9.6 `96ec4d98`, an 11 s clip). Long audio adds to that: doctor prints a note saying so and no number, because none is measured for the shipped core ([operations guide](https://github.com/sussurrante/whisper/blob/main/docs/operations.md#worker-sizing)). Other models (quantised, `.en`, `large-v1`, `large-v2`, a path) were not measured, so doctor does not compare them.
- **It can't see FPM's php.ini** (`ffi.enable`, `disable_functions`, `memory_limit`) or the environment of FPM, Octane and queue workers: it runs in the command line.

## Configuration

`php artisan vendor:publish --tag=whisper-config` publishes `config/whisper.php`. Every setting reads an environment variable, so a `config:cache` keeps them.

| Key | Environment variable | Default | What it does |
|---|---|---|---|
| `adapter` | `WHISPER_ADAPTER` | `auto` | `auto` (the FFI adapter where PHP can use FFI and the Native core loads, else the process adapter), `ffi` or `process`. See [Choosing an adapter](#choosing-an-adapter). |
| `cache_root` | `WHISPER_CACHE_ROOT` | `storage/whisper` | Where the Native core and the models live. |
| `core_dir` | `WHISPER_CORE_DIR` | the cache root | A pre-built Native core directory (the unpacked shared archive), checked against the pin file like an install. |
| `ffmpeg` | `WHISPER_FFMPEG` | auto-detect | The external decoder: unset is auto-detect, `false` never uses it, a path names it. Only needed for formats outside WAV, MP3, FLAC and OGG/Vorbis. |
| `threads` | `WHISPER_THREADS` | the Native core's choice, `min(4, available cores)` | Default thread count per transcription. |
| `timeout` | `WHISPER_TIMEOUT` | none | Default Timeout in seconds; with none, the queue job's `timeout` is the guard. See [Timeouts](#timeouts). |
| `model` | `WHISPER_MODEL` | the registry default, `base` | The default model: a model ID, or a path (anything containing `/`). |
| `preload` | `WHISPER_PRELOAD` | `false` | Load `model` when a queue worker or an Octane worker starts; never under FPM. |
| `log_channel` | `WHISPER_LOG_CHANNEL` | the default channel | Where warnings, failovers and model swaps are logged. |
| `mirror` | `WHISPER_MIRROR` | `https://github.com` | The base URL the Native core archive is fetched from. |
| `hf_endpoint`, `hf_token`, `offline` | `HF_ENDPOINT`, `HF_TOKEN`, `HF_HUB_OFFLINE` | Hugging Face | Where models are downloaded from, the token for it, and whether to refuse any download. |

A `config/ai.php` provider entry with `'driver' => 'whisper'` may override only `models.transcription.default`, `threads` and `timeout`. The model is, in order: the `model:` argument (an ID, or a path if it contains `/`), the entry's `models.transcription.default`, `whisper.model`, the registry default.

`->language('it')` passes through (`'auto'` detects). `->withProviderOptions([...])` accepts `prompt` and `threads`; any other key is `invalid_options`. Options given as an array go to every provider of a failover list, so for a list pass a closure: `->withProviderOptions(fn (Provider $p) => $p instanceof WhisperProvider ? ['prompt' => '...'] : [...])`.

## Deployment

Nothing is fetched while a transcription runs: the Native core and the models are installed first, by `whisper:install`, and a transcription whose model or core is missing fails with a typed error (`model_missing`, `core_not_installed`).

- **Run `php artisan whisper:install` on every deploy**, after `composer install` and before the workers restart. It is idempotent: it fetches only what is missing or fails verification. On Forge, put it in the deploy script.
- **Restart the queue workers after a deploy** (`php artisan queue:restart`, or `horizon:terminate`): a worker holds the Native core and a Loaded model, and keeps the old ones until it restarts.
- **Keep the cache root where it survives a release:** a shared directory, or `WHISPER_CACHE_ROOT` pointing at one; a cache root inside the release directory is fetched again by every release.
- **Docker:** either mount a volume at the cache root and run `whisper:install` at container start, or bake the install into the image: run `php artisan whisper:install --model=<id>` in the build and keep `WHISPER_CACHE_ROOT` pointing into the image. For a host with no network at all, add `HF_HUB_OFFLINE=1` (no download is attempted) and use `WHISPER_CORE_DIR` for a Native core directory you unpacked yourself, or `WHISPER_MIRROR` and `HF_ENDPOINT` for an internal mirror. A `WHISPER_CORE_DIR` is checked against the pin file like an install, so it must hold the files of the release the package pins. The official `php` images have no ext-ffi, so they use the process adapter, which works without it.
- **Permissions:** the cache directory is the trust boundary. Keep it writable only by the user that runs PHP, and readable by every user that runs workers (queue workers and FPM may be different users). `whisper:install` creates a missing cache root with mode 0775 under your umask, so set the owner and mode yourself. The Native core is checked by SHA-256 against the pin file before it is loaded (`core_verification_failed` when it fails); a model is checked when it is downloaded, by `whisper:install --force` and by `Whisper::models()->verify()`, and its size at every load (`model_corrupt`).
- **Backups:** the cache root is re-downloadable, so leave it out of backups. A custom model (a path you set) is yours and is not in the cache: back it up with your own files.
- **Check the host** with `php artisan whisper:doctor` in the environment the workers run in; it cannot see FPM's `php.ini`.

## Choosing an adapter

`adapter: auto` is right for most hosts. Set one only for a reason in this table (the support tier of each environment is in the [support matrix](https://github.com/sussurrante/whisper/blob/main/docs/support-matrix.md)):

| You run | Adapter | Why |
|---|---|---|
| Queue workers or Artisan on a CLI PHP with ext-ffi (Ubuntu or Debian apt PHP, Sail, Homebrew) | `auto` is `ffi` | The model stays loaded between jobs; the Timeout is best effort (see [Timeouts](#timeouts)). |
| The official `php` Docker images (no ext-ffi) | `auto` is `process` | Needs only `proc_open`. The model loads in every job's own process, and the Timeout is a hard kill. |
| You need a hard Timeout | `process` | Under FFI a Timeout can overshoot by one encoder pass. |
| FPM or FrankenPHP, in a request | `process` (`ffi` only with `ffi.enable=true`) | Small models and short audio only: queue workers are the place for inference. |
| Local users on the host must not see the options or the audio path | `ffi` | The process adapter passes them as command-line arguments of the CLI, visible to other local users unless `/proc` is mounted with `hidepid`. |
| `proc_open` is disabled | `ffi` | The process adapter cannot run. |
| Octane, Laravel Herd | `auto` | Unverified: not checked by CI (Herd has a [runbook](https://github.com/sussurrante/whisper/blob/main/docs/herd-check/README.md) the maintainer has not run yet). |

`auto` moves from FFI to the process adapter only when FFI itself is unavailable; an unsupported platform, a CPU below the baseline, or a Native core that is missing or fails verification is reported as such and never becomes a CLI run. `php artisan whisper:doctor` prints the adapter `auto` would pick and why.

## Timeouts

`laravel/ai` always passes a request timeout and defaults it to 30, so **a request timeout of 30 counts as unset** (an explicit `->timeout(30)` is lost until laravel/ai makes it nullable). Otherwise the Timeout is: the request timeout, then the provider entry's `timeout`, then `whisper.timeout` (default none: the queue job's `timeout` is the guard). Under the FFI adapter a Timeout is best effort (it can wait for one encoder pass); under the process adapter it is a hard kill ([ADR 0009](https://github.com/sussurrante/whisper/blob/main/docs/adr/0009-laravel-provider-timeout-and-failover-semantics.md)).

## Failover

A failure that is about this provider's environment or abilities fails over (and is logged at `warning`): the Native core and model groups, `audio_unsupported`, `timeout`, `core_crashed`, `inference_failed`, `internal`, and `diarize(true)` (`UnsupportedFeature`, category `invalid_options`). They arrive as `WhisperUnavailable`, which keeps `category()` and `getPrevious()`. The usage group, `audio_unreadable`, `audio_corrupt`, `decoder_failed` and `aborted` are rethrown unchanged. Catch `WhisperException` and check `category()`: `catch (ModelException)` misses `model_missing`, which arrives wrapped.

```php
$response = Transcription::fromStorage('x.mp3')->generate(provider: ['whisper', 'openai']);

$response->text;
$response->language ?? null;   // a response from another provider has no `language`
```

The response of another provider has no `language`: read `$response->language ?? null`. Every failover is logged at `warning`, and with a single provider `laravel/ai` still fires `ProviderFailedOver` and then rethrows the `WhisperUnavailable`.

## Queues, Horizon and Octane

Run transcriptions in queued jobs, on their own queue. One `Whisper` per process is bound to `Transcriber`; it holds the Loaded model. `'preload' => true` (`WHISPER_PRELOAD`) loads `whisper.model` when a queue worker or an Octane worker starts, never under FPM. A worker that swaps models logs it once at `info`; give each model its own queue.

Three numbers must fit together ([operations guide](https://github.com/sussurrante/whisper/blob/main/docs/operations.md#job-timeouts-retry_after-and-the-timeout)):

- **threads × workers ≤ the available cores** of the host, and memory for every worker's model ([worker sizing](https://github.com/sussurrante/whisper/blob/main/docs/operations.md#worker-sizing));
- the job's `timeout` above the Timeout, so the transcription ends with the `timeout` outcome first;
- the queue connection's `retry_after` **above** the job `timeout`.

An example for an 8-core host (illustrative values, not measured and not recommendations: 900, 960, 840 and 2 are only there to show how the three numbers nest): two workers of four threads each.

```php
// config/horizon.php, in 'defaults'
'transcribe' => [
    'connection' => 'redis',
    'queue' => ['transcribe'],
    'maxProcesses' => 2,      // 2 workers x WHISPER_THREADS=4 = 8 cores
    'timeout' => 900,         // the job timeout
    'tries' => 1,
],
// config/queue.php, connections.redis
'retry_after' => 960,         // above the job timeout
```

```dotenv
WHISPER_THREADS=4
WHISPER_TIMEOUT=840
WHISPER_PRELOAD=true
```

`php artisan whisper:doctor --queue=transcribe` counts those supervisors and warns when `retry_after` is not above the job timeout, or threads × workers exceed the cores. A plain `queue:work` has its timeout on the command line, which doctor cannot read.

## Testing

```php
Transcription::fake([WhisperTranscriptionResponse::fake('Hello', language: 'en')]);

$fake = Whisper::fake()->queue(new Transcript(...));   // laravel/ai's real path and this package's mapping run, with no native code
$fake->assertTranscribed(fn (Audio $a, array $options) => $options['language'] === 'it');
```

`Whisper` is `Sussurrante\Whisper\Laravel\Facades\Whisper`.

## Known gaps

- An explicit `->timeout(30)` is lost: `laravel/ai` always passes 30, so the provider reads 30 as unset ([Timeouts](#timeouts)).
- The Transcript can depend on the host's C library: the same Native core binary gave other language probabilities on glibc 2.28 than on 2.39, and on Linux arm64 other text in some fixtures. Conformance checks each target against goldens made on glibc 2.39, and checks that the two PHP adapters agree; it does not check other hosts ([ADR 0005](https://github.com/sussurrante/whisper/blob/main/docs/adr/0005-v1-targets.md): v1's promise is identity within one target, core version and libm).
- On macOS, a forked child that uses the Native core completes, and a child forked after the parent had already run a transcription ran about 7× slower on one 3-core `macos-15` runner (#38's probe); `KMP_BLOCKTIME=0` for the whole process removed it in that run; forking before the first use of the Native core is expected to avoid it but is not measured. Slowness was observed on macOS only; Linux fork timing was not measured. Accepted for v1 ([ADR 0004](https://github.com/sussurrante/whisper/blob/main/docs/adr/0004-openmp-on-in-native-core.md)).
- Under the FFI adapter a Timeout is best effort; model load and the whole-file mel computation cannot be interrupted.
- `whisper:doctor` reads `whisper.threads`, not a per-entry `threads`, and cannot see FPM's or a worker's own environment.
- Octane and Laravel Herd are unverified. No per-model transcription times are published yet (they await the benchmark's published run: [`bench/README.md`](https://github.com/sussurrante/whisper/blob/main/bench/README.md)).
- Workarounds for `laravel/ai` (the nullable timeout, the missing `language` field, the `Ai::extend` documentation, local paths for stored audio) and for the engine are listed, with the condition for removing each, in the [upstream gap register](https://github.com/sussurrante/whisper/blob/main/docs/upstream.md).

## Licences

This package is MIT. The Native core that `whisper:install` downloads bundles, among others, whisper.cpp and ggml (MIT), Symphonia (MPL-2.0), LLVM libomp (Apache-2.0 with LLVM exception) and libstdc++ and libgcc (GPL-3.0-or-later with the GCC Runtime Library Exception), besides Rust crates under permissive licences; its `THIRD_PARTY_NOTICES` file is the complete list, with the texts.
