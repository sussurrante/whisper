<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Doctor;

use Sussurrante\Whisper\Core\CoreStatus;
use Sussurrante\Whisper\Environment;

/** Everything `whisper:doctor` knows about this host, gathered once; `Doctor::evaluate()` turns it into checks. */
final readonly class Facts
{
    /**
     * @param  string  $configuredAdapter  `auto`, `ffi` or `process`
     * @param  string  $ffiEnable  the `ffi.enable` ini of this (CLI) process
     * @param  ?string  $cacheRootProblem  null when the cache root is, or can be made, writable
     * @param  string  $model  the configured Model: a registry id, or a path
     * @param  ?bool  $modelPresent  null when it could not be told
     * @param  string|false|null  $ffmpeg  the `whisper.ffmpeg` setting
     * @param  ?string  $ffmpegPath  the executable found (null when none)
     * @param  ?string  $probeSkipped  why there is no probe, when there is none and nothing failed
     * @param  ?string  $probeFailure  `category: message` when the probe transcription failed
     * @param  array<string, string>  $hostEnv  the OpenMP variables set in this process
     * @param  ?list<Supervisor>  $supervisors  null when no Horizon config is visible
     */
    public function __construct(
        public CoreStatus $core,
        public Environment $environment,
        public string $configuredAdapter,
        public string $ffiEnable,
        public string $cacheRoot,
        public ?string $cacheRootProblem,
        public string $model,
        public ?bool $modelPresent,
        public string|false|null $ffmpeg,
        public ?string $ffmpegPath,
        public ?float $timeout,
        public ?int $configuredThreads,
        public ?Probe $probe,
        public ?string $probeSkipped,
        public ?string $probeFailure,
        public array $hostEnv,
        public ?array $supervisors,
        public ?int $memoryAvailableBytes,
        public ?string $memorySource,
        public string $phpVersion,
    ) {}
}
