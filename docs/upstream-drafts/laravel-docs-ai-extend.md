# laravel/docs: document `Ai::extend` (and what a custom provider must return)

> **Draft for the maintainer to rewrite and post** (ADR 0001: for laravel/ai and its docs, issues and PRs are written by the maintainer; an agent never posts). Facts and a verified example are below; the text of any docs PR is the maintainer's.

Status: **not yet reported** ([#15](https://github.com/sussurrante/whisper/issues/15) Q12 item 3). Register row: [`docs/upstream.md`](../upstream.md), "`Ai::extend` runs the creator through `MultipleInstanceManager`...".

## Where to post

**`laravel/docs` has issues disabled** (`gh api repos/laravel/docs`: `has_issues: false`, default branch `13.x`, 2026-12-22), so the report cannot be an issue there. Two routes, the maintainer's choice:

1. An issue on [laravel/ai](https://github.com/laravel/ai/issues) (issues are enabled there): "Custom providers via `Ai::extend` are not documented", asking whether a docs section is wanted and on which branches; then a docs PR on `laravel/docs` if so.
2. Go straight to a small docs PR on `laravel/docs` (the maintainer writes the description).

ADR 0001's "issue first" is satisfied by route 1.

## Title (suggestion, route 1)

Document `Ai::extend` for custom providers.

## What is true

- `Ai::extend($name, Closure $creator)` exists: `Laravel\Ai\Ai` is a facade (`getFacadeAccessor` returns `AiManager::class`) and `AiManager extends Illuminate\Support\MultipleInstanceManager` (`src/AiManager.php` line 44), whose `extend` stores the creator under the driver name. The creator is called with `($app, array $config)`, where `$config` is the provider's entry in `config('ai.providers.<name>')` (`MultipleInstanceManager::callCustomCreator`; `AiManager::getInstanceConfig`, line 563). The entry's `driver` key selects the creator.
- What the creator must return: an instance of the capability contracts the caller needs. `AiManager::ensureProviderSupports` (line 519) throws `LogicException: Provider [...] does not support transcription generation.` when the returned object is not a `TranscriptionProvider` (the same for the other capabilities). A transcription provider is a `Laravel\Ai\Providers\Provider` that implements `TranscriptionProvider` and uses `GeneratesTranscriptions` and `HasTranscriptionGateway` over a `TranscriptionGateway`; the repro below builds one in a few lines.
- It is not in the docs: `ai-sdk.md` on `laravel/docs` `13.x` (commit `91d3eace84b2f26be4da2288a1ce5637074bb046`, 3,971 lines) and `12.x` (commit `0eb93701e4d9b99f370afa87fa4e0f21f38d348c`, 2,075 lines) has no mention of `Ai::extend` (the one "extend" hit is `class User extends Authenticatable`), nor does laravel/ai's `README.md` in v1.7.0. The docs cover two config-based ways to add a provider: "OpenAI-Compatible Providers" (13.x line 148) and "On-Demand Providers" with `Ai::build` (line 257). Custom drivers, for a provider that is not OpenAI-compatible, are not covered. No issue about it turned up (`gh search issues` on `Ai::extend`, "custom provider" in laravel/ai and laravel/docs; the closest, laravel/ai #283, is about external Prism providers).
- The closure's binding is a trap, and it is framework behaviour. `MultipleInstanceManager::extend` rebinds the creator to the manager. Up to the newest Laravel 12 (illuminate/support 12.77.0, the newest 12.x tag on 2026-12-22; the `12.x` branch, commit `2543302`, still has `$callback->bindTo($this, $this)`), a `static` closure triggers PHP's `Cannot bind an instance to a static closure` warning, the creator is stored as `null`, and resolving the provider fails with `InvalidArgumentException: Instance driver [mine] is not supported.` On Laravel 13.48.0 (13.x has `RebindsCallbacksToSelf::bindCallbackToSelf`) a static closure works. Also the creator is bound to the manager, so `$this` inside it is the `AiManager`, not the service provider. Documentation should say: a plain `fn`/`function` that does not use `$this`, or `static` only on Laravel 13. This is for the docs as a note, not a laravel/ai defect, so there is no separate report to laravel/framework (the 13.x behaviour already fixes it).

## Reproduction (also the verified example for the docs)

Needs `laravel/ai`, `illuminate/config`, `illuminate/events`, `ramsey/uuid`. Run once per Laravel major to see the static-closure difference (`composer require laravel/ai:1.3.0 illuminate/support:12.77.0 illuminate/container:12.77.0 ...` for 12). Output on 2026-12-22:

```
== illuminate/support v12.77.0, laravel/ai v1.3.0
1. a non-static closure, as the docs would show it:
   resolved MyProvider; transcribe() -> "hello from mine"
2. a static closure:
   PHP warning: Cannot bind an instance to a static closure, this will be an error in PHP 9
   resolved    InvalidArgumentException: Instance driver [mine] is not supported.
== illuminate/support v13.48.0, laravel/ai v1.7.0
1. a non-static closure, as the docs would show it:
   resolved MyProvider; transcribe() -> "hello from mine"
2. a static closure:
   resolved MyProvider
```

```php
<?php
// usage: php repro-extend.php <dir containing vendor/>
// needs: laravel/ai illuminate/config illuminate/events ramsey/uuid (illuminate/container comes with them)
require $argv[1].'/vendor/autoload.php';

use Illuminate\Config\Repository;
use Illuminate\Container\Container;
use Illuminate\Contracts\Events\Dispatcher as DispatcherContract;
use Illuminate\Events\Dispatcher;
use Illuminate\Support\Collection;
use Laravel\Ai\AiManager;
use Laravel\Ai\Contracts\Files\TranscribableAudio;
use Laravel\Ai\Contracts\Gateway\TranscriptionGateway;
use Laravel\Ai\Contracts\Providers\TranscriptionProvider;
use Laravel\Ai\Providers\Concerns\GeneratesTranscriptions;
use Laravel\Ai\Providers\Concerns\HasTranscriptionGateway;
use Laravel\Ai\Providers\Provider;
use Laravel\Ai\Responses\Data\Meta;
use Laravel\Ai\Responses\Data\TranscriptionUsage;
use Laravel\Ai\Responses\TranscriptionResponse;

final class EchoGateway implements TranscriptionGateway
{
    public function generateTranscription(TranscriptionProvider $provider, string $model, TranscribableAudio $audio,
        ?string $language = null, bool $diarize = false, int $timeout = 30, array $providerOptions = []): TranscriptionResponse
    {
        return new TranscriptionResponse('hello from '.$provider->name(), new Collection, new TranscriptionUsage, new Meta($provider->name(), $model));
    }
}

final class MyProvider extends Provider implements TranscriptionProvider
{
    use GeneratesTranscriptions, HasTranscriptionGateway;
    public function __construct(protected array $config, protected DispatcherContract $events, TranscriptionGateway $g) { $this->transcriptionGateway = $g; }
    public function defaultTranscriptionModel(): string { return 'm'; }
}

$app = new Container;
Container::setInstance($app);
Illuminate\Support\Facades\Facade::setFacadeApplication($app);
$app->instance('config', new Repository(['ai' => ['providers' => ['mine' => ['driver' => 'mine', 'name' => 'mine']]]]));
$app->instance(AiManager::class, $manager = new AiManager($app));

echo "1. a non-static closure, as the docs would show it:\n";
$manager->extend('mine', fn ($app, array $config) => new MyProvider($config, new Dispatcher, new EchoGateway));
$provider = $manager->transcriptionProvider('mine');
echo '   resolved ', $provider::class, '; transcribe() -> "', $provider->transcribe(new Laravel\Ai\Files\LocalAudio('/tmp/a.wav'))->text, "\"\n";

echo "2. a static closure:\n";
$manager2 = new AiManager($app);
set_error_handler(function ($no, $msg) { echo "   PHP warning: $msg\n"; return true; });
$manager2->extend('mine', static fn ($app, array $config) => new MyProvider($config, new Dispatcher, new EchoGateway));
restore_error_handler();
try {
    echo '   resolved ', $manager2->transcriptionProvider('mine')::class, "\n";
} catch (Throwable $e) {
    echo '   ', $e::class, ': ', $e->getMessage(), "\n";
}
```

## What our code does about it

- `laravel/src/WhisperServiceProvider.php` line 44: `Ai::extend('whisper', fn(Container $app, array $config) => new WhisperProvider(...))` in `boot()`. The creator is a plain arrow function that uses neither `$this` nor `self::` (it calls the public static `WhisperServiceProvider::logger` elsewhere), because it is rebound to the manager and a `static` closure cannot be rebound on Laravel 12. Recorded in `laravel/AGENTS.md`.
- `WhisperProvider` (`laravel/src/WhisperProvider.php`): `extends Provider implements TranscriptionProvider`, uses `GeneratesTranscriptions` and `HasTranscriptionGateway`, and takes a `TranscriptionGateway`; it is the working shape of the example above.
- Nothing documented told us any of this; it came from reading `AiManager`, `MultipleInstanceManager` and the traits.

## Proposed shape

A short "Custom providers" subsection next to "On-Demand Providers" in `ai-sdk.md`: where to call `Ai::extend` (a service provider's `boot`), the creator's `($app, array $config)` signature, the `driver` key in `config/ai.php`, what to return (a `Provider` that implements the capability contracts, with a pointer to the provider and gateway contracts), the closure-binding note above, and a note on which contracts a failover list needs (`FailoverableException`). The verified example above is a starting point; the maintainer writes the section and the PR description.

Offer, only if welcomed: a docs PR for the section, written and reviewed by the maintainer.

## What would let us remove the workaround

The register row's removal condition: `Ai::extend` is documented and its closure binding is stable. Then the constraint note in `laravel/AGENTS.md` and the "must not use `$this` or `self::`" rule in `WhisperServiceProvider` can be relaxed to whatever the docs promise.

## What the agent did not verify

- The binding behaviour on Laravel 12 versions other than 12.77.0 (it is the newest tag; the `12.x` branch has the same line).
- That route 2 (a PR without an issue) is acceptable to the docs maintainers.
