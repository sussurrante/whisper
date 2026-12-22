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
 *
 * `$response->language` is the same on every laravel/ai. This class declares no `language`
 * property of its own: a `readonly` one would be a fatal error at class load the day laravel/ai
 * gives `TranscriptionResponse` a plain `?string $language` (PHP forbids redeclaring a
 * non-readonly property as readonly; docs/upstream.md has the row). Instead the value is
 * - passed to the parent's constructor when that has a `language` parameter, or assigned to the
 *   parent's property when it has one without; or
 * - read from the Transcript through `__get`, while the parent has no such property.
 * Read-only either way: setting it is an Error when the parent has no property for it.
 * `json_encode($response)` has `language` as before (`jsonSerialize()`), but while the parent has
 * no field `property_exists($response, 'language')`, `(array) $response` and `get_object_vars()` do
 * not list it. The constructor's `$language` argument is used only when the parent has a field;
 * otherwise `language` is read from the Transcript (`fromTranscript()` passes the same value).
 *
 * @property-read ?string $language The detected (or requested) language, null when unknown.
 */
final class WhisperTranscriptionResponse extends TranscriptionResponse implements \JsonSerializable
{
    /** Whether the parent's constructor takes `language`, decided once. */
    private static ?bool $parentTakesLanguage = null;

    /** @param  Collection<int, TranscriptionSegment>  $segments */
    public function __construct(
        string $text,
        Collection $segments,
        TranscriptionUsage $usage,
        Meta $meta,
        ?string $language,
        public readonly ?float $languageProbability,
        public readonly Transcript $transcript,
    ) {
        self::$parentTakesLanguage ??= self::parentConstructorTakesLanguage();

        if (self::$parentTakesLanguage) {
            parent::__construct($text, $segments, $usage, $meta, language: $language);
        } else {
            parent::__construct($text, $segments, $usage, $meta);

            if (property_exists(parent::class, 'language')) {
                $this->{'language'} = $language;
            }
        }
    }

    /** The detected language while laravel/ai's response has no property for it. */
    public function __get(string $name): mixed
    {
        if ($name === 'language') {
            return $this->transcript->language;
        }

        // PHP's own "Undefined property" warning: inside __get the recursion guard makes this a plain read.
        return $this->$name;
    }

    public function __isset(string $name): bool
    {
        return $name === 'language' && $this->transcript->language !== null;
    }

    public function __set(string $name, mixed $value): void
    {
        if ($name === 'language') {
            throw new \Error('Cannot modify read-only property ' . static::class . '::$language');
        }

        $this->$name = $value;
    }

    /** @return array<string, mixed> the public properties, `language` included whatever the parent declares */
    public function jsonSerialize(): array
    {
        $out = [];

        foreach (get_object_vars($this) as $name => $value) {
            if ($name === 'languageProbability') {
                $out['language'] = $this->language;
            }
            $out[$name] = $value;
        }

        $out['language'] ??= $this->language;

        return $out;
    }

    private static function parentConstructorTakesLanguage(): bool
    {
        $constructor = (new \ReflectionClass(parent::class))->getConstructor();

        foreach ($constructor?->getParameters() ?? [] as $parameter) {
            if ($parameter->getName() === 'language') {
                return true;
            }
        }

        return false;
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
