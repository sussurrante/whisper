<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Doctor;

/** One Horizon supervisor as the config shows it: the only place a worker count and a job timeout are visible. */
final readonly class Supervisor
{
    /** @param  list<string>  $queues */
    public function __construct(
        public string $name,
        public string $connection,
        public array $queues,
        public int $workers,
        public int $timeout,
        public ?int $retryAfter,
    ) {}
}
