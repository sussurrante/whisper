<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Doctor;

use Illuminate\Contracts\Config\Repository;
use Sussurrante\Whisper\Core\CoreState;
use Sussurrante\Whisper\Exception\WhisperException;
use Sussurrante\Whisper\Models\ModelState;
use Sussurrante\Whisper\Models\Registry;
use Sussurrante\Whisper\Transcriber;
use Sussurrante\Whisper\Whisper;

/** Facts from the real SDK object and the app's config. Nothing here downloads, installs or writes. */
final class WhisperHostFacts implements HostFacts
{
    public function __construct(
        private readonly Whisper $whisper,
        private readonly Transcriber $transcriber,
        private readonly Repository $config,
        private readonly string $appEnvironment,
    ) {}

    public function gather(bool $probe, ?string $queue): Facts
    {
        $core = $this->whisper->core()->status();
        $environment = $this->whisper->environment();
        [$cacheRoot, $cacheProblem] = $this->cacheRoot();
        $models = [];
        foreach ($this->modelIds() as $id) {
            $models[$id] = $this->modelPresent($id);
        }
        $threads = self::text($this->config->get('whisper.threads'));
        $threads = $threads !== null && ctype_digit($threads) ? (int) $threads : null;
        $ffmpeg = $this->config->get('whisper.ffmpeg');
        $ffmpeg = $ffmpeg === false ? false : self::text($ffmpeg);
        $timeout = self::text($this->config->get('whisper.timeout'));

        $probed = null;
        $skipped = null;
        $failure = null;
        if (! $probe) {
            $skipped = 'switched off with --no-probe';
        } elseif ($core->state !== CoreState::Installed) {
            $skipped = 'the Native core is not usable';
        } elseif (in_array(false, $models, true) || in_array(null, $models, true)) {
            $skipped = 'a configured model is not available';
        } elseif ($environment->adapter === null) {
            $skipped = 'no adapter can work here';
        } else {
            try {
                $probed = ProbeRunner::run($this->transcriber, $threads);
            } catch (WhisperException $e) {
                $failure = "{$e->category()->value}: {$e->getMessage()}";
            } finally {
                $this->transcriber->release();
            }
        }
        [$memory, $memorySource] = HostMemory::available();
        $hostEnv = [];
        foreach (Doctor::THREAD_VARIABLES as $name) {
            $value = getenv($name);
            if (is_string($value)) {
                $hostEnv[$name] = $value;
            }
        }

        return new Facts(
            core: $core,
            environment: $environment,
            configuredAdapter: self::text($this->config->get('whisper.adapter')) ?? 'auto',
            ffiEnable: (string) ini_get('ffi.enable'),
            cacheRoot: $cacheRoot,
            cacheRootProblem: $cacheProblem,
            models: $models,
            ffmpeg: $ffmpeg,
            ffmpegPath: $ffmpeg === false ? null : self::findFfmpeg($ffmpeg),
            timeout: is_numeric($timeout) ? (float) $timeout : null,
            configuredThreads: $threads,
            probe: $probed,
            probeSkipped: $skipped,
            probeFailure: $failure,
            hostEnv: $hostEnv,
            supervisors: HorizonSupervisors::read((array) $this->config->get('horizon', []), (array) $this->config->get('queue', []), $this->appEnvironment, $queue),
            memoryAvailableBytes: $memory,
            memorySource: $memorySource,
            phpVersion: PHP_VERSION,
        );
    }

    /** @return array{string, ?string} the root and what is wrong with it, if anything */
    private function cacheRoot(): array
    {
        try {
            $root = $this->whisper->models()->cacheRoot();
        } catch (WhisperException $e) {
            return ['(unresolved)', "{$e->category()->value}: {$e->getMessage()}"];
        }
        if (file_exists($root) && ! is_dir($root)) {
            return [$root, 'is not a directory'];
        }
        // A root that does not exist yet is fine when its nearest existing parent can be written (`whisper:install` creates it).
        $probe = $root;
        while (! is_dir($probe) && dirname($probe) !== $probe) {
            $probe = dirname($probe);
        }

        return [$root, is_dir($probe) && is_writable($probe) ? null : ($probe === $root ? 'is not writable' : "does not exist and $probe is not writable")];
    }

    /**
     * The models a transcription can ask for by default, in #15 Q2's order: each whisper entry of
     * `ai.providers` (its `models.transcription.default`), then `whisper.model`, then the registry default.
     * `whisper.model` (or the registry default) comes first and covers `generate(provider: 'whisper')` with no entry.
     *
     * @return list<string>
     */
    private function modelIds(): array
    {
        $base = self::text($this->config->get('whisper.model')) ?? Registry::embedded()->default();
        $ids = [$base];
        foreach ((array) $this->config->get('ai.providers', []) as $entry) {
            if (is_array($entry) && ($entry['driver'] ?? null) === 'whisper') {
                $ids[] = self::text($entry['models']['transcription']['default'] ?? null) ?? $base;
            }
        }

        return array_values(array_unique($ids));
    }

    private function modelPresent(string $model): ?bool
    {
        if (str_contains($model, '/')) {
            return is_file($model) && is_readable($model);
        }
        try {
            foreach ($this->whisper->models()->list() as $status) {
                if ($status->id === $model && $status->state === ModelState::Present) {
                    return true;
                }
            }
        } catch (WhisperException) {
            return null;
        }

        return false;
    }

    private static function findFfmpeg(?string $setting): ?string
    {
        if ($setting !== null) {
            return is_file($setting) && is_executable($setting) ? $setting : null;
        }
        foreach (explode(PATH_SEPARATOR, (string) getenv('PATH')) as $dir) {
            $file = rtrim($dir, '/\\') . '/ffmpeg';
            if ($dir !== '' && is_file($file) && is_executable($file)) {
                return $file;
            }
        }

        return null;
    }

    private static function text(mixed $value): ?string
    {
        return $value === null || $value === '' || $value === false ? null : (string) $value;
    }
}
