<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Doctor;

/** Memory this process may still use: Linux `MemAvailable` under the cgroup limit; macOS only the total (`hw.memsize`). */
final class HostMemory
{
    /** @return array{?int, ?string} bytes and where they came from */
    public static function available(): array
    {
        if (PHP_OS_FAMILY === 'Linux') {
            $meminfo = @file_get_contents('/proc/meminfo');
            if ($meminfo !== false && preg_match('~^MemAvailable:\s+(\d+) kB~m', $meminfo, $m)) {
                $bytes = (int) $m[1] * 1024;
                $source = '/proc/meminfo';
                foreach ([['/sys/fs/cgroup/memory.max', '/sys/fs/cgroup/memory.current'], ['/sys/fs/cgroup/memory/memory.limit_in_bytes', '/sys/fs/cgroup/memory/memory.usage_in_bytes']] as [$limitFile, $usedFile]) {
                    $limit = trim((string) @file_get_contents($limitFile));
                    $used = trim((string) @file_get_contents($usedFile));
                    // "max" (v2) or a huge number (v1) is no limit.
                    if (ctype_digit($limit) && ctype_digit($used) && (float) $limit < 1e15 && (int) $limit - (int) $used < $bytes) {
                        $bytes = max(0, (int) $limit - (int) $used);
                        $source = 'the container memory limit';
                    }
                }

                return [$bytes, $source];
            }
        }
        if (PHP_OS_FAMILY === 'Darwin' && function_exists('shell_exec')) {
            $total = trim((string) @shell_exec('sysctl -n hw.memsize 2>/dev/null'));
            if (ctype_digit($total)) {
                return [(int) $total, 'total memory (hw.memsize), not what is free'];
            }
        }

        return [null, null];
    }
}
