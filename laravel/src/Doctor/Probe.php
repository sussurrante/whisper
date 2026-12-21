<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Doctor;

/** What one short transcription reported in its Diagnostics (`threads`, `available_cores`) and how long it took. */
final readonly class Probe
{
    public function __construct(
        public int $threads,
        public int $availableCores,
        public int $wallMs,
    ) {}
}
