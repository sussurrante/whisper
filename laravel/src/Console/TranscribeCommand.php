<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Console;

use Illuminate\Console\Command;
use Laravel\Ai\Transcription;
use Sussurrante\Whisper\Exception\WhisperException;
use Sussurrante\Whisper\Laravel\WhisperTranscriptionResponse;

final class TranscribeCommand extends Command
{
    protected $signature = 'whisper:transcribe {file : The audio file} {--model= : A Model id, or a path to a model file} {--language= : ISO 639-1 code (default: detected)} {--provider=whisper : The laravel/ai provider to use} {--json : Print the response as JSON}';

    protected $description = 'Transcribe one audio file through laravel/ai (-v shows the Diagnostics)';

    public function handle(): int
    {
        $file = (string) $this->argument('file');
        if (! is_file($file) || ! is_readable($file)) {
            $this->components->error("$file is not a readable file");

            return self::FAILURE;
        }
        try {
            $pending = Transcription::fromPath($file);
            if (is_string($this->option('language')) && $this->option('language') !== '') {
                $pending = $pending->language($this->option('language'));
            }
            $model = is_string($this->option('model')) && $this->option('model') !== '' ? $this->option('model') : null;
            $response = $pending->generate(provider: (string) $this->option('provider'), model: $model);
        } catch (WhisperException $e) {
            $this->components->error("{$e->category()->value}: {$e->getMessage()}");

            return self::FAILURE;
        } catch (\Throwable $e) {
            // Another provider's failure, or laravel/ai's own (an unknown provider, a missing key).
            $this->components->error(get_class($e) . ': ' . $e->getMessage());

            return self::FAILURE;
        }

        $whisper = $response instanceof WhisperTranscriptionResponse ? $response : null;
        if ($this->option('json')) {
            $out = $whisper !== null
                ? $whisper->transcript->toArray()
                : ['text' => $response->text, 'segments' => $response->segments->map(fn($s) => ['text' => $s->text, 'start' => $s->startSeconds, 'end' => $s->endSeconds])->all()];
            if ($this->output->isVerbose() && $whisper !== null) {
                $out['diagnostics'] = $whisper->transcript->diagnostics;
            }
            $this->line((string) json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR));

            return self::SUCCESS;
        }
        $this->line($response->text);
        if ($whisper !== null) {
            $this->line(sprintf('language: %s%s, %.1f s of audio, %d segment%s', $whisper->language ?? 'unknown', $whisper->languageProbability === null ? '' : sprintf(' (%.2f)', $whisper->languageProbability), $whisper->transcript->durationSeconds(), count($whisper->transcript->segments), count($whisper->transcript->segments) === 1 ? '' : 's'), 'comment');
            if ($this->output->isVerbose()) {
                $this->line('diagnostics: ' . json_encode($whisper->transcript->diagnostics, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE));
            }
        }

        return self::SUCCESS;
    }
}
