<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel;

use Closure;
use Illuminate\Support\Facades\Storage;
use Laravel\Ai\Contracts\Files\TranscribableAudio;
use Laravel\Ai\Contracts\Gateway\TranscriptionGateway;
use Laravel\Ai\Contracts\Providers\TranscriptionProvider;
use Laravel\Ai\Files\LocalAudio;
use Laravel\Ai\Files\StoredAudio;
use Laravel\Ai\Providers\Provider;
use Laravel\Ai\Responses\TranscriptionResponse;
use League\Flysystem\Local\LocalFilesystemAdapter;
use Sussurrante\Whisper\Audio;
use Sussurrante\Whisper\ErrorCategory;
use Sussurrante\Whisper\Exception\Failure;
use Sussurrante\Whisper\Exception\WhisperException;
use Sussurrante\Whisper\Transcriber;

/**
 * All the mapping from laravel/ai onto the SDK (#15 Q11); it depends only on a `Transcriber`.
 *
 * - Audio: local paths go straight in; a stored file on a `local` disk is used in place; any other
 *   disk is streamed to a temp file (deleted afterwards); everything else (remote, base64, uploads)
 *   is `content()` held as a buffer, which keeps laravel/ai's guarded fetch.
 * - Options: `prompt` and `threads`; any other key is `invalid_options`.
 * - Timeout: a request timeout of 30 is laravel/ai's default and counts as unset, then the
 *   provider entry's `timeout`, then the SDK's own (`whisper.timeout`) (ADR 0009).
 * - Errors: see `Failover`.
 */
final class WhisperGateway implements TranscriptionGateway
{
    private ?string $lastModel = null;

    private bool $swapLogged = false;

    /** @param  Transcriber|Closure(): Transcriber  $transcriber  a closure is resolved per call, so `Whisper::fake()` takes effect */
    public function __construct(
        private readonly Transcriber|Closure $transcriber,
        private readonly ?object $logger = null,
    ) {}

    public function generateTranscription(
        TranscriptionProvider $provider,
        string $model,
        TranscribableAudio $audio,
        ?string $language = null,
        bool $diarize = false,
        int $timeout = 30,
        array $providerOptions = [],
    ): TranscriptionResponse {
        if ($diarize) {
            throw new UnsupportedFeature('Whisper does not diarize: remove ->diarize(), or list a provider that does after it for failover');
        }
        $unknown = array_diff(array_keys($providerOptions), ['prompt', 'threads']);
        if ($unknown !== []) {
            throw Failure::of(ErrorCategory::InvalidOptions, sprintf(
                "the whisper provider does not know the provider option '%s' (it accepts prompt and threads). Options given as an array go to every provider in a failover list: pass a closure, ->withProviderOptions(fn (Provider \$p) => \$p instanceof \\%s ? [...] : [...]), to give each its own.",
                (string) reset($unknown),
                WhisperProvider::class,
            ));
        }
        $prompt = $providerOptions['prompt'] ?? null;
        $threads = $providerOptions['threads'] ?? null;
        if (($prompt !== null && ! is_string($prompt)) || ($threads !== null && ! is_int($threads))) {
            throw Failure::of(ErrorCategory::InvalidOptions, 'the provider option prompt must be a string and threads an integer');
        }
        $entry = $provider instanceof Provider ? $provider->additionalConfiguration() : [];
        $threads ??= $this->number($entry['threads'] ?? null, true);
        $effectiveTimeout = $timeout !== 30 ? (float) $timeout : $this->number($entry['timeout'] ?? null, false);

        $this->noteModel($model);
        $temporary = null;
        try {
            $source = $this->source($audio, $temporary);
            $transcript = $this->transcriber()->transcribe(
                $source,
                $model,
                $language === 'auto' ? null : $language,
                $prompt,
                $threads,
                $effectiveTimeout,
            );
        } catch (WhisperException $e) {
            throw Failover::failsOver($e->category()) ? new WhisperUnavailable($e) : $e;
        } finally {
            if ($temporary !== null) {
                @unlink($temporary);
            }
        }

        return WhisperTranscriptionResponse::fromTranscript($transcript, $provider->name(), $model);
    }

    private function transcriber(): Transcriber
    {
        return $this->transcriber instanceof Closure ? ($this->transcriber)() : $this->transcriber;
    }

    private function number(mixed $value, bool $integer): int|float|null
    {
        if ($value === null || $value === '') {
            return null;
        }
        if (! is_numeric($value)) {
            throw Failure::of(ErrorCategory::InvalidOptions, 'a threads or timeout setting is not a number');
        }

        return $integer ? (int) $value : (float) $value;
    }

    private function source(TranscribableAudio $audio, ?string &$temporary): Audio
    {
        if ($audio instanceof LocalAudio) {
            return Audio::file($audio->path);
        }
        if ($audio instanceof StoredAudio) {
            $disk = Storage::disk($audio->disk);
            if (method_exists($disk, 'getAdapter') && $disk->getAdapter() instanceof LocalFilesystemAdapter) {
                return Audio::file($disk->path($audio->path));
            }
            $stream = $disk->readStream($audio->path);
            if (! is_resource($stream)) {
                throw new \RuntimeException("Audio file [{$audio->path}] could not be read from its disk.");
            }
            $temporary = tempnam(sys_get_temp_dir(), 'whisper-');
            try {
                $out = fopen($temporary, 'wb');
                stream_copy_to_stream($stream, $out);
                fclose($out);
            } finally {
                fclose($stream);
            }

            return Audio::file($temporary);
        }

        return Audio::bytes($audio->content());
    }

    /** #15 Q16: an `info` log the first time a worker swaps models. */
    private function noteModel(string $model): void
    {
        if ($this->lastModel !== null && $this->lastModel !== $model && ! $this->swapLogged && $this->logger !== null && method_exists($this->logger, 'info')) {
            $this->logger->info("whisper: this worker swapped models ({$this->lastModel} to {$model}); give each model its own queue to avoid reloading");
            $this->swapLogged = true;
        }
        $this->lastModel = $model;
    }
}
