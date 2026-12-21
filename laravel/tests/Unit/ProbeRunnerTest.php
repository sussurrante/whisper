<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Unit;

use PHPUnit\Framework\TestCase;
use Sussurrante\Whisper\Audio;
use Sussurrante\Whisper\ErrorCategory;
use Sussurrante\Whisper\Exception\Failure;
use Sussurrante\Whisper\Exception\WhisperException;
use Sussurrante\Whisper\FakeTranscriber;
use Sussurrante\Whisper\Laravel\Doctor\ProbeRunner;
use Sussurrante\Whisper\Transcript;

final class ProbeRunnerTest extends TestCase
{
    public function test_it_reads_the_effective_threads_and_available_cores_from_the_diagnostics_of_a_silent_second(): void
    {
        $fake = (new FakeTranscriber())->queue(new Transcript('', 'en', null, 1000, [], ['threads' => 1, 'available_cores' => 8]));

        $probe = ProbeRunner::run($fake, null);

        $this->assertSame(1, $probe->threads);
        $this->assertSame(8, $probe->availableCores);
        $fake->assertTranscribed(function (Audio $a, array $options): bool {
            // One second of 16 kHz mono 16-bit PCM in a RIFF/WAVE header.
            return $a->bytes !== null && strlen($a->bytes) === 44 + 32000 && str_starts_with($a->bytes, 'RIFF') && $options['threads'] === null;
        });
    }

    public function test_it_asks_for_the_configured_thread_count(): void
    {
        $fake = (new FakeTranscriber())->queue(new Transcript('', 'en', null, 1000, [], ['threads' => 6, 'available_cores' => 8]));

        ProbeRunner::run($fake, 6);
        $this->addToAssertionCount(1);

        $fake->assertTranscribed(fn(Audio $a, array $o) => $o['threads'] === 6);
    }

    public function test_a_failed_transcription_throws_the_sdk_exception_for_the_caller_to_report(): void
    {
        $fake = (new FakeTranscriber())->queue(Failure::of(ErrorCategory::InferenceFailed, 'boom'));

        $this->expectException(WhisperException::class);
        ProbeRunner::run($fake, null);
    }

    public function test_diagnostics_without_threads_are_an_internal_error_not_a_guess(): void
    {
        $fake = (new FakeTranscriber())->queue(new Transcript('', 'en', null, 1000, [], []));

        $this->expectException(WhisperException::class);
        ProbeRunner::run($fake, null);
    }
}
