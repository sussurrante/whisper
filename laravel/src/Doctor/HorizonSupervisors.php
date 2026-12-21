<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Doctor;

/**
 * Workers and job timeouts are visible only through Horizon's config (`horizon.defaults` merged
 * with `horizon.environments.<env>`, or `*`). A plain `queue:work` has its numbers on the command
 * line, where nothing here can read them.
 */
final class HorizonSupervisors
{
    /**
     * @param  array<string, mixed>  $horizon  `config('horizon')`
     * @param  array<string, mixed>  $queue  `config('queue')`
     * @param  ?string  $queueName  keep only the supervisors that serve this queue
     * @return ?list<Supervisor> null when no Horizon config is visible
     */
    public static function read(array $horizon, array $queue, string $environment, ?string $queueName): ?array
    {
        $environments = $horizon['environments'] ?? null;
        if (! is_array($environments)) {
            return null;
        }
        $mine = $environments[$environment] ?? $environments['*'] ?? null;
        if (! is_array($mine)) {
            return null;
        }
        $defaults = is_array($horizon['defaults'] ?? null) ? $horizon['defaults'] : [];
        $out = [];
        foreach ($mine as $name => $overrides) {
            $merged = array_replace_recursive(is_array($defaults[$name] ?? null) ? $defaults[$name] : [], is_array($overrides) ? $overrides : []);
            $queues = array_values(array_filter(array_map('trim', is_array($merged['queue'] ?? null) ? array_map('strval', $merged['queue']) : explode(',', (string) ($merged['queue'] ?? 'default'))), fn($q) => $q !== ''));
            if ($queueName !== null && ! in_array($queueName, $queues, true)) {
                continue;
            }
            $connection = (string) ($merged['connection'] ?? 'redis');
            $retryAfter = $queue['connections'][$connection]['retry_after'] ?? 90;
            $out[] = new Supervisor(
                (string) $name,
                $connection,
                $queues,
                max(1, (int) ($merged['maxProcesses'] ?? $merged['processes'] ?? 1)),
                (int) ($merged['timeout'] ?? 60),
                is_numeric($retryAfter) ? (int) $retryAfter : null,
            );
        }

        return $out;
    }
}
