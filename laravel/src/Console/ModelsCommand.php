<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Console;

use Illuminate\Console\Command;
use Sussurrante\Whisper\Exception\WhisperException;
use Sussurrante\Whisper\Models\ModelState;
use Sussurrante\Whisper\Whisper;

final class ModelsCommand extends Command
{
    protected $signature = 'whisper:models {--prune : Remove stale files from the model cache}';

    protected $description = 'List the registry models and whether each is in the cache';

    public function handle(Whisper $whisper): int
    {
        try {
            if ($this->option('prune')) {
                $removed = $whisper->models()->prune();
                foreach ($removed as $path) {
                    $this->line("removed $path");
                }
                $this->components->info(count($removed) . ' stale file' . (count($removed) === 1 ? '' : 's') . ' removed');
            }
            $rows = array_map(fn($m) => [
                $m->id,
                $m->state->value,
                $m->bytes === null ? '' : number_format($m->bytes / 1e6, 1) . ' MB',
                $m->state === ModelState::Present || $m->state === ModelState::Stale ? (string) $m->path : '',
            ], $whisper->models()->list());
            $this->table(['Model', 'State', 'Size', 'File'], $rows);
            $this->line('Cache root: ' . $whisper->models()->cacheRoot());
        } catch (WhisperException $e) {
            $this->components->error("{$e->category()->value}: {$e->getMessage()}");

            return self::FAILURE;
        }

        return self::SUCCESS;
    }
}
