<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Feature;

use Illuminate\Support\Facades\Artisan;
use PHPUnit\Framework\Attributes\DataProvider;
use Sussurrante\Whisper\Core\CoreState;
use Sussurrante\Whisper\Core\CoreStatus;
use Sussurrante\Whisper\Environment;
use Sussurrante\Whisper\ErrorCategory;
use Sussurrante\Whisper\Laravel\Doctor\Facts;
use Sussurrante\Whisper\Laravel\Doctor\HostFacts;
use Sussurrante\Whisper\Laravel\Doctor\Probe;
use Sussurrante\Whisper\Laravel\Tests\Support\Healthy;
use Sussurrante\Whisper\Laravel\Tests\TestCase;

/** The command's exit code and output, over injected Facts; the real gatherer is tested below. */
final class DoctorCommandTest extends TestCase
{
    /** @param  array<string, mixed>  $changes */
    private function host(array $changes = []): void
    {
        $facts = Healthy::facts($changes);
        $this->app->bind(HostFacts::class, fn() => new class ($facts) implements HostFacts {
            public function __construct(private readonly Facts $facts) {}

            public function gather(bool $probe, ?string $queue): Facts
            {
                return $this->facts;
            }
        });
    }

    public function test_it_is_registered(): void
    {
        $this->assertArrayHasKey('whisper:doctor', Artisan::all());
    }

    public function test_it_exits_0_when_nothing_fails(): void
    {
        $this->host();

        $this->artisan('whisper:doctor')->assertExitCode(0)->expectsOutputToContain('Result: ok');
    }

    public function test_it_exits_0_with_a_warning(): void
    {
        $this->host(['ffmpegPath' => null]);

        $this->artisan('whisper:doctor')->assertExitCode(0)->expectsOutputToContain('Result: warn');
    }

    /** @return array<string, array{array<string, mixed>, string}> */
    public static function failures(): array
    {
        $unsupported = new CoreStatus(CoreState::Unsupported, '0.1.0', null, null, ErrorCategory::CpuUnsupported, 'this CPU lacks avx2');

        return [
            'core not installed' => [['core' => new CoreStatus(CoreState::NotInstalled, '0.1.0', 'linux-x86_64-v3', '/c', ErrorCategory::CoreNotInstalled, 'missing')], 'core'],
            'core does not verify' => [['core' => new CoreStatus(CoreState::Corrupt, '0.1.0', 'linux-x86_64-v3', '/c', ErrorCategory::CoreVerificationFailed, 'hash')], 'core'],
            'core unpinned' => [['core' => new CoreStatus(CoreState::Unpinned, null, null, null, ErrorCategory::Internal, 'no pin')], 'core'],
            'default model missing' => [['models' => ['base' => false]], 'model'],
            'platform or cpu unsupported' => [['core' => $unsupported, 'environment' => new Environment(null, null, 'none', $unsupported), 'probe' => null, 'probeSkipped' => 'x'], 'target'],
            'cache root not writable' => [['cacheRootProblem' => 'is not writable'], 'cache_root'],
            'probe transcription fails' => [['probe' => null, 'probeFailure' => 'core_crashed: signal 11'], 'probe'],
        ];
    }

    /** @param  array<string, mixed>  $changes */
    #[DataProvider('failures')]
    public function test_it_exits_1_on_each_fail_condition(array $changes, string $check): void
    {
        $this->host($changes);

        $this->artisan('whisper:doctor')->assertExitCode(1)->expectsOutputToContain('Result: fail');
        $this->host($changes);
        Artisan::call('whisper:doctor', ['--json' => true]);
        $json = json_decode(Artisan::output(), true);
        $this->assertSame('fail', $json['status']);
        $this->assertSame('fail', array_column($json['checks'], 'status', 'name')[$check]);
    }

    public function test_json_gives_ok_warn_or_fail_per_check_and_counts_information_as_ok(): void
    {
        $this->host(['ffmpegPath' => null]);

        $exit = Artisan::call('whisper:doctor', ['--json' => true]);
        $json = json_decode(Artisan::output(), true, 512, JSON_THROW_ON_ERROR);

        $this->assertSame(0, $exit);
        $this->assertSame('warn', $json['status']);
        $by = array_column($json['checks'], 'status', 'name');
        $this->assertSame('warn', $by['ffmpeg']);
        $this->assertSame('ok', $by['sapi']);
        $this->assertEqualsCanonicalizing(['ok', 'warn'], array_values(array_unique($by)));
    }

    public function test_it_says_it_cannot_see_fpms_php_ini(): void
    {
        $this->host();

        $this->artisan('whisper:doctor')->expectsOutputToContain("can't see FPM's php.ini");
    }

    public function test_it_warns_and_names_the_causes_when_the_effective_threads_are_below_the_requested(): void
    {
        $this->host(['probe' => new Probe(threads: 1, availableCores: 8, wallMs: 800), 'hostEnv' => ['OMP_THREAD_LIMIT' => '1']]);

        // One output line holds every name, and a pending command's expectations match one each
        // on Laravel 12.77, so read the whole output.
        $exit = Artisan::call('whisper:doctor');
        $output = Artisan::output();

        $this->assertSame(0, $exit);
        foreach (['OMP_THREAD_LIMIT', 'KMP_ALL_THREADS', 'KMP_DEVICE_THREAD_LIMIT', 'OMP_DYNAMIC', 'OMP_MAX_ACTIVE_LEVELS', 'Result: warn'] as $text) {
            $this->assertStringContainsString($text, $output);
        }
    }
}
