<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Unit;

use PHPUnit\Framework\TestCase;
use Sussurrante\Whisper\Laravel\Doctor\HorizonSupervisors;

final class HorizonSupervisorsTest extends TestCase
{
    private const QUEUE = ['connections' => ['redis' => ['retry_after' => 700], 'other' => []]];

    public function test_no_horizon_config_means_nothing_is_visible(): void
    {
        $this->assertNull(HorizonSupervisors::read([], self::QUEUE, 'production', null));
        $this->assertNull(HorizonSupervisors::read(['defaults' => ['a' => []]], self::QUEUE, 'production', null), 'no environment entry');
    }

    public function test_the_environment_overrides_the_defaults_and_max_processes_beats_processes(): void
    {
        $horizon = [
            'defaults' => ['supervisor-1' => ['connection' => 'redis', 'queue' => ['transcribe'], 'processes' => 2, 'timeout' => 600]],
            'environments' => ['production' => ['supervisor-1' => ['maxProcesses' => 5]], 'local' => ['supervisor-1' => ['processes' => 1]]],
        ];

        [$s] = HorizonSupervisors::read($horizon, self::QUEUE, 'production', null);

        $this->assertSame(['supervisor-1', 'redis', ['transcribe'], 5, 600, 700], [$s->name, $s->connection, $s->queues, $s->workers, $s->timeout, $s->retryAfter]);
    }

    public function test_horizons_own_defaults_apply_and_a_connection_without_retry_after_is_the_connectors_60(): void
    {
        $horizon = ['environments' => ['production' => ['s' => ['connection' => 'other']]]];

        [$s] = HorizonSupervisors::read($horizon, self::QUEUE, 'production', null);

        $this->assertSame([['default'], 1, 60, 60], [$s->queues, $s->workers, $s->timeout, $s->retryAfter]);
    }

    public function test_the_wildcard_environment_is_used_when_there_is_no_exact_one_and_a_queue_comma_list_is_split(): void
    {
        $horizon = ['environments' => ['*' => ['s' => ['queue' => 'a, b']]]];

        [$s] = HorizonSupervisors::read($horizon, self::QUEUE, 'staging', null);

        $this->assertSame(['a', 'b'], $s->queues);
    }

    public function test_a_queue_filter_keeps_the_supervisors_that_serve_it(): void
    {
        $horizon = ['environments' => ['production' => ['x' => ['queue' => ['default']], 'y' => ['queue' => ['transcribe']]]]];

        $only = HorizonSupervisors::read($horizon, self::QUEUE, 'production', 'transcribe');

        $this->assertSame(['y'], array_map(fn($s) => $s->name, $only));
    }
}
