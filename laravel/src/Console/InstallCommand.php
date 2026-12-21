<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Console;

use Illuminate\Console\Command;
use Sussurrante\Whisper\Exception\WhisperException;
use Sussurrante\Whisper\Whisper;

final class InstallCommand extends Command
{
    protected $signature = 'whisper:install {--model=* : A Model id to download besides the default} {--force : Re-verify every model first and fetch again what fails}';

    protected $description = 'Install the Whisper Native core and the default model (idempotent)';

    public function handle(Whisper $whisper): int
    {
        try {
            $root = $whisper->models()->cacheRoot();
            if (! is_dir($root) && ! @mkdir($root, 0775, true) && ! is_dir($root)) {
                $this->components->error("The cache root $root cannot be created.");

                return self::FAILURE;
            }
            if (! file_exists("$root/.gitignore")) {
                file_put_contents("$root/.gitignore", "*\n!.gitignore\n");
            }

            $this->components->info('Installing the Native core');
            $last = -1;
            $status = $whisper->core()->install(function (int $done, ?int $total) use (&$last): void {
                $percent = $total ? intdiv($done * 100, $total) : 0;
                if ($percent !== $last && $percent % 10 === 0) {
                    $this->line("  downloading the Native core: $percent%");
                    $last = $percent;
                }
            });
            $this->components->twoColumnDetail('Native core', "{$status->state->value} ({$status->version}, {$status->target})");

            // The registry default always, then each --model.
            $ids = [null, ...array_values(array_unique((array) $this->option('model')))];
            foreach ($ids as $id) {
                if ($this->option('force')) {
                    foreach ($whisper->models()->list() as $m) {
                        if (($id === null || $m->id === $id) && $m->state->value === 'present') {
                            try {
                                $whisper->models()->verify($m->id);
                            } catch (WhisperException) {
                                // verify() removed the failing file; the download below fetches it again.
                            }
                        }
                    }
                }
                $this->components->info('Downloading model ' . ($id ?? '(default)'));
                $whisper->models()->download($id);
            }
        } catch (WhisperException $e) {
            $this->components->error("{$e->category()->value}: {$e->getMessage()}");

            return self::FAILURE;
        }
        $this->components->info("Done. Cache root: $root");

        return self::SUCCESS;
    }
}
