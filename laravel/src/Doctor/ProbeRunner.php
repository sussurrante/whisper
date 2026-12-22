<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Doctor;

use Sussurrante\Whisper\Audio;
use Sussurrante\Whisper\ErrorCategory;
use Sussurrante\Whisper\Exception\Failure;
use Sussurrante\Whisper\Exception\WhisperException;
use Sussurrante\Whisper\Transcriber;

/**
 * Runs one second of silence through the Native core, because the effective thread count and the
 * available cores exist only in the Diagnostics of a transcription (#37: a host's OpenMP
 * environment can lower the count, and the Transcript follows it). No fixture and no ffmpeg:
 * the audio is a PCM WAV built here.
 */
final class ProbeRunner
{
    private const TIMEOUT_SECONDS = 120.0;

    /** @throws \Sussurrante\Whisper\Exception\WhisperException when the transcription fails */
    public static function run(Transcriber $transcriber, ?int $threads): Probe
    {
        $started = hrtime(true);
        $transcript = $transcriber->transcribe(Audio::bytes(self::silence()), threads: $threads, timeout: self::TIMEOUT_SECONDS);
        $wallMs = intdiv((int) (hrtime(true) - $started), 1_000_000);
        $diagnostics = $transcript->diagnostics;
        if (! is_int($diagnostics['threads'] ?? null) || ! is_int($diagnostics['available_cores'] ?? null)) {
            throw Failure::of(ErrorCategory::Internal, 'the Diagnostics of the test transcription have no threads or available_cores');
        }

        return new Probe($diagnostics['threads'], $diagnostics['available_cores'], $wallMs);
    }

    /**
     * Runs the probe and frees the model, and turns anything that goes wrong (an SDK exception, any
     * other Throwable, a release() that throws) into a failure text for doctor to report.
     *
     * @return array{?Probe, ?string} the probe, or the failure as `category: message` / `Class: message`
     */
    public static function attempt(Transcriber $transcriber, ?int $threads): array
    {
        $probe = null;
        $failure = null;
        try {
            $probe = self::run($transcriber, $threads);
        } catch (WhisperException $e) {
            $failure = "{$e->category()->value}: {$e->getMessage()}";
        } catch (\Throwable $e) {
            $failure = (new \ReflectionClass($e))->getShortName() . ": {$e->getMessage()}";
        }
        try {
            $transcriber->release();
        } catch (\Throwable $e) {
            $probe = null;
            $failure ??= (new \ReflectionClass($e))->getShortName() . ": {$e->getMessage()}";
        }

        return [$probe, $failure];
    }

    /** One second, 16 kHz, mono, 16-bit PCM. */
    private static function silence(): string
    {
        $data = str_repeat("\0", 32000);

        return 'RIFF' . pack('V', 36 + strlen($data)) . 'WAVE' . 'fmt ' . pack('VvvVVvv', 16, 1, 1, 16000, 32000, 2, 16) . 'data' . pack('V', strlen($data)) . $data;
    }
}
