<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel;

use Laravel\Ai\Events\ProviderFailedOver;
use Sussurrante\Whisper\Exception\WhisperException;

/** Logs every failover away from a whisper provider at `warning` (ADR 0009). */
final class LogFailover
{
    public function __construct(private readonly object $logger) {}

    public function handle(ProviderFailedOver $event): void
    {
        if (! $event->provider instanceof WhisperProvider) {
            return;
        }
        $category = $event->exception instanceof WhisperException ? $event->exception->category()->value : 'unknown';
        $this->logger->warning("whisper: provider '{$event->provider->name()}' (model {$event->model}) failed over: {$category}: {$event->exception->getMessage()}", [
            'category' => $category,
            'provider' => $event->provider->name(),
            'model' => $event->model,
        ]);
    }
}
