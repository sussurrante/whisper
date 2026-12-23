# laravel/ai: make the transcription request timeout nullable (`->timeout(30)` is indistinguishable from not calling it)

> **Draft for the maintainer to rewrite and post** (ADR 0001: for laravel/ai, issues and PRs are written by the maintainer; an agent never posts). Facts, references and a reproduction are below; the wording and whether to offer a PR are the maintainer's. **Shape A is the one chosen (2026-12-22):** propose the builder's timeout as nullable, with the gateways unchanged; Shape B is kept below only as the alternative to mention.

Status: **reported 2026-12-23 as [laravel/ai#1319](https://github.com/laravel/ai/issues/1319)** (written by the maintainer, not from this file) ([#15](https://github.com/sussurrante/whisper/issues/15) Q12 item 1, [ADR 0009](../adr/0009-laravel-provider-timeout-and-failover-semantics.md)). Register row: [`docs/upstream.md`](../upstream.md), "laravel/ai's transcription request timeout is a non-nullable `int`...". Post to: an issue on [laravel/ai](https://github.com/laravel/ai/issues) (its `.github/CONTRIBUTING.md` points to the Laravel contribution guide), then a small PR only if welcomed.

## Title (suggestion)

Transcription requests always reach the gateway with a timeout of 30; a provider cannot tell "unset" from `->timeout(30)`.

## Summary

For transcriptions the timeout is an `int` that defaults to 30 at every layer between `Transcription::...->generate()` and `TranscriptionGateway::generateTranscription()`, so a gateway never sees "the caller did not ask for one". For HTTP providers 30 is a sensible default and the gateway applies it. For a provider that does local inference (ours: Whisper on the CPU of the machine running the queue worker) the time a request takes depends on the recording's length and the model, and 30 s would cut off ordinary recordings, so we need to know whether the caller set a value. Image generation already works this way (nullable from the builder down to the gateway, each gateway applying its own default); transcription is the odd one out.

## What is true (laravel/ai v1.7.0, latest on 2026-12-22, and v1.3.0, our floor; the files below are identical in both except `PendingTranscriptionGeneration.php`, which differs in `queue()` (it also accepts `RemoteAudio` in 1.7.0), so its line numbers differ, and `TranscriptionResponse.php`, which gains `HasRawResponse` in 1.7.0)

Where the 30 comes from, in call order:

1. `src/PendingResponses/PendingTranscriptionGeneration.php`: `protected int $timeout = 30;` (line 31; the line numbers cited for this file are v1.7.0's, v1.3.0 has them at 30, 59, 89 and 122) and `public function timeout(int $seconds = 30): self` (line 60). `generate()` passes `$this->timeout` to `$provider->transcribe(...)` (line 90); when transcriptions are faked, `queue()` builds a `QueuedTranscriptionPrompt` from it (line 124); the queued job itself carries the builder (`GenerateTranscription`). (`queue()` differs between the two versions only in accepting `RemoteAudio` in 1.7.0.)
2. `src/Prompts/QueuedTranscriptionPrompt.php`: `public readonly int $timeout = 30` (constructor). The non-queued `TranscriptionPrompt` already has `public readonly ?int $timeout = null`.
3. `src/Contracts/Providers/TranscriptionProvider.php` (line 21) and `src/Providers/Concerns/GeneratesTranscriptions.php` (line 27): `transcribe(..., ?int $timeout = null, ...)`. So the provider level is already nullable.
4. `GeneratesTranscriptions::transcribe` (line 46) calls the gateway with **`$prompt->timeout ?? 30`**. This is where a null is turned into 30.
5. `src/Contracts/Gateway/TranscriptionGateway.php` (line 22): `int $timeout = 30`. Every built-in transcription gateway declares the same (OpenAI, OpenAI-compatible, Groq, Mistral, ElevenLabs, Gemini, OpenRouter, and the fake gateway) and hands it to its HTTP client (for example `$this->client($provider, $timeout)` in `GroqGateway` line 120). The shared `createClient` takes `?int $timeout = 60` and sets no HTTP timeout when it is null (`src/Gateway/Concerns/CreatesClient.php` lines 19 and 30), so the lower layers already cope with null.

Precedent in the same package: image generation is nullable end to end. `PendingImageGeneration::$timeout` is `public ?int $timeout = null` (line 33) with `timeout(?int $timeout)` (line 109), `ImageGateway::generateImage(..., ?int $timeout = null, ...)` (line 25), `GeneratesImages` passes `$timeout` through untouched (line 49), and `OpenAiGateway` applies its own default with `$timeout ?? 120` (lines 109 and 135). Checked in both versions.

Related, already closed: [#445](https://github.com/laravel/ai/issues/445) (tool-calling continuation requests ignored `$timeout`): the same family of "the timeout is not threaded everywhere". No open or closed issue about the transcription timeout turned up (`gh search issues` on "transcription timeout", "timeout nullable", "gateway timeout default 30", 2026-12-22; repeat before posting).

## Minimal reproduction

A provider that records what its gateway receives. Needs `laravel/ai`, `illuminate/events`, `illuminate/config`, `illuminate/container` and `ramsey/uuid` (the last because `Str::uuid7()` needs it outside a full framework install).

```sh
mkdir t && cd t && composer init -n --name=x/y -q && composer require laravel/ai illuminate/events illuminate/config ramsey/uuid -q
php repro-timeout.php .     # on 1.3.0: composer require laravel/ai:1.3.0 ...
```

```php
<?php
// usage: php repro-timeout.php <dir containing vendor/>   (needs laravel/ai and illuminate/events)
require $argv[1].'/vendor/autoload.php';

use Illuminate\Contracts\Events\Dispatcher as DispatcherContract;
use Illuminate\Events\Dispatcher;
use Laravel\Ai\Contracts\Files\TranscribableAudio;
use Laravel\Ai\Contracts\Gateway\TranscriptionGateway;
use Laravel\Ai\Contracts\Providers\TranscriptionProvider;
use Laravel\Ai\PendingResponses\PendingTranscriptionGeneration;
use Laravel\Ai\Providers\Concerns\GeneratesTranscriptions;
use Laravel\Ai\Providers\Concerns\HasTranscriptionGateway;
use Laravel\Ai\Providers\Provider;
use Laravel\Ai\Responses\Data\Meta;
use Laravel\Ai\Responses\Data\TranscriptionUsage;
use Laravel\Ai\Responses\TranscriptionResponse;
use Illuminate\Support\Collection;

final class Recorder implements TranscriptionGateway
{
    public function generateTranscription(TranscriptionProvider $provider, string $model, TranscribableAudio $audio,
        ?string $language = null, bool $diarize = false, int $timeout = 30, array $providerOptions = []): TranscriptionResponse
    {
        echo "  gateway received timeout = ", var_export($timeout, true), "\n";
        return new TranscriptionResponse('', new Collection, new TranscriptionUsage, new Meta('p', $model));
    }
}

final class P extends Provider implements TranscriptionProvider
{
    use GeneratesTranscriptions, HasTranscriptionGateway;
    public function __construct(protected array $config, protected DispatcherContract $events, TranscriptionGateway $g) { $this->transcriptionGateway = $g; }
    public function defaultTranscriptionModel(): string { return 'm'; }
}

// The Ai facade needs a root; a container with a config repository is enough.
$app = new Illuminate\Container\Container;
$app->instance('config', new Illuminate\Config\Repository(['ai' => []]));
Illuminate\Support\Facades\Facade::setFacadeApplication($app);
$app->instance(Laravel\Ai\AiManager::class, new Laravel\Ai\AiManager($app));
$audio = new Laravel\Ai\Files\LocalAudio('/tmp/a.wav');
$p = new P(['name' => 'p', 'driver' => 'p'], new Dispatcher, new Recorder);

echo "PendingTranscriptionGeneration::\$timeout default: ",
    var_export((new ReflectionProperty(PendingTranscriptionGeneration::class, 'timeout'))->getDefaultValue(), true), "\n";
echo "provider->transcribe(timeout: null) (what a caller that set nothing would mean):\n";
$p->transcribe($audio, timeout: null);
echo "provider->transcribe(timeout: 30) (an explicit ->timeout(30)):\n";
$p->transcribe($audio, timeout: 30);
echo "provider->transcribe(timeout: 120):\n";
$p->transcribe($audio, timeout: 120);
```

Output, identical on laravel/ai 1.3.0 and 1.7.0 (illuminate 13.48.0, PHP 8.5, 2026-12-22):

```
PendingTranscriptionGeneration::$timeout default: 30
provider->transcribe(timeout: null) (what a caller that set nothing would mean):
  gateway received timeout = 30
provider->transcribe(timeout: 30) (an explicit ->timeout(30)):
  gateway received timeout = 30
provider->transcribe(timeout: 120):
  gateway received timeout = 120
```

(The first line is the builder's default; in a real call the builder always passes its own 30 down, so a caller that set nothing and one that wrote `->timeout(30)` are the same call from the first line on.)

## What our code does about it

- `laravel/src/WhisperGateway.php` line 48 declares `int $timeout = 30` (the contract's type) and line 69 treats 30 as unset: `$effectiveTimeout = $timeout !== 30 ? (float) $timeout : $this->number($entry['timeout'] ?? null, false);`, falling back to the provider entry's `timeout`, then `whisper.timeout` (default null: the queue job's timeout is the guard).
- Tests: `laravel/tests/Unit/GatewayTest.php`, `test_a_request_timeout_of_30_counts_as_unset`, `..._other_than_30_is_honoured`, `..._falls_back_to_the_entry_timeout` (lines 202 to 216).
- Cost to users, written in ADR 0009 and the docs: an explicit `->timeout(30)` is lost (it means "unset"), and any other value is honoured, which is why a transcription of a long recording does not fail at 30 s by default.

## Proposed shapes (A is chosen; B is the alternative)

**A. Nullable at the builder, nothing else changes for gateways.** `PendingTranscriptionGeneration::$timeout` becomes `?int $timeout = null` (and `QueuedTranscriptionPrompt::$timeout` `?int`), so `TranscriptionPrompt`/`QueuedTranscriptionPrompt` can say "not set"; `GeneratesTranscriptions` keeps `?? 30`, so every built-in gateway and every custom gateway behaves exactly as today. This is fully compatible for gateways. It is **not enough for us on its own**: our gateway would still be handed 30. A provider that wants the null would override `transcribe()` instead of using the trait's body (our `WhisperProvider` would forward `$prompt->timeout` itself). Our gateway may legally widen its parameter to `?int $timeout = null` while implementing the unchanged interface (PHP allows a wider parameter type in an implementation; checked), so no interface change is needed. One catch: `Transcription::fake()` swaps in `FakeTranscriptionGateway`, which declares `int $timeout = 30`, so a provider override that forwards a null straight to whatever gateway it holds hits a `TypeError` under the fake (checked with plain PHP: `Old::go(): Argument #1 ($timeout) must be of type int, null given`); the override would have to convert null for gateways that do not take it, or the fake gateway would have to widen too. Two things to look at before calling A non-breaking: `QueuedTranscriptionPrompt::$timeout` changes from `int` to `?int` for code that reads it (fakes and assertions), and `GenerateTranscription` (the queued job, `src/Jobs/GenerateTranscription.php`) holds the whole `PendingTranscriptionGeneration`, so it is unaffected by the property type.

**B. Image generation's shape.** Widen `TranscriptionGateway::generateTranscription` to `?int $timeout = null`, have the trait pass `$prompt->timeout` unchanged, and give each built-in gateway its default (`$timeout ?? 30`). Cleaner and consistent with images, but **breaking for custom gateways**: a class implementing the interface with `int $timeout = 30` stops loading (checked, below). That is a decision for the release notes and the upgrade guide.

```php
<?php
interface G { public function go(?int $timeout = null): string; }
class Old implements G { public function go(int $timeout = 30): string { return "x"; } }
// PHP Fatal error:  Declaration of Old::go(int $timeout = 30): string must be compatible with G::go(?int $timeout = null): string
```

Behaviour change to mention under either shape: if a provider starts honouring `->timeout(30)` as an explicit value, calls that relied on "30 means the default" change; for our provider that is intended and documented (ADR 0009 Consequences).

Offer, only if welcomed: a small PR for A or B, written and reviewed by the maintainer.

## What would let us remove the workaround

The register row's removal condition. Under **A**: the builder is nullable **and** `WhisperProvider` overrides `transcribe()` to forward the null, then `WhisperGateway` takes `?int $timeout = null`, treats null as unset and any non-null value (30 included) as set; the "30 counts as unset" test and the rule in ADR 0009 are removed, and the Laravel provider's changelog documents the behaviour change. Under **B**: the interface is nullable and our `WhisperGateway` follows. Either way the floor `laravel/ai ^1.3` rises to the release that has it (`laravel/composer.json`, `laravel.yml`'s lowest leg).

## What the agent did not verify

- Whether laravel/ai's maintainers consider the interface change acceptable; shape B's breaking effect on custom gateways was checked with plain PHP, not against any real third-party gateway.
- Behaviour with Laravel 12 in this reproduction (it ran on illuminate 13.48.0 for both laravel/ai versions); the timeout path does not touch framework code that differs between 12 and 13, but it was not run on 12.
