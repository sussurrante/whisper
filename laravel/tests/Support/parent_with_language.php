<?php

declare(strict_types=1);

// A stand-in for a future laravel/ai whose TranscriptionResponse has a `?string $language` field
// (docs/upstream.md, the "no field for the detected language" row). Loaded by
// tests/Support/response_probe.php BEFORE the autoloader, so it wins over the installed class.
//
//   ctor           public ?string $language, set by a trailing constructor argument (the draft's shape)
//   ctor-readonly  the same, readonly
//   prop           public ?string $language, no constructor argument

namespace Laravel\Ai\Responses;

use Illuminate\Support\Collection;
use Laravel\Ai\Responses\Data\Meta;
use Laravel\Ai\Responses\Data\TranscriptionUsage;

$mode = $GLOBALS['parent_mode'];

if ($mode === 'ctor') {
    class TranscriptionResponse implements \Stringable
    {
        public ?string $language = null;

        public function __construct(public string $text, public Collection $segments, public TranscriptionUsage $usage, public Meta $meta, ?string $language = null)
        {
            $this->language = $language;
        }

        public function __toString(): string
        {
            return $this->text;
        }
    }
} elseif ($mode === 'ctor-readonly') {
    class TranscriptionResponse implements \Stringable
    {
        public function __construct(public string $text, public Collection $segments, public TranscriptionUsage $usage, public Meta $meta, public readonly ?string $language = null) {}

        public function __toString(): string
        {
            return $this->text;
        }
    }
} else {
    class TranscriptionResponse implements \Stringable
    {
        public ?string $language = null;

        public function __construct(public string $text, public Collection $segments, public TranscriptionUsage $usage, public Meta $meta) {}

        public function __toString(): string
        {
            return $this->text;
        }
    }
}
