<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Support;

use Sussurrante\Whisper\Core\CoreState;
use Sussurrante\Whisper\Core\CoreStatus;
use Sussurrante\Whisper\Environment;
use Sussurrante\Whisper\Laravel\Doctor\Facts;
use Sussurrante\Whisper\Laravel\Doctor\Probe;

/** Facts of a host where every check passes; a test changes the one thing it is about. */
final class Healthy
{
    /** @param  array<string, mixed>  $changes  named arguments of `Facts` */
    public static function facts(array $changes = []): Facts
    {
        $base = [
            'core' => new CoreStatus(CoreState::Installed, '0.1.0', 'linux-x86_64-v3', '/cache/core/0.1.0/linux-x86_64-v3'),
            'environment' => new Environment('linux-x86_64-v3', 'ffi', 'auto: PHP can use FFI here', new CoreStatus(CoreState::Installed, '0.1.0', 'linux-x86_64-v3', '/cache/core')),
            'configuredAdapter' => 'auto',
            'ffiEnable' => 'preload',
            'cacheRoot' => '/cache',
            'cacheRootProblem' => null,
            'model' => 'base',
            'modelPresent' => true,
            'ffmpeg' => null,
            'ffmpegPath' => '/usr/bin/ffmpeg',
            'timeout' => null,
            'configuredThreads' => null,
            'probe' => new Probe(threads: 4, availableCores: 8, wallMs: 900),
            'probeSkipped' => null,
            'probeFailure' => null,
            'hostEnv' => [],
            'supervisors' => null,
            'memoryAvailableBytes' => 16 * 1024 ** 3,
            'memorySource' => '/proc/meminfo',
            'phpVersion' => '8.5.0',
        ];

        return new Facts(...array_replace($base, $changes));
    }
}
