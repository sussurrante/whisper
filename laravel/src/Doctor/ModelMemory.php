<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Doctor;

/**
 * Resident memory of a Loaded model after its first beam-5 call, in MiB (1024² bytes, read from /proc in kB): the measured figures of
 * #37 (`docs/measurements/37/README.md`, "RSS after first call", CI run 50568124961, Linux x86-64,
 * an 11 s clip, 4 threads; one sample each). Only these six unquantised models were measured:
 * for any other id (quantised, `.en`, `large-v1`, `large-v2`, a path) there is no figure, and the
 * doctor says so instead of borrowing one. The audio itself adds to it; no figure is measured for the shipped core, so the doctor quotes none.
 */
final class ModelMemory
{
    /** @var array<string, int> */
    private const AFTER_FIRST_CALL_MB = [
        'tiny' => 177,
        'base' => 284,
        'small' => 752,
        'medium' => 2076,
        'large-v3-turbo' => 1811,
        'large-v3' => 3914,
    ];

    /** @return list<string> */
    public static function measuredIds(): array
    {
        return array_keys(self::AFTER_FIRST_CALL_MB);
    }

    public static function megabytes(string $model): ?int
    {
        return self::AFTER_FIRST_CALL_MB[$model] ?? null;
    }
}
