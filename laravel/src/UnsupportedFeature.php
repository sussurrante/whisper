<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel;

use Laravel\Ai\Exceptions\FailoverableException;
use Sussurrante\Whisper\ErrorCategory;
use Sussurrante\Whisper\Exception\InvalidUsage;

/**
 * The request asks for something Whisper cannot do (`diarize(true)`). Category `invalid_options`;
 * the one usage-group error that fails over (ADR 0009).
 */
final class UnsupportedFeature extends InvalidUsage implements FailoverableException
{
    public function __construct(string $message)
    {
        parent::__construct(ErrorCategory::InvalidOptions, $message);
    }
}
