<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel;

use Illuminate\Support\Collection;
use Laravel\Ai\Responses\Data\Meta;
use Laravel\Ai\Responses\Data\TranscriptionSegment;
use Laravel\Ai\Responses\Data\TranscriptionUsage;
use Laravel\Ai\Responses\TranscriptionResponse;
use Sussurrante\Whisper\Segment;
use Sussurrante\Whisper\Transcript;

/**
 * laravel/ai's response plus what Whisper knows: the detected language, its probability and the
 * whole Transcript (segments in milliseconds, Diagnostics). Under failover the response may come
 * from another provider: read it as `$response->language ?? null`.
 */
final class WhisperTranscriptionResponse extends TranscriptionResponse
{
    /** @param  Collection<int, TranscriptionSegment>  $segments */
    public function __construct(
        string $text,
        Collection $segments,
        TranscriptionUsage $usage,
        Meta $meta,
        public readonly ?string $language,
        public readonly ?float $languageProbability,
        public readonly Transcript $transcript,
    ) {
        parent::__construct($text, $segments, $usage, $meta);
    }

    public static function fromTranscript(Transcript $transcript, string $provider, ?string $model): self
    {
        return new self(
            $transcript->text,
            (new Collection($transcript->segments))->map(
                fn(Segment $s) => new TranscriptionSegment($s->text, '', $s->startMs / 1000, $s->endMs / 1000),
            )->values(),
            new TranscriptionUsage(audioSeconds: $transcript->durationSeconds()),
            new Meta($provider, $model),
            $transcript->language,
            $transcript->languageProbability,
            $transcript,
        );
    }

    /**
     * A response for `Transcription::fake([...])`, which returns it unchanged.
     *
     * @param  list<Segment|TranscriptionSegment>  $segments
     */
    public static function fake(string $text = '', ?string $language = 'en', ?float $languageProbability = null, array $segments = []): self
    {
        $segments = array_map(
            fn(Segment|TranscriptionSegment $s) => $s instanceof Segment
                ? $s
                : new Segment((int) round($s->startSeconds * 1000), (int) round($s->endSeconds * 1000), $s->text),
            array_values($segments),
        );
        $duration = $segments === [] ? 0 : max(array_map(fn(Segment $s) => $s->endMs, $segments));

        return self::fromTranscript(new Transcript($text, $language, $languageProbability, $duration, $segments), 'whisper', 'fake');
    }
}
