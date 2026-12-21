<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Support;

use Illuminate\Log\LogManager;
use Psr\Log\AbstractLogger;

/** Swaps the application's log manager for one that records what is logged, whatever the channel. */
final class RecordingLog extends AbstractLogger
{
    /** @var list<array{level: string, message: string, context: array<string, mixed>}> */
    public array $records = [];

    public static function install(\Illuminate\Contracts\Foundation\Application $app): self
    {
        $log = new self();
        $app->instance('log', new class ($app, $log) extends LogManager {
            public function __construct($app, private readonly RecordingLog $log)
            {
                parent::__construct($app);
            }

            public function channel($channel = null)
            {
                return $this->log;
            }
        });

        return $log;
    }

    public function log($level, string|\Stringable $message, array $context = []): void
    {
        $this->records[] = ['level' => (string) $level, 'message' => (string) $message, 'context' => $context];
    }

    /** @return list<string> */
    public function messages(string $level): array
    {
        return array_values(array_map(fn($r) => $r['message'], array_filter($this->records, fn($r) => $r['level'] === $level)));
    }
}
