<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel;

use Sussurrante\Whisper\ErrorCategory;
use Sussurrante\Whisper\ErrorGroup;

/**
 * ADR 0009's two lists. Fails over: the Native core and model groups, `audio_unsupported`,
 * `timeout`, `core_crashed`, `inference_failed`, `internal`. Does not: the usage group,
 * `audio_unreadable`, `audio_corrupt`, `decoder_failed`, `aborted`. The model-management group
 * (downloads) is in neither list and does not occur on a transcription call (loading never
 * downloads); it does not fail over.
 *
 * @internal
 */
final class Failover
{
    public static function failsOver(ErrorCategory $category): bool
    {
        return match ($category) {
            ErrorCategory::AudioUnsupported,
            ErrorCategory::Timeout,
            ErrorCategory::CoreCrashed,
            ErrorCategory::InferenceFailed,
            ErrorCategory::Internal => true,
            default => in_array($category->group(), [ErrorGroup::NativeCore, ErrorGroup::Model], true),
        };
    }
}
