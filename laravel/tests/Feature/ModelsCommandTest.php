<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Feature;

use Illuminate\Support\Facades\Artisan;
use Sussurrante\Whisper\Laravel\Tests\TestCase;
use Sussurrante\Whisper\Models\Registry;

final class ModelsCommandTest extends TestCase
{
    private string $root;

    protected function setUp(): void
    {
        parent::setUp();
        $this->root = sys_get_temp_dir() . '/whisper-models-' . bin2hex(random_bytes(4));
        config(['whisper.cache_root' => $this->root]);
    }

    protected function tearDown(): void
    {
        exec('chmod -R u+rwx ' . escapeshellarg($this->root) . ' 2>/dev/null; rm -rf ' . escapeshellarg($this->root));
        parent::tearDown();
    }

    /** The registry's `base`: a sparse file of the right size is "present" (listing checks the size, a verify re-hashes). */
    private function presentBase(): string
    {
        $base = Registry::embedded()->require('base');
        mkdir("{$this->root}/models/base", 0775, true);
        $path = "{$this->root}/models/base/{$base['sha256']}.bin";
        $f = fopen($path, 'w');
        ftruncate($f, $base['size']);
        fclose($f);

        return $path;
    }

    public function test_it_is_registered(): void
    {
        $this->assertArrayHasKey('whisper:models', Artisan::all());
    }

    public function test_it_lists_every_registry_model_with_its_state_and_the_cache_root(): void
    {
        $path = $this->presentBase();

        // A table row holds the id, state and file: read the whole output (one expectation per output write on Laravel 12.77).
        $exit = Artisan::call('whisper:models');
        $output = Artisan::output();

        $this->assertSame(0, $exit);
        $this->assertMatchesRegularExpression('~\\| base +\\| present +\\| 148\\.0 MB +\\| ' . preg_quote($path, '~') . ' +\\|~', $output);
        $this->assertMatchesRegularExpression('~\\| large-v3-turbo +\\| missing~', $output);
        $this->assertStringContainsString("Cache root: {$this->root}", $output);
    }

    public function test_listing_creates_nothing(): void
    {
        $this->artisan('whisper:models')->assertExitCode(0);

        $this->assertDirectoryDoesNotExist($this->root);
    }

    public function test_prune_removes_stale_files_and_keeps_the_current_one(): void
    {
        $current = $this->presentBase();
        $stale = "{$this->root}/models/base/" . str_repeat('a', 64) . '.bin';
        file_put_contents($stale, 'old');

        $this->artisan('whisper:models', ['--prune' => true])
            ->assertExitCode(0)
            ->expectsOutputToContain('removed models/base/' . str_repeat('a', 64) . '.bin')
            ->expectsOutputToContain('1 stale file removed');

        $this->assertFileDoesNotExist($stale);
        $this->assertFileExists($current);
    }

    public function test_an_unusable_cache_root_exits_1_with_the_category(): void
    {
        file_put_contents($this->root, 'a file, not a directory');

        $this->artisan('whisper:models')->assertExitCode(1)->expectsOutputToContain('cache_unusable');
    }
}
