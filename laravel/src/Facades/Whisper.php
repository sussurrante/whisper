<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Facades;

use Illuminate\Support\Facades\Facade;
use Sussurrante\Whisper\FakeTranscriber;
use Sussurrante\Whisper\Transcriber;

/**
 * The process's `Transcriber`. `Whisper::fake()` swaps in a `FakeTranscriber`, so laravel/ai's real
 * path and this package's mapping run with no native code.
 *
 * @mixin Transcriber
 * @mixin FakeTranscriber
 */
final class Whisper extends Facade
{
    public static function fake(): FakeTranscriber
    {
        $fake = new FakeTranscriber();
        self::swap($fake);

        return $fake;
    }

    protected static function getFacadeAccessor(): string
    {
        return Transcriber::class;
    }
}
