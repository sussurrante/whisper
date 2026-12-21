<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel;

use Laravel\Ai\Exceptions\FailoverableException;
use Sussurrante\Whisper\ErrorCategory;
use Sussurrante\Whisper\Exception\WhisperException;

/**
 * An SDK failure that is about this provider's environment or abilities (ADR 0009), wrapped so
 * `laravel/ai` fails over. `category()` is the SDK's and `getPrevious()` is the original, so catch
 * `WhisperException` and check `category()`.
 */
final class WhisperUnavailable extends \RuntimeException implements FailoverableException, WhisperException
{
    public function __construct(private readonly WhisperException&\Throwable $original)
    {
        parent::__construct($original->getMessage(), 0, $original);
    }

    public function category(): ErrorCategory
    {
        return $this->original->category();
    }
}
