<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel;

/**
 * Process-wide (one per container), because the single `Whisper` is: every provider entry shares
 * its one loaded model, so two entries with different models swap it (#15 Q16). Logs the first
 * swap at `info`, then stays quiet.
 *
 * @internal
 */
final class ModelSwapLog
{
    private ?string $last = null;

    private bool $logged = false;

    public function __construct(private readonly object $logger) {}

    public function note(string $model): void
    {
        if ($this->last !== null && $this->last !== $model && ! $this->logged && method_exists($this->logger, 'info')) {
            $this->logger->info("whisper: this worker swapped models ({$this->last} to {$model}); give each model its own queue to avoid reloading");
            $this->logged = true;
        }
        $this->last = $model;
    }
}
