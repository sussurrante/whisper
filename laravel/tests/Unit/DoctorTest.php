<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Unit;

use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;
use Sussurrante\Whisper\Core\CoreState;
use Sussurrante\Whisper\Core\CoreStatus;
use Sussurrante\Whisper\Environment;
use Sussurrante\Whisper\ErrorCategory;
use Sussurrante\Whisper\Laravel\Doctor\Check;
use Sussurrante\Whisper\Laravel\Doctor\Doctor;
use Sussurrante\Whisper\Laravel\Doctor\Probe;
use Sussurrante\Whisper\Laravel\Doctor\Status;
use Sussurrante\Whisper\Laravel\Doctor\Supervisor;
use Sussurrante\Whisper\Laravel\Tests\Support\Healthy;

/** #15 Q17: what fails (exit 1), what warns, what is only information. */
final class DoctorTest extends TestCase
{
    /** @param  array<string, mixed>  $changes */
    private function checks(array $changes = []): array
    {
        $out = [];
        foreach (Doctor::evaluate(Healthy::facts($changes)) as $check) {
            $out[$check->name] = $check;
        }

        return $out;
    }

    private function statusOf(string $name, array $changes = []): Status
    {
        $checks = $this->checks($changes);
        $this->assertArrayHasKey($name, $checks);

        return $checks[$name]->status;
    }

    public function test_a_healthy_host_has_no_warning_and_no_failure(): void
    {
        $checks = Doctor::evaluate(Healthy::facts());

        $this->assertSame(Status::Ok, Doctor::overall($checks));
        $this->assertSame([], array_values(array_filter($checks, fn(Check $c) => $c->status === Status::Fail || $c->status === Status::Warn)));
    }

    // Fail conditions.

    public function test_the_core_not_installed_fails(): void
    {
        $core = new CoreStatus(CoreState::NotInstalled, '0.1.0', 'linux-x86_64-v3', '/cache/core', ErrorCategory::CoreNotInstalled, 'not installed');

        $this->assertSame(Status::Fail, $this->statusOf('core', ['core' => $core]));
        $this->assertSame(Status::Fail, Doctor::overall(Doctor::evaluate(Healthy::facts(['core' => $core]))));
    }

    public function test_a_core_that_does_not_verify_fails(): void
    {
        $core = new CoreStatus(CoreState::Corrupt, '0.1.0', 'linux-x86_64-v3', '/cache/core', ErrorCategory::CoreVerificationFailed, 'hash differs');

        $this->assertSame(Status::Fail, $this->statusOf('core', ['core' => $core]));
    }

    public function test_a_core_with_no_pin_fails_because_nothing_can_verify_it(): void
    {
        $core = new CoreStatus(CoreState::Unpinned, null, null, null, ErrorCategory::Internal, 'no pin file');

        $this->assertSame(Status::Fail, $this->statusOf('core', ['core' => $core]));
    }

    public function test_the_default_model_missing_fails(): void
    {
        $this->assertSame(Status::Fail, $this->statusOf('model', ['models' => ['base' => false]]));
    }

    public function test_any_configured_model_missing_fails_and_is_named(): void
    {
        $checks = $this->checks(['models' => ['base' => true, 'small' => false]]);

        $this->assertSame(Status::Fail, $checks['model']->status);
        $this->assertStringContainsString('small', $checks['model']->message);
        $this->assertStringContainsString('--model=small', $checks['model']->message);
    }

    public function test_memory_uses_the_largest_measured_model_and_names_the_ones_it_could_not_count(): void
    {
        $checks = $this->checks(['models' => ['base' => true, 'medium' => true, 'base-q5_1' => true], 'memoryAvailableBytes' => 1000 * 1024 ** 2]);

        $this->assertSame(Status::Warn, $checks['memory']->status);
        $this->assertStringContainsString('model medium needs about 2076 MiB', $checks['memory']->message);
        $this->assertStringNotContainsString('0.4 GB', $checks['memory']->message);
        $this->assertStringContainsString('long audio adds to this and is not measured for the shipped core', $checks['memory']->message);
        $this->assertStringContainsString('not counted: base-q5_1', $checks['memory']->message);
    }

    #[DataProvider('unsupportedHosts')]
    public function test_an_unsupported_platform_or_cpu_fails(ErrorCategory $category): void
    {
        $core = new CoreStatus(CoreState::Unsupported, '0.1.0', null, null, $category, 'no core for this host');
        $changes = ['core' => $core, 'environment' => new Environment(null, null, 'none', $core), 'probe' => null, 'probeSkipped' => 'no core'];

        $this->assertSame(Status::Fail, $this->statusOf('target', $changes));
        $this->assertSame(Status::Fail, Doctor::overall(Doctor::evaluate(Healthy::facts($changes))));
    }

    /** @return array<string, array{ErrorCategory}> */
    public static function unsupportedHosts(): array
    {
        return ['platform_unsupported' => [ErrorCategory::PlatformUnsupported], 'cpu_unsupported' => [ErrorCategory::CpuUnsupported]];
    }

    public function test_a_cache_root_that_is_not_writable_fails(): void
    {
        $this->assertSame(Status::Fail, $this->statusOf('cache_root', ['cacheRootProblem' => '/cache is not writable']));
    }

    public function test_a_probe_transcription_that_fails_fails(): void
    {
        $this->assertSame(Status::Fail, $this->statusOf('probe', ['probe' => null, 'probeFailure' => 'inference_failed: boom']));
    }

    public function test_no_adapter_that_can_work_fails_under_auto_and_only_warns_when_one_is_configured(): void
    {
        $core = new CoreStatus(CoreState::Installed, '0.1.0', 'linux-x86_64-v3', '/cache/core');
        $none = new Environment('linux-x86_64-v3', null, 'neither adapter can work here', $core);

        $this->assertSame(Status::Fail, $this->statusOf('adapter', ['environment' => $none]));
        $this->assertSame(Status::Warn, $this->statusOf('adapter', ['environment' => $none, 'configuredAdapter' => 'ffi']));
    }

    // Warnings.

    public function test_the_adapter_ffi_with_ffi_enable_preload_warns_that_fpm_cannot_use_it(): void
    {
        $this->assertSame(Status::Warn, $this->statusOf('adapter', ['configuredAdapter' => 'ffi', 'ffiEnable' => 'preload']));
        $this->assertSame(Status::Info, $this->statusOf('adapter', ['configuredAdapter' => 'ffi', 'ffiEnable' => '1']));
        $this->assertSame(Status::Info, $this->statusOf('adapter', ['configuredAdapter' => 'auto', 'ffiEnable' => 'preload']));
    }

    public function test_no_ffmpeg_warns_and_ffmpeg_switched_off_does_not(): void
    {
        $this->assertSame(Status::Warn, $this->statusOf('ffmpeg', ['ffmpegPath' => null]));
        $this->assertSame(Status::Info, $this->statusOf('ffmpeg', ['ffmpeg' => false, 'ffmpegPath' => null]));
    }

    public function test_an_effective_thread_count_below_the_requested_count_warns_and_names_the_likely_causes(): void
    {
        $facts = Healthy::facts(['probe' => new Probe(threads: 1, availableCores: 8, wallMs: 900), 'hostEnv' => ['OMP_THREAD_LIMIT' => '1']]);
        $threads = null;
        foreach (Doctor::evaluate($facts) as $c) {
            if ($c->name === 'threads') {
                $threads = $c;
            }
        }

        $this->assertSame(Status::Warn, $threads->status);
        foreach (['OMP_THREAD_LIMIT', 'KMP_ALL_THREADS', 'KMP_DEVICE_THREAD_LIMIT', 'OMP_DYNAMIC', 'OMP_MAX_ACTIVE_LEVELS'] as $name) {
            $this->assertStringContainsString($name, $threads->message);
        }
        $this->assertStringContainsString('OMP_THREAD_LIMIT=1', $threads->message);
        $this->assertStringContainsString('1 thread', $threads->message);
        $this->assertStringContainsString('requested 4', $threads->message);
        $this->assertStringContainsString("this process's environment", $threads->message);
    }

    public function test_the_requested_count_is_the_configured_one_else_min_4_and_available_cores(): void
    {
        $this->assertSame(Status::Ok, $this->statusOf('threads', ['probe' => new Probe(2, 2, 10)]));
        $this->assertSame(Status::Warn, $this->statusOf('threads', ['probe' => new Probe(2, 8, 10), 'configuredThreads' => 6]));
        $this->assertSame(Status::Warn, $this->statusOf('threads', ['probe' => new Probe(3, 8, 10)]));
        // An explicit count above the available cores is honoured, so there is nothing to warn about here.
        $this->assertSame(Status::Ok, $this->statusOf('threads', ['probe' => new Probe(12, 8, 10), 'configuredThreads' => 12]));
    }

    public function test_the_threads_check_is_information_when_there_was_no_probe(): void
    {
        $this->assertSame(Status::Info, $this->statusOf('threads', ['probe' => null, 'probeSkipped' => 'the model is missing']));
    }

    public function test_threads_times_workers_above_the_available_cores_warns(): void
    {
        $supervisors = [new Supervisor('supervisor-1', 'redis', ['default'], 4, 600, 700)];

        // 4 threads x 4 workers = 16 > 8
        $this->assertSame(Status::Warn, $this->statusOf('workers', ['supervisors' => $supervisors]));
        $this->assertSame(Status::Ok, $this->statusOf('workers', ['supervisors' => [new Supervisor('s', 'redis', ['default'], 2, 600, 700)]]));
        $this->assertSame(Status::Info, $this->statusOf('workers', ['supervisors' => null]));
    }

    public function test_a_retry_after_not_above_the_job_timeout_warns(): void
    {
        $this->assertSame(Status::Warn, $this->statusOf('retry_after', ['supervisors' => [new Supervisor('s', 'redis', ['default'], 1, 600, 600)]]));
        $this->assertSame(Status::Ok, $this->statusOf('retry_after', ['supervisors' => [new Supervisor('s', 'redis', ['default'], 1, 600, 601)]]));
        $this->assertSame(Status::Info, $this->statusOf('retry_after', ['supervisors' => null]));
    }

    public function test_memory_below_what_the_model_needs_for_every_worker_warns(): void
    {
        $this->assertSame(Status::Warn, $this->statusOf('memory', ['models' => ['large-v3' => true], 'memoryAvailableBytes' => 3000 * 1024 ** 2]));
        $this->assertSame(Status::Ok, $this->statusOf('memory', ['models' => ['large-v3' => true], 'memoryAvailableBytes' => 4000 * 1024 ** 2]));
        // Two workers hold two copies.
        $two = [new Supervisor('s', 'redis', ['default'], 2, 600, 700)];
        $this->assertSame(Status::Warn, $this->statusOf('memory', ['models' => ['large-v3' => true], 'memoryAvailableBytes' => 4000 * 1024 ** 2, 'supervisors' => $two]));
    }

    public function test_a_model_nobody_measured_is_information_not_a_guess(): void
    {
        $this->assertSame(Status::Info, $this->statusOf('memory', ['models' => ['base-q5_1' => true]]));
        $this->assertSame(Status::Info, $this->statusOf('memory', ['models' => ['/models/custom.bin' => true]]));
        $this->assertSame(Status::Info, $this->statusOf('memory', ['memoryAvailableBytes' => null]));
    }

    // Information.

    public function test_it_states_the_auto_pick_and_why_the_timeout_the_target_and_the_versions(): void
    {
        $checks = $this->checks(['timeout' => 120.0]);

        $this->assertStringContainsString('auto: PHP can use FFI here', $checks['adapter']->message);
        $this->assertStringContainsString('ffi', $checks['adapter']->message);
        $this->assertStringContainsString('120', $checks['timeout']->message);
        $this->assertStringContainsString('linux-x86_64-v3', $checks['target']->message);
        $this->assertStringContainsString('0.1.0', $checks['core']->message);
        $this->assertSame(Status::Info, $checks['timeout']->status);
    }

    public function test_it_says_it_cannot_see_fpms_php_ini_or_the_workers_environment(): void
    {
        $note = $this->checks()['sapi'];

        $this->assertSame(Status::Info, $note->status);
        $this->assertStringContainsString("can't see FPM's php.ini", $note->message);
    }

    public function test_it_does_not_check_the_job_timeout_against_an_expected_time_and_says_why(): void
    {
        $this->assertStringContainsString('no per-model transcription times', $this->checks()['expected_time']->message);
    }
}
