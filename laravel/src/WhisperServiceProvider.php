<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel;

use Illuminate\Contracts\Container\Container;
use Illuminate\Contracts\Events\Dispatcher;
use Illuminate\Queue\Events\WorkerStarting;
use Illuminate\Support\ServiceProvider;
use Laravel\Ai\Ai;
use Laravel\Ai\Events\ProviderFailedOver;
use Sussurrante\Whisper\Config;
use Sussurrante\Whisper\Laravel\Doctor\HostFacts;
use Sussurrante\Whisper\Laravel\Doctor\WhisperHostFacts;
use Sussurrante\Whisper\ErrorCategory;
use Sussurrante\Whisper\Exception\Failure;
use Sussurrante\Whisper\Exception\WhisperException;
use Sussurrante\Whisper\Transcriber;
use Sussurrante\Whisper\Whisper;

final class WhisperServiceProvider extends ServiceProvider
{
    public function register(): void
    {
        $this->mergeConfigFrom(__DIR__ . '/../config/whisper.php', 'whisper');

        // One Whisper per process (it holds the loaded model), bound to the Transcriber contract.
        $this->app->singleton(Whisper::class, fn(Container $app) => Whisper::fromConfig($this->sdkConfig($app)));
        $this->app->singleton(ModelSwapLog::class, fn(Container $app) => new ModelSwapLog(self::logger($app)));
        $this->app->singleton(Transcriber::class, fn(Container $app) => $app->make(Whisper::class));
        $this->app->bind(HostFacts::class, fn(Container $app) => new WhisperHostFacts(
            $app->make(Whisper::class),
            $app->make(Transcriber::class),
            $app->make('config'),
            (string) $app->make('config')->get('app.env', 'production'),
        ));
    }

    public function boot(): void
    {
        $this->publishes([__DIR__ . '/../config/whisper.php' => config_path('whisper.php')], 'whisper-config');

        Ai::extend('whisper', fn(Container $app, array $config) => new WhisperProvider(
            $config,
            $app->make(Dispatcher::class),
            new WhisperGateway(static fn() => $app->make(Transcriber::class), $app->make(ModelSwapLog::class)),
        ));

        $events = $this->app->make(Dispatcher::class);
        $events->listen(ProviderFailedOver::class, fn(ProviderFailedOver $e) => (new LogFailover(self::logger($this->app)))->handle($e));
        // Opt-in preload on a queue worker and on an Octane worker (never under FPM).
        $events->listen([WorkerStarting::class, 'Laravel\Octane\Events\WorkerStarting'], fn() => $this->preload($this->app));

        if ($this->app->runningInConsole()) {
            $this->commands([Console\InstallCommand::class, Console\ModelsCommand::class, Console\DoctorCommand::class, Console\TranscribeCommand::class]);
        }
    }

    private function preload(Container $app): void
    {
        $config = $app->make('config');
        if (! filter_var($config->get('whisper.preload'), FILTER_VALIDATE_BOOLEAN)) {
            return;
        }
        $logger = self::logger($app);
        $started = hrtime(true);
        try {
            $app->make(Transcriber::class)->preload(self::text($config->get('whisper.model')));
            $logger->info(sprintf('whisper: preloaded the model in %d ms', intdiv((int) (hrtime(true) - $started), 1_000_000)));
        } catch (WhisperException $e) {
            // A worker that cannot preload still starts: the first job fails with the real category.
            $logger->warning("whisper: preload failed ({$e->category()->value}): {$e->getMessage()}");
        }
    }

    /** @internal */
    public static function logger(Container $app): object
    {
        return $app->make('log')->channel(self::text($app->make('config')->get('whisper.log_channel')));
    }

    private function sdkConfig(Container $app): Config
    {
        $c = $app->make('config');
        $ffmpeg = $c->get('whisper.ffmpeg');

        return new Config(
            adapter: self::text($c->get('whisper.adapter')) ?? 'auto',
            model: self::text($c->get('whisper.model')),
            threads: self::number($c->get('whisper.threads'), 'threads', true),
            timeout: self::number($c->get('whisper.timeout'), 'timeout', false),
            cacheRoot: self::text($c->get('whisper.cache_root')) ?? storage_path('whisper'),
            coreDir: self::text($c->get('whisper.core_dir')),
            ffmpeg: $ffmpeg === false ? false : self::text($ffmpeg),
            logger: self::logger($app),
            hfEndpoint: self::text($c->get('whisper.hf_endpoint')) ?? 'https://huggingface.co',
            hfToken: self::text($c->get('whisper.hf_token')),
            offline: ($o = $c->get('whisper.offline')) === null || $o === '' ? false : filter_var($o, FILTER_VALIDATE_BOOLEAN),
            // Explicit defaults, so the plain SDK's SUSSURRANTE_WHISPER_MIRROR does not leak into the app (#15 Q2).
            mirror: self::text($c->get('whisper.mirror')) ?? 'https://github.com',
        );
    }

    private static function number(mixed $value, string $name, bool $integer): int|float|null
    {
        $text = self::text($value);
        if ($text === null) {
            return null;
        }
        if (! is_numeric($text)) {
            throw Failure::of(ErrorCategory::InvalidOptions, "whisper.$name (WHISPER_" . strtoupper($name) . ") must be a number, got '$text'");
        }

        return $integer ? (int) $text : (float) $text;
    }

    /** An unset or empty environment value is "not set". */
    private static function text(mixed $value): ?string
    {
        return $value === null || $value === '' || $value === false ? null : (string) $value;
    }
}
