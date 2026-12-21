<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Feature;

use Illuminate\Support\Facades\Storage;
use Laravel\Ai\Transcription;
use Sussurrante\Whisper\Audio;
use Sussurrante\Whisper\Laravel\Facades\Whisper;
use Sussurrante\Whisper\Laravel\Tests\TestCase;
use Sussurrante\Whisper\Laravel\WhisperTranscriptionResponse;
use Sussurrante\Whisper\Segment;
use Sussurrante\Whisper\Transcript;

final class ZeroConfigTest extends TestCase
{
    public function test_generate_with_provider_whisper_works_with_no_ai_config_entry(): void
    {
        $this->assertNull(config('ai.providers.whisper'));
        $fake = Whisper::fake()->queue(new Transcript('Hello there.', 'en', 0.98, 2500, [new Segment(0, 2500, 'Hello there.')]));
        Storage::fake('local');
        Storage::disk('local')->put('x.mp3', 'bytes');

        $response = Transcription::fromStorage('x.mp3', 'local')->generate(provider: 'whisper');

        $this->assertInstanceOf(WhisperTranscriptionResponse::class, $response);
        $this->assertSame('Hello there.', $response->text);
        $this->assertSame('en', $response->language);
        $this->assertSame(0.98, $response->languageProbability);
        $this->assertSame(2.5, $response->usage->audioSeconds);
        $this->assertSame('whisper', $response->meta->provider);
        $this->assertSame(0.0, $response->segments[0]->startSeconds);
        $this->assertSame(2.5, $response->segments[0]->endSeconds);
        $this->assertSame('', $response->segments[0]->speaker);
        $this->assertSame('Hello there.', $response->transcript->text);
        $fake->assertTranscribed(fn(Audio $a) => $a->path === Storage::disk('local')->path('x.mp3'));
    }
}
