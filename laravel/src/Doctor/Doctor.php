<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Doctor;

use Sussurrante\Whisper\Core\CoreState;

/**
 * The rules of `whisper:doctor` (#15 Q17, #16). Fail (exit 1): the Native core missing or not
 * verifying (a development checkout with no pin file counts: nothing can verify it), no target
 * for this host, the configured model missing, the cache root not writable, a probe transcription
 * that fails, no adapter that can work. Warn: a retry_after not above the job timeout, threads x
 * workers above the available cores, no ffmpeg, too little memory, an adapter the web server may
 * not be able to use, an effective thread count below the requested one. Everything else is information.
 */
final class Doctor
{
    /** The variables that cap or change the OpenMP team (ADR 0004). */
    public const THREAD_VARIABLES = ['OMP_THREAD_LIMIT', 'KMP_ALL_THREADS', 'KMP_DEVICE_THREAD_LIMIT', 'OMP_DYNAMIC', 'OMP_MAX_ACTIVE_LEVELS'];

    /** @return list<Check> */
    public static function evaluate(Facts $f): array
    {
        $checks = [self::target($f), ...self::core($f), self::cacheRoot($f), self::model($f), self::adapter($f), self::ffmpeg($f), self::timeout($f)];
        $checks[] = self::probe($f);
        $checks[] = self::threads($f);
        array_push($checks, self::workers($f), self::retryAfter($f), self::expectedTime(), self::memory($f), self::sapi());

        return $checks;
    }

    /** @param  list<Check>  $checks */
    public static function overall(array $checks): Status
    {
        $statuses = array_map(fn(Check $c) => $c->status, $checks);

        return match (true) {
            in_array(Status::Fail, $statuses, true) => Status::Fail,
            in_array(Status::Warn, $statuses, true) => Status::Warn,
            default => Status::Ok,
        };
    }

    private static function target(Facts $f): Check
    {
        if ($f->core->state === CoreState::Unsupported) {
            return new Check('target', Status::Fail, self::category($f) . ': ' . $f->core->message);
        }

        return new Check('target', Status::Info, 'target ' . ($f->environment->target ?? 'unknown'));
    }

    /** @return list<Check> */
    private static function core(Facts $f): array
    {
        $c = $f->core;
        if ($c->state === CoreState::Unsupported) {
            return [];
        }
        if ($c->state === CoreState::Installed) {
            return [new Check('core', Status::Ok, "Native core {$c->version} installed and verified ({$c->target}, {$c->directory})")];
        }
        $why = match ($c->state) {
            CoreState::NotInstalled => 'is not installed',
            CoreState::Corrupt => 'does not verify against the pin',
            default => 'cannot be verified (this package carries no pin file: a development checkout)',
        };

        return [new Check('core', Status::Fail, "the Native core $why: " . ($c->message ?? '') . ' Run `php artisan whisper:install`.')];
    }

    private static function cacheRoot(Facts $f): Check
    {
        return $f->cacheRootProblem === null
            ? new Check('cache_root', Status::Ok, "cache root {$f->cacheRoot} is writable")
            : new Check('cache_root', Status::Fail, "cache root {$f->cacheRoot}: {$f->cacheRootProblem}. The deploy user and the web server's user both need write access (WHISPER_CACHE_ROOT moves it).");
    }

    private static function model(Facts $f): Check
    {
        $missing = array_keys(array_filter($f->models, fn(?bool $present) => $present === false));
        $unknown = array_keys(array_filter($f->models, fn(?bool $present) => $present === null));
        $names = implode(', ', array_keys($f->models));
        if ($missing !== []) {
            $fix = array_map(fn(string $m) => str_contains($m, '/') ? "fix the path $m" : "`php artisan whisper:install --model=$m`", $missing);

            return new Check('model', Status::Fail, 'model ' . implode(', ', $missing) . ' is not available: ' . implode(' or ', $fix));
        }
        if ($unknown !== []) {
            return new Check('model', Status::Info, 'could not tell whether model ' . implode(', ', $unknown) . ' is present');
        }

        return new Check('model', Status::Ok, "model $names " . (count($f->models) === 1 ? 'is' : 'are') . ' available');
    }

    private static function adapter(Facts $f): Check
    {
        $e = $f->environment;
        if ($e->adapter === null) {
            $status = $f->configuredAdapter === 'auto' ? Status::Fail : Status::Warn;

            return new Check('adapter', $status, "adapter {$f->configuredAdapter} cannot work here: {$e->adapterReason}");
        }
        if ($f->configuredAdapter === 'ffi' && $f->ffiEnable === 'preload') {
            return new Check('adapter', Status::Warn, 'adapter ffi works in this command line (ffi.enable=preload allows the CLI only), but PHP-FPM and other web SAPIs refuse FFI unless ffi.enable=1 in their php.ini');
        }

        return new Check('adapter', Status::Info, "adapter {$e->adapter} ({$e->adapterReason}); configured: {$f->configuredAdapter}");
    }

    private static function ffmpeg(Facts $f): Check
    {
        if ($f->ffmpeg === false) {
            return new Check('ffmpeg', Status::Info, 'ffmpeg is switched off (WHISPER_FFMPEG=false): only WAV, MP3, FLAC and OGG/Vorbis can be transcribed');
        }
        if ($f->ffmpegPath !== null) {
            return new Check('ffmpeg', Status::Ok, "ffmpeg found at {$f->ffmpegPath}");
        }

        return new Check('ffmpeg', Status::Warn, 'no ffmpeg found: only WAV, MP3, FLAC and OGG/Vorbis can be transcribed; M4A, Opus and audio from video need ffmpeg (or set WHISPER_FFMPEG to its path)');
    }

    private static function timeout(Facts $f): Check
    {
        $t = $f->timeout === null
            ? 'no Timeout by default (whisper.timeout is null): the queue job timeout is the guard'
            : 'the default Timeout is ' . rtrim(rtrim(number_format($f->timeout, 3, '.', ''), '0'), '.') . ' s (whisper.timeout)';

        return new Check('timeout', Status::Info, $t);
    }

    private static function probe(Facts $f): Check
    {
        if ($f->probeFailure !== null) {
            return new Check('probe', Status::Fail, "a one-second test transcription failed: {$f->probeFailure}");
        }
        if ($f->probe === null) {
            return new Check('probe', Status::Info, 'no test transcription run: ' . ($f->probeSkipped ?? 'skipped'));
        }

        return new Check('probe', Status::Ok, "a one-second test transcription took {$f->probe->wallMs} ms (the model load included)");
    }

    private static function threads(Facts $f): Check
    {
        $p = $f->probe;
        if ($p === null) {
            return new Check('threads', Status::Info, 'effective thread count and available cores are known only from a test transcription, which did not run');
        }
        $requested = $f->configuredThreads ?? min(4, $p->availableCores);
        $unit = fn(int $n) => $n === 1 ? '1 thread' : "$n threads";
        if ($p->threads >= $requested) {
            return new Check('threads', Status::Ok, "{$unit($p->threads)} in effect (requested $requested), {$p->availableCores} available cores");
        }
        $set = array_filter($f->hostEnv, fn(string $name) => in_array($name, self::THREAD_VARIABLES, true), ARRAY_FILTER_USE_KEY);
        $here = $set === []
            ? 'none of them is set in this process, so look at the worker\'s own environment (a supervisor, systemd or Docker `environment`)'
            : 'set in this process: ' . implode(', ', array_map(fn($k, $v) => "$k=$v", array_keys($set), $set));

        return new Check('threads', Status::Warn, "the Native core runs with {$unit($p->threads)}, below the requested $requested (Diagnostics threads). A host cap is the likely cause: "
            . implode(', ', self::THREAD_VARIABLES) . " in the worker's environment. $here. A cap changes the Transcript: it follows the effective count. This is this process's environment; a queue worker or FPM may differ.");
    }

    private static function workers(Facts $f): Check
    {
        if ($f->supervisors === null) {
            return new Check('workers', Status::Info, 'worker count not visible: no Horizon config (config/horizon.php). Keep threads x workers within the available cores' . ($f->probe ? " ({$f->probe->availableCores} here)" : ''));
        }
        if ($f->supervisors === []) {
            return new Check('workers', Status::Info, 'no Horizon supervisor serves that queue in this environment');
        }
        $workers = array_sum(array_map(fn(Supervisor $s) => $s->workers, $f->supervisors));
        if ($f->probe === null) {
            return new Check('workers', Status::Info, "$workers Horizon workers; the available cores are not known (no test transcription ran)");
        }
        $threads = $f->probe->threads;
        $total = $threads * $workers;
        $text = "$threads threads x $workers Horizon workers = $total, available cores {$f->probe->availableCores}";

        return $total > $f->probe->availableCores
            ? new Check('workers', Status::Warn, "$text: workers compete for the cores and each transcription slows (lower threads, workers or maxProcesses)")
            : new Check('workers', Status::Ok, $text);
    }

    private static function retryAfter(Facts $f): Check
    {
        if ($f->supervisors === null) {
            return new Check('retry_after', Status::Info, 'job timeout and retry_after not visible: no Horizon config. A queue connection\'s retry_after must exceed the worker\'s --timeout');
        }
        $bad = [];
        foreach ($f->supervisors as $s) {
            if ($s->retryAfter !== null && $s->retryAfter <= $s->timeout) {
                $bad[] = "{$s->name}: retry_after {$s->retryAfter} s on connection {$s->connection} is not above the job timeout {$s->timeout} s, so a running job is handed to a second worker";
            }
        }

        return $bad === []
            ? new Check('retry_after', Status::Ok, 'retry_after is above the job timeout for every Horizon supervisor')
            : new Check('retry_after', Status::Warn, implode('; ', $bad));
    }

    private static function expectedTime(): Check
    {
        return new Check('expected_time', Status::Info, 'the job timeout is not compared with an expected transcription time: no per-model transcription times are published. Time your own audio with `php artisan whisper:transcribe FILE -v` and keep the job timeout above the longest');
    }

    private static function memory(Facts $f): Check
    {
        $measured = [];
        $unmeasured = [];
        foreach (array_keys($f->models) as $model) {
            $need = ModelMemory::megabytes((string) $model);
            $need === null ? $unmeasured[] = (string) $model : $measured[(string) $model] = $need;
        }
        if ($measured === []) {
            return new Check('memory', Status::Info, 'memory for model ' . implode(', ', $unmeasured) . ' was not measured (only tiny, base, small, medium, large-v3-turbo and large-v3 were), so it is not compared');
        }
        arsort($measured);
        $model = (string) array_key_first($measured);
        $need = $measured[$model];
        if ($f->memoryAvailableBytes === null) {
            return new Check('memory', Status::Info, "model $model needs about $need MiB per worker; this host's available memory could not be read");
        }
        $workers = max(1, $f->supervisors === null ? 1 : array_sum(array_map(fn(Supervisor $s) => $s->workers, $f->supervisors)));
        $total = $need * $workers;
        $available = intdiv($f->memoryAvailableBytes, 1024 ** 2);
        $text = "model $model needs about $need MiB per worker once loaded and used (measured on an 11 s clip; long audio adds to this and is not measured for the shipped core: see the operations guide); $workers worker" . ($workers === 1 ? '' : 's') . ' ' . ($workers === 1 ? 'needs' : 'need') . " $total MiB, $available MiB available ({$f->memorySource})"
            . ($unmeasured === [] ? '' : '; not measured, so not counted: ' . implode(', ', $unmeasured));

        return $total > $available ? new Check('memory', Status::Warn, $text) : new Check('memory', Status::Ok, $text);
    }

    private static function sapi(): Check
    {
        return new Check('sapi', Status::Info, "doctor runs in the command line: it can't see FPM's php.ini (ffi.enable, disable_functions, memory_limit) or the environment of FPM, Octane and queue workers. Check them where those run");
    }

    private static function category(Facts $f): string
    {
        return $f->core->error?->value ?? 'platform_unsupported';
    }
}
