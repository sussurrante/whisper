<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests;

use Laravel\Ai\AiServiceProvider;
use Orchestra\Testbench\TestCase as Orchestra;
use Sussurrante\Whisper\Laravel\WhisperServiceProvider;

abstract class TestCase extends Orchestra
{
    protected function getPackageProviders($app): array
    {
        // What package discovery gives a real app: laravel/ai's provider, then ours. No config/ai.php entry.
        return [AiServiceProvider::class, WhisperServiceProvider::class];
    }
}
