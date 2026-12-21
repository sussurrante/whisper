<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Feature;

use Illuminate\Support\Facades\Artisan;
use Sussurrante\Whisper\Audio;
use Sussurrante\Whisper\ErrorCategory;
use Sussurrante\Whisper\Exception\Failure;
use Sussurrante\Whisper\Laravel\Facades\Whisper;
use Sussurrante\Whisper\Laravel\Tests\TestCase;
use Sussurrante\Whisper\Segment;
use Sussurrante\Whisper\Transcript;

/** Through laravel/ai's real path (`Transcription::fromPath()->generate(provider: ...)`) over a FakeTranscriber. */
final class TranscribeCommandTest extends TestCase
{
    private string $file;

    protected function setUp(): void
    {
        parent::setUp();
        $this->file = tempnam(sys_get_temp_dir(), 'whisper-t') . '.wav';
        file_put_contents($this->file, 'not really audio');
    }

    protected function tearDown(): void
    {
        @unlink($this->file);
        parent::tearDown();
    }

    private function transcript(): Transcript
    {
        return new Transcript('Hello there.', 'en', 0.98, 2500, [new Segment(0, 2500, 'Hello there.')], ['threads' => 4, 'core_ms' => 120]);
    }

    public function test_it_is_registered(): void
    {
        $this->assertArrayHasKey('whisper:transcribe', Artisan::all());
    }

    public function test_it_prints_the_text_and_the_language_through_the_whisper_provider(): void
    {
        $fake = Whisper::fake()->queue($this->transcript());

        $this->artisan('whisper:transcribe', ['file' => $this->file])
            ->assertExitCode(0)
            ->expectsOutputToContain('Hello there.')
            ->expectsOutputToContain('language: en (0.98), 2.5 s of audio, 1 segment');

        $fake->assertTranscribed(fn(Audio $a, array $o) => $a->path === $this->file && $o['language'] === null);
    }

    public function test_model_and_language_are_passed_on(): void
    {
        $fake = Whisper::fake()->queue($this->transcript());

        $this->artisan('whisper:transcribe', ['file' => $this->file, '--model' => 'small', '--language' => 'it'])->assertExitCode(0);

        $fake->assertTranscribed(fn(Audio $a, array $o) => $o['model'] === 'small' && $o['language'] === 'it');
    }

    public function test_json_prints_the_transcript_and_diagnostics_only_with_v(): void
    {
        Whisper::fake()->queue($this->transcript(), $this->transcript());

        Artisan::call('whisper:transcribe', ['file' => $this->file, '--json' => true]);
        $plain = json_decode(Artisan::output(), true, 512, JSON_THROW_ON_ERROR);
        Artisan::call('whisper:transcribe', ['file' => $this->file, '--json' => true, '-v' => true]);
        $verbose = json_decode(Artisan::output(), true, 512, JSON_THROW_ON_ERROR);

        $this->assertSame('Hello there.', $plain['text']);
        $this->assertSame('en', $plain['language']);
        $this->assertSame(2500, $plain['duration_ms']);
        $this->assertArrayNotHasKey('diagnostics', $plain);
        $this->assertSame(['threads' => 4, 'core_ms' => 120], $verbose['diagnostics']);
    }

    public function test_v_shows_the_diagnostics_in_the_text_form(): void
    {
        Whisper::fake()->queue($this->transcript());

        $this->artisan('whisper:transcribe', ['file' => $this->file, '-v' => true])->expectsOutputToContain('diagnostics: {"threads":4,"core_ms":120}');
    }

    public function test_a_missing_file_exits_1(): void
    {
        $this->artisan('whisper:transcribe', ['file' => '/no/such/file.wav'])->assertExitCode(1)->expectsOutputToContain('not a readable file');
    }

    public function test_an_sdk_failure_exits_1_with_its_category(): void
    {
        Whisper::fake()->queue(Failure::of(ErrorCategory::AudioCorrupt, 'the file is damaged'));

        $this->artisan('whisper:transcribe', ['file' => $this->file])->assertExitCode(1)->expectsOutputToContain('audio_corrupt: the file is damaged');
    }

    public function test_a_failoverable_failure_arrives_wrapped_and_still_names_the_category(): void
    {
        Whisper::fake()->queue(Failure::of(ErrorCategory::ModelMissing, 'no such model'));

        $this->artisan('whisper:transcribe', ['file' => $this->file])->assertExitCode(1)->expectsOutputToContain('model_missing');
    }
}
