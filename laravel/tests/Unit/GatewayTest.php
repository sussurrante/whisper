<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Unit;

use Illuminate\Contracts\Events\Dispatcher;
use Illuminate\Http\Client\Request;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Storage;
use Laravel\Ai\Files\Base64Audio;
use Laravel\Ai\Files\LocalAudio;
use Laravel\Ai\Files\RemoteAudio;
use Laravel\Ai\Files\StoredAudio;
use PHPUnit\Framework\Attributes\DataProvider;
use Sussurrante\Whisper\Audio;
use Sussurrante\Whisper\ErrorCategory;
use Sussurrante\Whisper\Exception\Failure;
use Sussurrante\Whisper\Exception\InvalidUsage;
use Sussurrante\Whisper\Exception\WhisperException;
use Sussurrante\Whisper\FakeTranscriber;
use Sussurrante\Whisper\Laravel\Tests\TestCase;
use Sussurrante\Whisper\Laravel\UnsupportedFeature;
use Sussurrante\Whisper\Laravel\WhisperGateway;
use Sussurrante\Whisper\Laravel\WhisperProvider;
use Sussurrante\Whisper\Laravel\WhisperTranscriptionResponse;
use Sussurrante\Whisper\Laravel\WhisperUnavailable;
use Sussurrante\Whisper\Transcript;

final class GatewayTest extends TestCase
{
    private FakeTranscriber $fake;

    private WhisperGateway $gateway;

    private WhisperProvider $provider;

    protected function setUp(): void
    {
        parent::setUp();
        $this->fake = new FakeTranscriber();
        $this->gateway = new WhisperGateway($this->fake);
        $this->provider = $this->provider([]);
    }

    /** @param array<string, mixed> $entry */
    private function provider(array $entry): WhisperProvider
    {
        return new WhisperProvider(['driver' => 'whisper', 'name' => 'whisper', ...$entry], $this->app->make(Dispatcher::class), $this->gateway);
    }

    private function transcribe(\Laravel\Ai\Contracts\Files\TranscribableAudio $audio, ?string $language = null, bool $diarize = false, int $timeout = 30, array $options = [], ?WhisperProvider $provider = null): WhisperTranscriptionResponse
    {
        return $this->gateway->generateTranscription($provider ?? $this->provider, 'base', $audio, $language, $diarize, $timeout, $options);
    }

    private function inMemoryDisk(): \Illuminate\Filesystem\FilesystemAdapter
    {
        $adapter = new \League\Flysystem\InMemory\InMemoryFilesystemAdapter();

        return new \Illuminate\Filesystem\FilesystemAdapter(new \League\Flysystem\Filesystem($adapter), $adapter);
    }

    /** @return array{model: ?string, language: ?string, prompt: ?string, threads: ?int, timeout: ?float} */
    private function lastOptions(): array
    {
        return $this->fake->calls()[count($this->fake->calls()) - 1]['options'];
    }

    // ---- the five audio sources ----

    public function test_a_local_path_goes_straight_in(): void
    {
        $this->transcribe(new LocalAudio('/tmp/a.mp3'));

        $this->assertSame('/tmp/a.mp3', $this->fake->calls()[0]['audio']->path);
    }

    public function test_a_stored_file_on_a_local_disk_is_used_in_place(): void
    {
        Storage::fake('local');
        Storage::disk('local')->put('x.mp3', 'bytes');

        $this->transcribe(new StoredAudio('x.mp3', 'local'));

        $this->assertSame(Storage::disk('local')->path('x.mp3'), $this->fake->calls()[0]['audio']->path);
    }

    public function test_a_stored_file_on_another_disk_is_streamed_to_a_temp_file_deleted_afterwards(): void
    {
        $remote = $this->inMemoryDisk();
        $remote->put('b/x.mp3', 'streamed-bytes');
        Storage::set('cloud', $remote);
        $seen = null;
        $this->fake->queue(function (Audio $audio) use (&$seen): Transcript {
            $seen = ['path' => $audio->path, 'content' => file_get_contents((string) $audio->path)];

            return new Transcript('t', 'en', null, 0, []);
        });

        $this->transcribe(new StoredAudio('b/x.mp3', 'cloud'));

        $this->assertSame('streamed-bytes', $seen['content']);
        $this->assertStringStartsWith(sys_get_temp_dir(), $seen['path']);
        $this->assertFileDoesNotExist($seen['path']);
    }

    public function test_the_temp_file_is_deleted_when_the_transcription_fails(): void
    {
        $remote = $this->inMemoryDisk();
        $remote->put('x.mp3', 'bytes');
        Storage::set('cloud', $remote);
        $path = null;
        $this->fake->queue(function (Audio $audio) use (&$path): Transcript {
            $path = $audio->path;
            throw Failure::of(ErrorCategory::AudioCorrupt, 'bad');
        });

        try {
            $this->transcribe(new StoredAudio('x.mp3', 'cloud'));
            $this->fail('expected an exception');
        } catch (WhisperException) {
        }

        $this->assertNotNull($path);
        $this->assertFileDoesNotExist($path);
    }

    public function test_a_remote_file_comes_through_content_and_keeps_the_guarded_fetch(): void
    {
        Http::fake(['https://example.com/a.mp3' => Http::response('remote-bytes', 200, ['Content-Type' => 'audio/mpeg'])]);

        $this->transcribe(new RemoteAudio('https://example.com/a.mp3'));

        $this->assertSame('remote-bytes', $this->fake->calls()[0]['audio']->bytes);
        Http::assertSent(fn(Request $r) => $r->url() === 'https://example.com/a.mp3');
    }

    public function test_the_guard_still_refuses_an_internal_url(): void
    {
        Http::fake();

        $this->expectException(\InvalidArgumentException::class);
        $this->transcribe(new RemoteAudio('http://127.0.0.1/a.mp3'));
    }

    public function test_base64_becomes_a_buffer(): void
    {
        $this->transcribe(new Base64Audio(base64_encode('raw-bytes'), 'audio/mpeg'));

        $this->assertSame('raw-bytes', $this->fake->calls()[0]['audio']->bytes);
    }

    // ---- options ----

    public function test_the_model_language_and_provider_options_reach_the_sdk(): void
    {
        $this->transcribe(new LocalAudio('/tmp/a.wav'), 'it', false, 30, ['prompt' => 'Termini: Whisper', 'threads' => 3]);

        $this->assertSame(['model' => 'base', 'language' => 'it', 'prompt' => 'Termini: Whisper', 'threads' => 3, 'timeout' => null], $this->lastOptions());
    }

    public function test_language_auto_means_detect(): void
    {
        $this->transcribe(new LocalAudio('/tmp/a.wav'), 'auto');

        $this->assertNull($this->lastOptions()['language']);
    }

    public function test_an_unknown_provider_option_is_rejected_naming_the_key_and_the_closure_form(): void
    {
        try {
            $this->transcribe(new LocalAudio('/tmp/a.wav'), options: ['temperature' => 0.2]);
            $this->fail('expected InvalidUsage');
        } catch (InvalidUsage $e) {
            $this->assertSame(ErrorCategory::InvalidOptions, $e->category());
            $this->assertStringContainsString("'temperature'", $e->getMessage());
            $this->assertStringContainsString('closure', $e->getMessage());
        }
        $this->fake->assertNothingTranscribed();
    }

    public function test_a_provider_option_of_the_wrong_type_is_invalid_options(): void
    {
        $this->expectException(InvalidUsage::class);
        $this->transcribe(new LocalAudio('/tmp/a.wav'), options: ['threads' => 'many']);
    }

    public function test_the_entry_threads_apply_unless_the_call_sets_them(): void
    {
        $entry = $this->provider(['threads' => 2]);

        $this->transcribe(new LocalAudio('/tmp/a.wav'), provider: $entry);
        $this->assertSame(2, $this->lastOptions()['threads']);

        $this->transcribe(new LocalAudio('/tmp/a.wav'), options: ['threads' => 5], provider: $entry);
        $this->assertSame(5, $this->lastOptions()['threads']);
    }

    // ---- timeout (ADR 0009) ----

    public function test_a_request_timeout_of_30_counts_as_unset(): void
    {
        $this->transcribe(new LocalAudio('/tmp/a.wav'), timeout: 30);

        $this->assertNull($this->lastOptions()['timeout']);
    }

    public function test_a_request_timeout_other_than_30_is_honoured(): void
    {
        $this->transcribe(new LocalAudio('/tmp/a.wav'), timeout: 120, provider: $this->provider(['timeout' => 600]));

        $this->assertSame(120.0, $this->lastOptions()['timeout']);
    }

    public function test_an_unset_request_timeout_falls_back_to_the_entry_timeout(): void
    {
        $this->transcribe(new LocalAudio('/tmp/a.wav'), timeout: 30, provider: $this->provider(['timeout' => 600]));

        $this->assertSame(600.0, $this->lastOptions()['timeout']);
    }

    // ---- response ----

    public function test_the_response_carries_text_segments_usage_meta_language_and_the_transcript(): void
    {
        $transcript = new Transcript('Ciao mondo', 'it', 0.91, 4200, [new \Sussurrante\Whisper\Segment(0, 1500, 'Ciao'), new \Sussurrante\Whisper\Segment(1500, 4200, 'mondo')], ['threads' => 4]);
        $this->fake->queue($transcript);

        $r = $this->transcribe(new LocalAudio('/tmp/a.wav'));

        $this->assertSame('Ciao mondo', $r->text);
        $this->assertSame([['Ciao', '', 0.0, 1.5], ['mondo', '', 1.5, 4.2]], $r->segments->map(fn($s) => [$s->text, $s->speaker, $s->startSeconds, $s->endSeconds])->all());
        $this->assertSame(4.2, $r->usage->audioSeconds);
        $this->assertSame('whisper', $r->meta->provider);
        $this->assertSame('base', $r->meta->model);
        $this->assertSame('it', $r->language);
        $this->assertSame(0.91, $r->languageProbability);
        $this->assertSame($transcript, $r->transcript);
        $this->assertNull($r->raw ?? null);
    }

    // ---- failover (ADR 0009's two lists) ----

    /** @return array<string, array{ErrorCategory, bool}> */
    public static function categories(): array
    {
        $fails = ['platform_unsupported', 'cpu_unsupported', 'adapter_unavailable', 'core_not_installed', 'core_verification_failed', 'core_version_mismatch',
            'model_missing', 'model_corrupt', 'model_format_unsupported', 'model_load_failed',
            'audio_unsupported', 'timeout', 'core_crashed', 'inference_failed', 'internal'];
        $stays = ['invalid_options', 'unknown_model', 'audio_unreadable', 'audio_corrupt', 'decoder_failed', 'aborted',
            // The model-management group is in neither list; it cannot occur on a transcription call.
            'download_failed', 'verification_failed', 'insufficient_disk_space', 'offline', 'cache_unusable'];
        $cases = [];
        foreach ($fails as $c) {
            $cases[$c] = [ErrorCategory::from($c), true];
        }
        foreach ($stays as $c) {
            $cases[$c] = [ErrorCategory::from($c), false];
        }

        return $cases;
    }

    public function test_the_lists_cover_every_category(): void
    {
        $this->assertCount(count(ErrorCategory::cases()), self::categories());
    }

    #[DataProvider('categories')]
    public function test_each_category_fails_over_or_is_rethrown_as_the_lists_say(ErrorCategory $category, bool $failsOver): void
    {
        $original = Failure::of($category, 'boom');
        $this->fake->queue($original);

        try {
            $this->transcribe(new LocalAudio('/tmp/a.wav'));
            $this->fail('expected an exception');
        } catch (\Throwable $e) {
            if ($failsOver) {
                $this->assertInstanceOf(WhisperUnavailable::class, $e);
                $this->assertInstanceOf(\Laravel\Ai\Exceptions\FailoverableException::class, $e);
                $this->assertInstanceOf(WhisperException::class, $e);
                $this->assertSame($category, $e->category());
                $this->assertSame($original, $e->getPrevious());
            } else {
                $this->assertSame($original, $e);
                $this->assertNotInstanceOf(\Laravel\Ai\Exceptions\FailoverableException::class, $e);
            }
        }
    }

    public function test_diarize_is_unsupported_and_fails_over(): void
    {
        try {
            $this->transcribe(new LocalAudio('/tmp/a.wav'), diarize: true);
            $this->fail('expected UnsupportedFeature');
        } catch (UnsupportedFeature $e) {
            $this->assertInstanceOf(\Laravel\Ai\Exceptions\FailoverableException::class, $e);
            $this->assertInstanceOf(InvalidUsage::class, $e);
            $this->assertSame(ErrorCategory::InvalidOptions, $e->category());
        }
        $this->fake->assertNothingTranscribed();
    }

    public function test_a_failure_that_is_not_the_sdks_is_rethrown_unchanged(): void
    {
        $boom = new \RuntimeException('disk gone');
        $this->fake->queue($boom);

        try {
            $this->transcribe(new LocalAudio('/tmp/a.wav'));
            $this->fail('expected an exception');
        } catch (\RuntimeException $e) {
            $this->assertSame($boom, $e);
        }
    }
}
