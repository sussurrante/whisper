<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Doctor;

final readonly class Check
{
    public function __construct(
        public string $name,
        public Status $status,
        public string $message,
    ) {}
}
