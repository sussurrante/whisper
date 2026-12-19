# laravel/ai — can an external package add a local STT provider?

Sources: clone of github.com/laravel/ai at `main` (HEAD d9cee42, 2026-12-18) in a throwaway shallow clone (not kept) (all `src/...` paths below are relative to it; line numbers are from main, where it matters they are the same at v1.6.0 unless noted); official docs https://laravel.com/docs/13.x/ai-sdk (fetched); `gh` queries on laravel/ai issues/PRs/commits; `MultipleInstanceManager` from laravel/framework 13.x (raw.githubusercontent.com). Nothing was executed or installed. The clone is shallow (50 commits), so long-range git history was taken from `gh api` instead.

## Bottom line

**Yes — cleanly, with one caveat.** There IS a supported-looking extension point: `Ai::extend('driver-name', fn ($app, array $config) => new YourProvider(...))` (inherited from Laravel's `MultipleInstanceManager::extend`). `laravel/ai`'s own tests use it for custom providers, including one that survives queue-job boundaries (`tests/Feature/AiManagerTest.php:77-93`, `tests/Helpers.php:26-38`). A package registers the driver in its service provider and the user adds `'providers' => ['whisper-local' => ['driver' => 'whisper-local', ...]]` to `config/ai.php`. Then `Transcription::fromPath(...)->generate(provider: 'whisper-local')`, `->queue()`, `->diarize()`, `->language()`, `->withProviderOptions()`, failover, events and `Transcription::fake()` all work with no HTTP involved.

Caveats:
- **`Ai::extend` is not documented** in the official docs (no hit for "extend"/"custom provider" in the docs text) — it is only exercised in tests. Treat it as de-facto, not documented, API. (Inference: it is a Laravel base-class method that AiManager inherits, so removal is unlikely, but laravel/ai makes no promise.)
- The provider class **must extend the abstract `Laravel\Ai\Providers\Provider`**, not merely implement the contracts (events and options resolvers are type-hinted on the abstract class — see Q4).
- Contracts `TranscriptionProvider` / `TranscriptionGateway` are public but not stability-promised for third-party implementers; they did change in the past (Q9). Package is 1.x now.
- No built-in local/in-process provider; the only "local" path shipped is an HTTP `openai-compatible` endpoint (e.g. a local whisper server).

## 1. Is there a transcription feature? Public API

Yes. Facade-like entry class `Laravel\Ai\Transcription` (`src/Transcription.php:16-139`):
- `of(TranscribableAudio|UploadedFile|string $audio)` (L23; a string is treated as **base64**), `fromBase64(string $base64, ?string $mimeType = null)` (L39), `fromPath(string $path, ?string $mimeType = null)` (L47), `fromUrl(string $url, ?string $mimeType = null)` (L55), `fromStorage(string $path, ?string $disk = null)` (L63), `fromUpload(UploadedFile $file)` (L71).
- Test helpers: `fake(Closure|array $responses = [])` (L79), `assertGenerated/assertNotGenerated/assertNothingGenerated/assertQueued/assertNotQueued/assertNothingQueued`, `isFaked()`.
- All `from*` return `Laravel\Ai\PendingResponses\PendingTranscriptionGeneration` (`src/PendingResponses/PendingTranscriptionGeneration.php`): `language(string)` (L40), `diarize(bool $diarize = true)` (L50), `timeout(int $seconds = 30)` (L60), `withHeaders(array|Closure)` / `withProviderOptions(array|Closure)` (trait `ResolvesProviderOptions`, `src/PendingResponses/Concerns/ResolvesProviderOptions.php:56,70`), `generate(Lab|array|string|null $provider = null, ?string $model = null): TranscriptionResponse` (L72), `queue(Lab|array|string|null $provider = null, ?string $model = null): QueuedTranscriptionResponse` (L108).
- Docs: https://laravel.com/docs/13.x/ai-sdk#transcription-stt (section "Transcriptions"; shows `fromPath/fromStorage/fromUpload ... ->generate()`, `->diarize()`, `->queue()->then(...)`).

## 2. Built-in providers and config

- Docs "Provider Support" table, STT row: **OpenAI, OpenAI Compatible, ElevenLabs, Groq, Mistral, Gemini, OpenRouter**. Code: providers implementing `TranscriptionProvider` — `src/Providers/{OpenAiProvider,OpenAiCompatibleProvider,ElevenLabsProvider,GroqProvider,MistralProvider,GeminiProvider,OpenRouterProvider}.php` (found via grep for `Transcri`). Anthropic/xAI gateway files mention transcription only through the shared `Gateway` interface.
- Selection: `config/ai.php` key `'default_for_transcription' => 'openai'` (config/ai.php:~16), `'providers' => [name => ['driver' => ..., 'key' => ..., 'url' => ..., 'models' => ['transcription' => ['default' => ...]]]]`. Per call: `->generate(provider: 'name' | Lab::X | [ 'a', 'b' => 'model' ], model: ...)` (`PendingTranscriptionGeneration.php:72-78`, `Provider::formatProviderAndModelList` at `src/Providers/Provider.php:98-107`).
- Driver names → `AiManager::create{Name}Driver` methods (`src/AiManager.php:300-501`), e.g. `createElevenDriver` (L356) for driver `eleven`; `createOpenaiCompatibleDriver` (L446).
- Default model: each provider's `defaultTranscriptionModel()` reads `$config['models']['transcription']['default']` with a hard-coded fallback (e.g. `ElevenLabsProvider.php:50-53`, `GroqProvider.php:143-146`). Docs for OpenAI-compatible require configuring `models.transcription.default` (docs text, "OpenAI-Compatible Transcriptions").

## 3. Contracts (verbatim)

`src/Contracts/Providers/TranscriptionProvider.php:9-39`:
```php
interface TranscriptionProvider extends Provider
{
    public function transcribe(
        TranscribableAudio $audio, ?string $language = null, bool $diarize = false,
        ?string $model = null, ?int $timeout = null, array $providerOptions = [],
    ): TranscriptionResponse;
    public function transcriptionGateway(): TranscriptionGateway;
    public function useTranscriptionGateway(TranscriptionGateway $gateway): self;
    public function defaultTranscriptionModel(): string;
}
```
`src/Contracts/Gateway/TranscriptionGateway.php:9-25`:
```php
interface TranscriptionGateway
{
    public function generateTranscription(
        TranscriptionProvider $provider, string $model, TranscribableAudio $audio,
        ?string $language = null, bool $diarize = false, int $timeout = 30, array $providerOptions = [],
    ): TranscriptionResponse;
}
```
Base `src/Contracts/Providers/Provider.php:5-39`: `name(): string`, `driver(): string`, `providerCredentials(): array`, `additionalConfiguration(): array`, `withHeaders(array $headers): static` (@internal).

Convenience traits so you don't hand-write `transcribe()`: `Providers\Concerns\GeneratesTranscriptions` (`src/Providers/Concerns/GeneratesTranscriptions.php:15-55`: builds `TranscriptionPrompt`, records fakes, dispatches events, calls gateway) and `HasTranscriptionGateway` (`.../HasTranscriptionGateway.php:7-28`). Note `Contracts\Gateway\Gateway` (`Gateway.php:5`) aggregates all gateway kinds, but a provider only needs `TranscriptionGateway`; `ElevenLabsGateway implements AudioGateway, TranscriptionGateway` and `ElevenLabsProvider` (`src/Providers/ElevenLabsProvider.php:12-54`) is a good minimal template (it overrides `transcriptionGateway()` and passes no `Gateway` to the abstract parent's constructor).

## 4. Extension mechanism

**Yes: `Ai::extend()`.**
- `AiManager extends Illuminate\Support\MultipleInstanceManager` (`src/AiManager.php:44`); facade `Laravel\Ai\Ai` accessor → `AiManager::class` (`src/Ai.php:19-21`), registered as a singleton in `AiServiceProvider.php:33`.
- Framework: `MultipleInstanceManager::resolve()` first checks `$this->customCreators[$driverName]` and calls it with `($app, $config)`; otherwise `create{Studly}Driver` (laravel/framework 13.x `src/Illuminate/Support/MultipleInstanceManager.php:119-150`); `extend($name, Closure)` at L203-214.
- Usage in repo tests: `tests/Helpers.php:26-38` (`Ai::extend('text-only', fn ($app, array $config): TypeSafeProvider => new class($config, $app->make(Dispatcher::class)) extends TypeSafeProvider {...})`) and `tests/Feature/AiManagerTest.php:77-93` ("driver extensions survive between queue jobs": `config()->set('ai.providers.custom', ['driver' => 'custom']); Ai::extend('custom', fn ($app, array $config) => new OpenAiProvider(...))`).
- Sketch for a package (inference from the above, not copied from docs):
```php
// in your ServiceProvider::boot()
Ai::extend('whisper-local', fn ($app, array $config) => new WhisperLocalProvider($config, $app->make(\Illuminate\Contracts\Events\Dispatcher::class)));
// user config: 'providers' => ['whisper-local' => ['driver' => 'whisper-local', 'models' => ['transcription' => ['default' => 'base.en']]]]
```
- Config is optional: `getInstanceConfig()` falls back to `['driver' => $name]` when there is no `ai.providers.$name` entry (`src/AiManager.php:563-579`), then sets `config['name']`.
- Also relevant: `Ai::build([...])` for on-demand providers (docs "On-Demand Providers"; `AiManager.php:60-72`) — uses the same `driver` resolution, so custom drivers work there too.
- **Hard requirement discovered:** the provider must be a subclass of abstract `Laravel\Ai\Providers\Provider` (`src/Providers/Provider.php:16`). Reasons (confirmed by code): `GeneratingTranscription/TranscriptionGenerated/TranscriptionFailed` type-hint `public Provider $provider` with `use Laravel\Ai\Providers\Provider` (`src/Events/GeneratingTranscription.php`, `TranscriptionGenerated.php:6,13`, `TranscriptionFailed.php:6,16`); `ResolvesProviderOptions::resolveFor` takes `Provider`; the abstract class provides `withHeaders()`, `dispatchingFailure()`, queue `__serialize/__unserialize` (`Provider.php:64,84,124-145`). A class implementing only the interface would hit a TypeError at event dispatch (inference from type hints; not run).
- `AiManager::ensureProviderSupports()` (L519-527) throws `LogicException` if the resolved instance isn't `instanceof TranscriptionProvider`.
- Fragility: low–medium. Rests on (a) undocumented `extend`, (b) the abstract `Provider` shape, (c) 2 interfaces. No registry of drivers, no `Lab` enum entry is needed (provider strings accepted; `Lab` is only a convenience enum). Alternative less-invasive ideas (container binding / subclassing `AiManager`) are unnecessary given `extend`.

## 5. Response types

`Laravel\Ai\Responses\TranscriptionResponse` (`src/Responses/TranscriptionResponse.php:10-45`): `string $text`, `Collection<int, TranscriptionSegment> $segments`, `TranscriptionUsage $usage`, `Meta $meta`; ctor `(string $text, Collection $segments, TranscriptionUsage $usage, Meta $meta)`; `__toString()` returns text; trait `HasRawResponse` adds `?Illuminate\Http\Client\Response $raw` (nullable, `withRawResponse()`; dropped on serialization — `src/Responses/Concerns/HasRawResponse.php`).
- `TranscriptionSegment` (`src/Responses/Data/TranscriptionSegment.php:10-15`): `string $text, string $speaker, float $startSeconds, float $endSeconds` (`toArray` keys `text, speaker, start_seconds, end_seconds`).
- `TranscriptionUsage extends TextUsage` (`.../TranscriptionUsage.php:5-19`): `int $inputTokens=0, int $outputTokens=0, ?int $cacheReadInputTokens, ?int $cacheWriteInputTokens, ?int $reasoningTokens, ?float $audioSeconds`.
- `Meta` (`src/Responses/Data/Meta.php`): `?string $provider, ?string $model, Collection $citations`.
- **No top-level `language` or `duration` field.** Duration only via `usage->audioSeconds`. Detected language isn't represented (inference: no field in classes above; would have to go in provider-specific `meta`/not at all).
- Diarization/segments: supported. `diarize()` flag is passed down. Reference ElevenLabs gateway returns word-level segments only when `$diarize` is true (`src/Gateway/ElevenLabsGateway.php:~90-110`); non-diarized → empty segments. `speaker` is a required string (ElevenLabs uses `''` when absent). The fake yields a single segment with speaker `'Speaker 1'` (`FakeTranscriptionGateway.php:85`). Nothing forces non-diarized providers to return timestamped segments, but the type allows it.
- Docs: "diarize ... allowing you to access the segmented transcript by speaker".

## 6. Audio input representation / what the provider receives

Provider gets a `Laravel\Ai\Contracts\Files\TranscribableAudio` (`src/Contracts/Files/TranscribableAudio.php:8-14`), extending `HasContent` (`content(): string` — **raw bytes**, `HasContent.php`), `HasMimeType` (`mimeType(): ?string`, `withMimeType()`), `Stringable`, plus `transcription()`.
Concrete classes (`src/Files/`):
- `LocalAudio($path, ?$mimeType)` — public `$path`; `content()` = `file_get_contents($path)` (`Files/Concerns/HasLocalContent.php`).
- `StoredAudio($path, ?$disk)` — public `$path`, `$disk`; content read via Storage (`HasStoredContent`).
- `Base64Audio($base64, ?$mimeType)` — `content()` = `base64_decode` (`Base64Audio.php:91-94`); `fromUpload()` base64-encodes the uploaded file (L80-86). `Transcription::of(UploadedFile)` and `of(string)` both become `Base64Audio`.
- `RemoteAudio($url, ?$mimeType)` — public `$url` (used by ElevenLabs `source_url`, `ElevenLabsGateway.php:~82-90`).
So a local provider can either `instanceof LocalAudio` → use `->path` directly (zero-copy), or call `->content()` for bytes (always works, loads whole file into memory; issue #944 notes this). Raw bytes must otherwise be written to a temp file by the provider. `RemoteAudio` has no `content()` suitable for local decode without fetching (inference; check `RemoteAudio.php`, not read in detail).

## 7. Provider-specific options

- Per request: `->withProviderOptions(array|Closure(Provider): ?array)` and `->withHeaders(...)` on the pending generation (`ResolvesProviderOptions.php:56-77`); closures are wrapped in `SerializableClosure` for queueing. Resolved per provider (so failover lists get per-provider options) and passed as the `array $providerOptions` argument to `transcribe()` / `generateTranscription()` (`PendingTranscriptionGeneration.php:85-90`). Headers are applied by `Provider::withHeaders()` (merged into `$config['headers']`) — irrelevant for a local provider.
- First-class args: `language` (documented "ISO-639-1"), `diarize`, `timeout`, `model`.
- Provider-level static options: arbitrary keys in the `config/ai.php` provider entry arrive as `$config`; `models.transcription.default` convention.
- Added by commit "Add providerOptions to Transcription API (#31)" 2026-05-12 (gh api commits).

## 8. Queueing, fake, events, failover

- Queue: `->queue()` dispatches `Laravel\Ai\Jobs\GenerateTranscription` (`src/Jobs/GenerateTranscription.php`) holding the `PendingTranscriptionGeneration`, which runs `generate()` in the worker. Only `StoredAudio`, `LocalAudio`, `RemoteAudio` may be queued; `Base64Audio`/uploads throw `LogicException` (`PendingTranscriptionGeneration.php:108-114`). A custom provider need not be serializable itself: `Provider::__serialize` stores only the provider **name** and `__unserialize` re-resolves through `AiManager` (`Provider.php:124-145`) — so the `extend()` registration must run in the worker process (service provider boot; the repo's test "driver extensions survive between queue jobs" covers this). For `LocalAudio` the path must be valid on the worker.
- Fake: `Transcription::fake(Closure|array)` → `Ai::fakeTranscriptions()` → `FakeTranscriptionGateway`. `Ai::fakeableTranscriptionProvider()` does `(clone $provider)->useTranscriptionGateway($this->fakeTranscriptionGateway())` (`src/AiManager.php:240-247`) — so a custom provider **must really implement `useTranscriptionGateway()`** and honor `transcriptionGateway()` (the `GeneratesTranscriptions` + `HasTranscriptionGateway` traits do this, as long as `transcribe()` goes through `$this->transcriptionGateway()`). Fakes also record via `Ai::recordTranscriptionGeneration` inside `GeneratesTranscriptions::transcribe()` (L36-38). Docs: https://laravel.com/docs/13.x/ai-sdk (Testing → Transcriptions; `preventStrayTranscriptions()`).
- Events: `GeneratingTranscription`, `TranscriptionGenerated`, `TranscriptionFailed` (`src/Events/`), dispatched by `GeneratesTranscriptions` (needs the provider's `$this->events`, i.e. the `Dispatcher` passed to the constructor). Failure events fire from `Provider::dispatchingFailure`.
- Failover: `generate()` loops over the provider list and catches only `Laravel\Ai\Exceptions\FailoverableException` (rate-limit, overloaded, insufficient credits), firing `ProviderFailedOver` (`PendingTranscriptionGeneration.php:80-98`; docs "Failover": "Ordinary errors ... will not trigger failover"). A local provider throwing e.g. `RuntimeException` will **not** fail over to a cloud provider unless it throws a `FailoverableException` subclass (inference: from the catch clause; check `src/Exceptions/` for constructor shape before relying on it).

## 9. Maturity

- Packagist `laravel/ai`; composer.json: `php ^8.3`, `illuminate/* ^12.0|^13.0` (framework 12 and 13), `laravel/prompts ^0.3.6`, `minimum-stability: dev`, `prefer-stable`, branch alias `dev-master → 1.x-dev`, auto-discovered `Laravel\Ai\AiServiceProvider`.
- Releases (git tags; `git log -1 --format=%ad <tag>`): v0.1.0 2026-02-05; **v1.0.0 2026-09-23**; v1.2.0 2026-10-07; v1.3.0 2026-10-19; v1.4.0 2026-11-09; v1.5.0 2026-12-02; **v1.6.0 2026-12-08 (latest tag; GitHub "latest release" = v1.6.0 published 2026-12-08T16:29:26Z)**; main is "Unreleased" after v1.6.0. 64 tags; roughly weekly minors/patches (`CHANGELOG.md`).
- Stability: 1.x since 2026-09-23, so semver applies in principle; `UPGRADE.md` lists breaking changes per minor and explicitly says of classification: "Classification is an experimental API, so this change ships in a minor release. It only affects custom classification providers and gateways" (`UPGRADE.md`, "Upgrading To 1.2 From 1.0") — i.e. **the maintainers do contemplate custom providers/gateways and have changed those contracts in minors for experimental features**. Transcription isn't labelled experimental in anything I read; I found no UPGRADE entry touching transcription contracts.
- Transcription contract churn (from `gh api commits?path=...`): `TranscriptionGateway.php` — created 2025-12-23; changed 2026-02-19 (#176 timeout threaded through), 2026-05-12 (#31 providerOptions), and `TranscriptionProvider.php` 2026-05-12, 2026-07-06 (PHPStan only). Since then (and since 1.0) **no contract change** found; response/usage changes landed additively (audio duration #1025, raw response #1180, `TextUsage` split #1030). The changes before 1.0 (0.x) were signature-breaking for implementers.
- Active development: 1.x branch gets many PRs per week (CHANGELOG). Only transcription-relevant open issue found: #1278 "Ollama: add text-to-speech (and transcription) support". A PR adding a Sarvam STT provider (#1118) was **closed unmerged** (reason not examined) — suggests the team may not want to accept many first-party providers, favoring third-party packages (inference, unverified).

## 10. What's awkward for a local, in-process (FFI/extension) provider

- **HTTP assumptions are only in the gateways, not the contracts.** Contracts (Q3) are transport-agnostic. But `HasRawResponse::$raw` is typed `?Illuminate\Http\Client\Response` — just leave null. Abstract `Provider::providerCredentials()` reads `$config['key']` unguarded (`Provider.php:42-47`) — override it (OpenAiCompatible does `?? null`). `withHeaders` is irrelevant but must exist (inherited).
- **Abstract `Provider` constructor takes a `Gateway`** (`Provider.php:18-21`) but `ElevenLabsProvider` shows you can override the constructor with `(array $config, Dispatcher $events)` and ignore it.
- **Timeouts:** a default `timeout = 30` s is always passed (`PendingTranscriptionGeneration.php:31`, `GeneratesTranscriptions.php:46`). Local inference on long audio can exceed 30 s; the SDK cannot interrupt an FFI call, so enforcement is up to you (ignore/override; users can call `->timeout(600)`). PHP's `max_execution_time` still applies in web requests; use `->queue()`.
- **Sync only:** `generate()` is synchronous, returns one `TranscriptionResponse`; **no streaming/partial-result API** for transcription (none in contract). Concurrency/async not modeled; queue is the only async path.
- **Audio handoff:** `content()` copies the whole file into a PHP string (and base64 uploads are decoded in memory); to avoid copies, detect `LocalAudio`/`StoredAudio`. StoredAudio on non-local disks needs download/temp file. Uploaded files can't be queued.
- **Queue workers:** the provider (and the loaded native model/FFI handle) is re-resolved per job by name, and `AiManager` is a singleton — the instance is cached in `MultipleInstanceManager::$instances`, but `flushState()`/Octane `OperationTerminated` only flush **on-demand** providers (`AiManager.php:585-590`, `AiServiceProvider.php:~251`), so a configured provider is reused across jobs in a long-lived worker (good for keeping a model loaded; inference from code, not tested). `ffi.enable` must allow FFI in the web SAPI (outside the SDK's concern).
- **Segment typing:** `speaker` is a non-nullable string and segments carry only text/speaker/start/end — no per-word confidence, language, or word/segment distinction. Language detection output has no home.
- **Failover:** local errors won't fail over (Q8).
- Local-without-extension alternative already supported: run a local whisper server (e.g. whisper.cpp/faster-whisper-server exposing `/audio/transcriptions`) and use the built-in `openai-compatible` driver (`config/ai.php` `'openai-compatible'` entry; docs "OpenAI-Compatible Providers/Transcriptions": multipart POST to `/audio/transcriptions`). That's HTTP, not in-process.

## Open questions / uncertain

- Whether maintainers consider `Ai::extend()` public/stable API: no doc mention; only tests. Not asked in any issue I found. Could ask in a GitHub discussion/issue.
- Whether the type-hint on the abstract `Provider` truly breaks an interface-only provider: deduced from signatures, not executed (no install/run allowed).
- `FailoverableException` constructor/extension shape not read; and `RemoteAudio` internals not read in detail.
- Docs version: I read the `13.x` docs page; `12.x` page not compared. Docs page lists no "custom provider" section at all (grep for "extend", "custom provider", "custom driver" found only OpenAI-compatible / on-demand sections).
- Why PR #1118 (Sarvam STT) was closed, and any maintainer stance on third-party provider packages, not investigated.
- Contract history relies on `gh api commits` titles, not diffs of each; the shallow clone has only 50 commits.
- I did not check Packagist for existing third-party provider packages (e.g. a prior art for `Ai::extend`).
- Dates in the repo are 2026 (consistent with the environment date 2026-12-18); I took them at face value.
