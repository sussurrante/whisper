# TARGET
- Recommended route: **a docs PR to `laravel/docs`, base branch `13.x`**, not an issue. Reasons: `laravel/docs` has issues disabled (`has_issues: false`); Laravel's contribution guide asks for pull requests rather than issues; recent AI SDK docs changes are all PRs titled `[13.x] Document ...` (e.g. #11383 on-demand providers, #11550 Laravel Cloud provider); only `13.x` has the provider sections (`12.x`'s `ai-sdk.md` has no "OpenAI-Compatible" or "On-Demand" section), so the PR goes to `13.x` only.
- PR URL: https://github.com/laravel/docs/compare (base `13.x`, file `ai-sdk.md`, new subsection right after "On-Demand Providers", which is at line 258 of 13.x commit e53aa7b71f4c66be6412ee2f7c64c09819a607b6)
- PR title: [13.x] Document custom providers registered with Ai::extend
- Fallback if you would rather ask first: an issue on laravel/ai (https://github.com/laravel/ai/issues/new, no template), title "Document `Ai::extend` for custom providers", with the "Facts" section below as the body. Expect it may be redirected to laravel/docs.
- Labels: none.
- Verified against: laravel/ai v1.7.0 (d9cee421b1097cc35b9697da8b69aae822d46799), laravel/docs `13.x` e53aa7b, laravel/framework v13.49.0 and v12.78.0, PHP 8.5.13, on 2026-12-22.
- POSTING CAVEAT: Laravel's guide says PR descriptions must be written entirely by the contributor, and AI-generated ones are closed. The docs section below is a starting point to verify, run and rewrite; the PR description is yours to write.

# FACTS (for the PR description or the issue body)

`Ai::extend($name, Closure $creator)` registers a custom provider driver, but it is not documented. `Ai` is a facade over `AiManager` (`src/Ai.php`, `@mixin AiManager`), which extends `Illuminate\Support\MultipleInstanceManager` (`src/AiManager.php` line 44); `extend` comes from the framework class. The laravel/ai test suite itself uses it (`tests/Helpers.php` line 28, `Ai::extend('text-only', ...)`).

- The creator is called with `($app, array $config)`; `$config` is the provider's entry in `config('ai.providers.<name>')` plus `name` (`AiManager::getInstanceConfig`, line 563). The entry's `driver` key picks the creator.
- It must return a `Laravel\Ai\Providers\Provider` that implements the capability contract(s) callers use. `AiManager::ensureProviderSupports` (line 519) throws `LogicException: Provider [<class>] does not support transcription generation.` (or the equivalent for another capability) otherwise.
- Closure binding: `MultipleInstanceManager::extend` rebinds the creator to the manager. On Laravel 12 (`illuminate/support` v12.78.0, newest 12.x tag, and the `12.x` branch) this is `$callback->bindTo($this, $this)`, so a `static` closure raises PHP's "Cannot bind an instance to a static closure" warning, the creator is stored as `null`, and resolving fails with `InvalidArgumentException: Instance driver [name] is not supported.` On Laravel 13 (v13.49.0, `RebindsCallbacksToSelf`) a `static` closure works. Inside the creator `$this` is the manager, not the service provider. So the docs example should use a non-static `fn`/`function` that does not use `$this`.
- Existing docs cover two config-driven routes only: "OpenAI-Compatible Providers" (13.x line 149) and "On-Demand Providers" with `Ai::build` (line 258). Neither covers a provider with its own gateway.
- Prior art: no open or closed issue or PR in laravel/ai or laravel/docs documents `Ai::extend` (searched "Ai::extend", "custom provider", "custom driver", "extend provider"). The closest are community code snippets inside laravel/ai #466 (Vertex AI) and #105 (runtime provider config), which call `AiManager::extend` in a service provider.

# PROPOSED SECTION (draft for `ai-sdk.md`, 13.x style; verify and rewrite)

````markdown
<a name="custom-providers"></a>
### Custom Providers

When a service is neither supported out of the box nor OpenAI-compatible, you may register your own provider driver using the `Ai::extend` method, typically within the `boot` method of a service provider. The closure receives the application and the provider's configuration array, and must return a provider instance:

```php
use Illuminate\Contracts\Foundation\Application;
use Laravel\Ai\Ai;

Ai::extend('acme', fn (Application $app, array $config) => new AcmeProvider(
    $config, $app->make(Dispatcher::class), new AcmeTranscriptionGateway,
));
```

Then reference the driver in your `config/ai.php` configuration file:

```php
'providers' => [
    'acme' => [
        'driver' => 'acme',
        'key' => env('ACME_API_KEY'),
    ],
],
```

The returned object must extend `Laravel\Ai\Providers\Provider` and implement the contract for each capability it offers, such as `TranscriptionProvider`; requesting a capability the provider does not implement throws a `LogicException`.

> [!NOTE]
> The closure is bound to the AI manager, so `$this` refers to the manager rather than your service provider. On Laravel 12, the closure may not be `static`.
````

The example above relies on a provider class that is not shown; the verified, runnable version is below.

# VERIFIED EXAMPLE (runs against laravel/ai v1.7.0)

```php
<?php
// php repro.php <dir containing vendor/>; needs laravel/ai, illuminate/config, illuminate/events, ramsey/uuid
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

$manager->extend('mine', fn ($app, array $config) => new MyProvider($config, new Dispatcher, new EchoGateway));
$p = $manager->transcriptionProvider('mine');
echo $p::class, ' -> "', $p->transcribe(new Laravel\Ai\Files\LocalAudio('/tmp/a.wav'))->text, "\"\n";

$m2 = new AiManager($app);
set_error_handler(function ($no, $msg) { echo "PHP warning: $msg\n"; return true; });
$m2->extend('mine', static fn ($app, array $config) => new MyProvider($config, new Dispatcher, new EchoGateway));
restore_error_handler();
try { echo $m2->transcriptionProvider('mine')::class, " (static closure resolved)\n"; }
catch (Throwable $e) { echo $e::class, ': ', $e->getMessage(), "\n"; }
```

Output on 2026-12-22 (re-run against laravel/ai v1.7.0 with illuminate/support v12.78.0, then v13.49.0): the non-static closure resolves and prints `hello from mine` on both; the `static` closure warns (`Cannot bind an instance to a static closure`) and fails with `Instance driver [mine] is not supported.` on 12, and resolves on 13.
