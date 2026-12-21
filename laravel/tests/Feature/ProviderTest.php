<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Feature;

use Illuminate\Queue\Events\WorkerStarting;
use Illuminate\Support\Facades\Event;
use Illuminate\Support\Facades\Cache;
use Laravel\Ai\Events\ProviderFailedOver;
use Laravel\Ai\Exceptions\FailoverableException;
use Laravel\Ai\Providers\Provider;
use Laravel\Ai\Transcription;
use Sussurrante\Whisper\Laravel\Tests\Support\RecordingLog;
use Sussurrante\Whisper\ErrorCategory;
use Sussurrante\Whisper\Exception\Failure;
use Sussurrante\Whisper\Exception\InvalidUsage;
use Sussurrante\Whisper\Laravel\Facades\Whisper;
use Sussurrante\Whisper\Laravel\Tests\TestCase;
use Sussurrante\Whisper\Laravel\WhisperProvider;
use Sussurrante\Whisper\Laravel\WhisperTranscriptionResponse;
use Sussurrante\Whisper\Laravel\WhisperUnavailable;
use Sussurrante\Whisper\Transcriber;
use Sussurrante\Whisper\Transcript;
use Sussurrante\Whisper\Whisper as Sdk;

final class ProviderTest extends TestCase
{
    private function wav(): string
    {
        $path = tempnam(sys_get_temp_dir(), 'whisper-test-');
        file_put_contents($path, 'not really audio: the fake never reads it');
        $this->beforeApplicationDestroyed(fn() => @unlink($path));

        return $path;
    }

    private function assertCalled(\Sussurrante\Whisper\FakeTranscriber $fake, callable $predicate): void
    {
        $fake->assertTranscribed($predicate);
        $this->addToAssertionCount(1);
    }

    // ---- registration and the process-wide Whisper ----

    public function test_one_whisper_singleton_is_bound_to_transcriber(): void
    {
        $this->assertInstanceOf(Sdk::class, $this->app->make(Transcriber::class));
        $this->assertSame($this->app->make(Transcriber::class), $this->app->make(Transcriber::class));
        $this->assertSame($this->app->make(Sdk::class), $this->app->make(Transcriber::class));
    }

    public function test_config_whisper_php_feeds_the_sdk_and_the_cache_root_defaults_to_storage(): void
    {
        $this->assertSame(storage_path('whisper'), $this->app->make(Sdk::class)->models()->cacheRoot());
    }

    public function test_settings_from_config_reach_the_sdk(): void
    {
        config(['whisper.cache_root' => '/srv/whisper-cache', 'whisper.adapter' => 'process']);

        $whisper = $this->app->make(Sdk::class);

        $this->assertSame('/srv/whisper-cache', $whisper->models()->cacheRoot());
        $this->assertSame('process', $whisper->environment()->adapter);
    }

    public function test_a_non_numeric_threads_or_timeout_setting_is_invalid_options_not_zero(): void
    {
        config(['whisper.threads' => 'many']);

        try {
            $this->app->make(Sdk::class);
            $this->fail('expected InvalidUsage');
        } catch (InvalidUsage $e) {
            $this->assertSame(ErrorCategory::InvalidOptions, $e->category());
            $this->assertStringContainsString('WHISPER_THREADS', $e->getMessage());
        }
    }

    public function test_the_config_file_is_publishable(): void
    {
        $this->artisan('vendor:publish', ['--tag' => 'whisper-config', '--force' => true])->assertSuccessful();
        $this->assertFileExists(config_path('whisper.php'));
        @unlink(config_path('whisper.php'));
    }

    public function test_the_provider_resolves_by_name_with_no_entry_and_by_an_entry_with_the_driver(): void
    {
        $this->assertInstanceOf(WhisperProvider::class, $this->app->make(\Laravel\Ai\AiManager::class)->instance('whisper'));

        config(['ai.providers.local-stt' => ['driver' => 'whisper', 'models' => ['transcription' => ['default' => 'tiny']]]]);
        $provider = $this->app->make(\Laravel\Ai\AiManager::class)->instance('local-stt');

        $this->assertInstanceOf(WhisperProvider::class, $provider);
        $this->assertSame('tiny', $provider->defaultTranscriptionModel());
    }

    public function test_the_default_model_follows_entry_then_config_then_the_registry(): void
    {
        $mk = fn(array $entry) => new WhisperProvider(['name' => 'whisper', 'driver' => 'whisper', ...$entry], $this->app->make(\Illuminate\Contracts\Events\Dispatcher::class), new \Sussurrante\Whisper\Laravel\WhisperGateway(new \Sussurrante\Whisper\FakeTranscriber()));

        $this->assertSame(\Sussurrante\Whisper\Models\Registry::embedded()->default(), $mk([])->defaultTranscriptionModel());
        config(['whisper.model' => 'small']);
        $this->assertSame('small', $mk([])->defaultTranscriptionModel());
        $this->assertSame('tiny', $mk(['models' => ['transcription' => ['default' => 'tiny']]])->defaultTranscriptionModel());
    }

    public function test_the_model_argument_wins_and_reaches_the_sdk(): void
    {
        $fake = Whisper::fake();

        Transcription::fromPath($this->wav())->generate(provider: 'whisper', model: 'tiny');

        $this->assertCalled($fake, fn($a, array $o) => $o['model'] === 'tiny');
    }

    public function test_the_registry_default_is_used_when_nothing_names_a_model(): void
    {
        $fake = Whisper::fake();

        Transcription::fromPath($this->wav())->generate(provider: 'whisper');

        $default = \Sussurrante\Whisper\Models\Registry::embedded()->default();
        $this->assertCalled($fake, fn($a, array $o) => $o['model'] === $default);
    }

    // ---- laravel/ai features ----

    public function test_language_and_provider_options_flow_through_generate(): void
    {
        $fake = Whisper::fake();

        Transcription::fromPath($this->wav())->language('it')->withProviderOptions(['prompt' => 'Termini', 'threads' => 2])->generate(provider: 'whisper');

        $this->assertCalled($fake, fn($a, array $o) => $o['language'] === 'it' && $o['prompt'] === 'Termini' && $o['threads'] === 2);
    }

    public function test_the_closure_form_of_provider_options_works(): void
    {
        $fake = Whisper::fake();

        Transcription::fromPath($this->wav())->withProviderOptions(fn(Provider $p) => $p instanceof WhisperProvider ? ['prompt' => 'x'] : ['other' => 1])->generate(provider: 'whisper');

        $this->assertCalled($fake, fn($a, array $o) => $o['prompt'] === 'x');
    }

    public function test_queue_with_local_audio_runs_the_provider_in_the_worker(): void
    {
        config(['queue.default' => 'sync']);
        $fake = Whisper::fake()->queue(new Transcript('queued', 'it', null, 1000, []));

        Transcription::fromPath($this->wav())->queue(provider: 'whisper')->then(function ($response): void {
            Cache::put('whisper-test-queued', [$response::class, $response->text, $response->language]);
        });

        $this->assertSame([WhisperTranscriptionResponse::class, 'queued', 'it'], Cache::get('whisper-test-queued'));
        $this->assertCalled($fake, fn() => true);
    }

    public function test_a_transcription_fake_may_hold_a_whisper_response_which_comes_back_unchanged(): void
    {
        $response = WhisperTranscriptionResponse::fake('Fake text', 'it', 0.8);
        Transcription::fake([$response]);

        $got = Transcription::fromPath($this->wav())->generate(provider: 'whisper');

        $this->assertSame($response, $got);
        $this->assertSame('it', $got->language);
        $this->assertSame(0.8, $got->languageProbability);
    }

    public function test_the_fake_response_defaults_and_segments(): void
    {
        $r = WhisperTranscriptionResponse::fake('hi');
        $this->assertSame('en', $r->language);
        $this->assertNull($r->languageProbability);
        $this->assertSame([], $r->segments->all());

        $r = WhisperTranscriptionResponse::fake('hi there', 'en', null, [new \Sussurrante\Whisper\Segment(0, 2000, 'hi there')]);
        $this->assertSame(2.0, $r->segments[0]->endSeconds);
        $this->assertSame(2000, $r->transcript->durationMs);
        $this->assertSame(2.0, $r->usage->audioSeconds);
    }

    // ---- failover ----

    public function test_a_failoverable_error_fires_the_failover_event_and_is_logged_at_warning(): void
    {
        $log = RecordingLog::install($this->app);
        $events = [];
        Event::listen(ProviderFailedOver::class, function (ProviderFailedOver $e) use (&$events): void {
            $events[] = $e;
        });
        Whisper::fake()->queue(Failure::of(ErrorCategory::CoreNotInstalled, 'run whisper:install'));

        try {
            Transcription::fromPath($this->wav())->generate(provider: 'whisper');
            $this->fail('expected WhisperUnavailable');
        } catch (WhisperUnavailable $e) {
            $this->assertInstanceOf(FailoverableException::class, $e);
            $this->assertSame(ErrorCategory::CoreNotInstalled, $e->category());
        }

        $this->assertCount(1, $events);
        $this->assertCount(1, $log->messages('warning'));
        $this->assertStringContainsString('core_not_installed', $log->messages('warning')[0]);
        $this->assertSame('core_not_installed', array_values(array_filter($log->records, fn($r) => $r['level'] === 'warning'))[0]['context']['category']);
    }

    public function test_a_request_error_does_not_fail_over_and_logs_no_failover(): void
    {
        $log = RecordingLog::install($this->app);
        $events = [];
        Event::listen(ProviderFailedOver::class, function ($e) use (&$events): void {
            $events[] = $e;
        });
        Whisper::fake()->queue(Failure::of(ErrorCategory::AudioCorrupt, 'corrupt'));

        try {
            Transcription::fromPath($this->wav())->generate(provider: 'whisper');
            $this->fail('expected AudioException');
        } catch (\Sussurrante\Whisper\Exception\AudioException) {
        }

        $this->assertSame([], $events);
        $this->assertSame([], $log->messages('warning'));
    }

    public function test_diarize_through_generate_raises_unsupported_feature(): void
    {
        Whisper::fake();

        try {
            Transcription::fromPath($this->wav())->diarize()->generate(provider: 'whisper');
            $this->fail('expected an exception');
        } catch (\Sussurrante\Whisper\Laravel\UnsupportedFeature $e) {
            $this->assertInstanceOf(InvalidUsage::class, $e);
        }
    }

    // ---- preload ----

    public function test_preload_is_off_by_default(): void
    {
        $fake = Whisper::fake();

        event(new WorkerStarting('redis', 'default', new \Illuminate\Queue\WorkerOptions()));

        $this->assertSame([], $fake->preloads());
    }

    public function test_preload_on_the_queue_worker_starting_event_when_enabled(): void
    {
        config(['whisper.preload' => true, 'whisper.model' => 'tiny']);
        $fake = Whisper::fake();

        event(new WorkerStarting('redis', 'default', new \Illuminate\Queue\WorkerOptions()));

        $this->assertSame(['tiny'], $fake->preloads());
    }

    public function test_preload_on_the_octane_worker_starting_event_when_enabled(): void
    {
        config(['whisper.preload' => true]);
        $fake = Whisper::fake();

        // Octane is not a dependency: its event is listened to by name.
        event('Laravel\Octane\Events\WorkerStarting', [new \stdClass()]);

        $this->assertSame([null], $fake->preloads());
    }

    public function test_a_failing_preload_is_logged_and_does_not_stop_the_worker(): void
    {
        config(['whisper.preload' => true]);
        $log = RecordingLog::install($this->app);
        $this->app->instance(Transcriber::class, new \Sussurrante\Whisper\FakeTranscriber());
        $fake = new class implements Transcriber {
            public function transcribe(string|\Sussurrante\Whisper\Audio $audio, ?string $model = null, ?string $language = null, ?string $prompt = null, ?int $threads = null, ?float $timeout = null): Transcript
            {
                throw new \LogicException();
            }

            public function preload(?string $model = null): void
            {
                throw Failure::of(ErrorCategory::ModelMissing, 'no model');
            }

            public function release(): void {}
        };
        $this->app->instance(Transcriber::class, $fake);

        event(new WorkerStarting('redis', 'default', new \Illuminate\Queue\WorkerOptions()));

        $this->assertCount(1, $log->messages('warning'));
        $this->assertStringContainsString('model_missing', $log->messages('warning')[0]);
    }

    // ---- logging ----

    public function test_the_first_model_swap_in_a_worker_is_logged_at_info_once(): void
    {
        $log = RecordingLog::install($this->app);
        Whisper::fake();

        foreach (['tiny', 'tiny', 'base', 'tiny', 'base'] as $model) {
            Transcription::fromPath($this->wav())->generate(provider: 'whisper', model: $model);
        }

        $swaps = array_filter($log->messages('info'), fn($m) => str_contains($m, 'swapped'));
        $this->assertCount(1, $swaps);
    }

    public function test_a_swap_between_two_provider_entries_with_different_models_is_logged_once(): void
    {
        config(['ai.providers.stt-fast' => ['driver' => 'whisper', 'models' => ['transcription' => ['default' => 'tiny']]],
            'ai.providers.stt-accurate' => ['driver' => 'whisper', 'models' => ['transcription' => ['default' => 'small']]]]);
        $log = RecordingLog::install($this->app);
        Whisper::fake();

        foreach (['stt-fast', 'stt-accurate', 'stt-fast', 'stt-accurate'] as $name) {
            Transcription::fromPath($this->wav())->generate(provider: $name);
        }

        $this->assertCount(1, array_filter($log->messages('info'), fn($m) => str_contains($m, 'swapped')));
    }

    // ---- failover really happens ----

    private function backup(?int &$calls): void
    {
        $calls = 0;
        $gateway = new class ($calls) implements \Laravel\Ai\Contracts\Gateway\TranscriptionGateway {
            public function __construct(private int &$calls) {}

            public function generateTranscription(\Laravel\Ai\Contracts\Providers\TranscriptionProvider $provider, string $model, \Laravel\Ai\Contracts\Files\TranscribableAudio $audio, ?string $language = null, bool $diarize = false, int $timeout = 30, array $providerOptions = []): \Laravel\Ai\Responses\TranscriptionResponse
            {
                $this->calls++;

                return new \Laravel\Ai\Responses\TranscriptionResponse('from the backup', new \Illuminate\Support\Collection(), new \Laravel\Ai\Responses\Data\TranscriptionUsage(), new \Laravel\Ai\Responses\Data\Meta('backup', $model));
            }
        };
        config(['ai.providers.backup' => ['driver' => 'backup']]);
        \Laravel\Ai\Ai::extend('backup', fn($app, array $config) => new class ($config, $app->make(\Illuminate\Contracts\Events\Dispatcher::class), $gateway) extends \Laravel\Ai\Providers\Provider implements \Laravel\Ai\Contracts\Providers\TranscriptionProvider {
            use \Laravel\Ai\Providers\Concerns\GeneratesTranscriptions;
            use \Laravel\Ai\Providers\Concerns\HasTranscriptionGateway;

            public function __construct(protected array $config, protected \Illuminate\Contracts\Events\Dispatcher $events, \Laravel\Ai\Contracts\Gateway\TranscriptionGateway $gateway)
            {
                $this->transcriptionGateway = $gateway;
            }

            public function defaultTranscriptionModel(): string
            {
                return 'backup-model';
            }
        });
    }

    public function test_a_failoverable_whisper_error_moves_on_to_the_next_provider_and_logs_the_failover(): void
    {
        $this->backup($calls);
        $log = RecordingLog::install($this->app);
        Whisper::fake()->queue(Failure::of(ErrorCategory::ModelMissing, 'run whisper:install'));

        $response = Transcription::fromPath($this->wav())->generate(provider: ['whisper', 'backup']);

        $this->assertSame('from the backup', $response->text);
        $this->assertSame(1, $calls);
        $this->assertCount(1, $log->messages('warning'));
        $this->assertStringContainsString('model_missing', $log->messages('warning')[0]);
        $this->assertNull($response->language ?? null);
    }

    public function test_diarize_moves_on_to_a_provider_that_may_support_it(): void
    {
        $this->backup($calls);
        $log = RecordingLog::install($this->app);
        $fake = Whisper::fake();

        $response = Transcription::fromPath($this->wav())->diarize()->generate(provider: ['whisper', 'backup']);

        $this->assertSame('from the backup', $response->text);
        $fake->assertNothingTranscribed();
        $this->assertStringContainsString('invalid_options', $log->messages('warning')[0]);
    }

    public function test_a_request_error_stops_the_chain_and_the_backup_is_never_called(): void
    {
        $this->backup($calls);
        Whisper::fake()->queue(Failure::of(ErrorCategory::AudioCorrupt, 'corrupt'));

        try {
            Transcription::fromPath($this->wav())->generate(provider: ['whisper', 'backup']);
            $this->fail('expected AudioException');
        } catch (\Sussurrante\Whisper\Exception\AudioException) {
        }

        $this->assertSame(0, $calls);
    }
}
