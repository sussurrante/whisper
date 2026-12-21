<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel;

use Illuminate\Contracts\Events\Dispatcher;
use Laravel\Ai\Contracts\Gateway\TranscriptionGateway;
use Laravel\Ai\Contracts\Providers\TranscriptionProvider;
use Laravel\Ai\Providers\Concerns\GeneratesTranscriptions;
use Laravel\Ai\Providers\Concerns\HasTranscriptionGateway;
use Laravel\Ai\Providers\Provider;
use Sussurrante\Whisper\Models\Registry;

/**
 * The `whisper` driver. An `ai.providers.*` entry may override only `models.transcription.default`,
 * `threads` and `timeout`; everything else is in `config/whisper.php`.
 */
final class WhisperProvider extends Provider implements TranscriptionProvider
{
    use GeneratesTranscriptions;
    use HasTranscriptionGateway;

    public function __construct(protected array $config, protected Dispatcher $events, TranscriptionGateway $gateway)
    {
        $this->transcriptionGateway = $gateway;
    }

    /** Entry `models.transcription.default`, then `whisper.model`, then the registry default. */
    public function defaultTranscriptionModel(): string
    {
        $model = $this->config['models']['transcription']['default'] ?? config('whisper.model') ?? null;

        return is_string($model) && $model !== '' ? $model : Registry::embedded()->default();
    }
}
