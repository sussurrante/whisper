<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Feature;

use Illuminate\Support\Facades\Artisan;
use Sussurrante\Whisper\Laravel\Tests\TestCase;

/**
 * The real gatherer over a temp cache root. There is no pin file in a development checkout, so
 * the core is unverifiable here; the success-bar CI job runs doctor against a real core.
 */
final class DoctorOnThisHostTest extends TestCase
{
    private string $root;

    protected function setUp(): void
    {
        parent::setUp();
        $this->root = sys_get_temp_dir() . '/whisper-doctor-' . bin2hex(random_bytes(4));
        config(['whisper.cache_root' => $this->root]);
    }

    protected function tearDown(): void
    {
        exec('chmod -R u+rwx ' . escapeshellarg($this->root) . ' 2>/dev/null; rm -rf ' . escapeshellarg($this->root));
        parent::tearDown();
    }

    /** @return array<string, array{status: string, message: string}> */
    private function run_(): array
    {
        $exit = Artisan::call('whisper:doctor', ['--json' => true]);
        $json = json_decode(Artisan::output(), true, 512, JSON_THROW_ON_ERROR);
        $this->assertSame($json['status'] === 'fail' ? 1 : 0, $exit);

        return array_column($json['checks'], null, 'name');
    }

    public function test_an_empty_cache_fails_on_the_core_and_the_model_and_creates_nothing(): void
    {
        $checks = $this->run_();

        $this->assertSame('fail', $checks['core']['status']);
        $this->assertSame('fail', $checks['model']['status']);
        $this->assertStringContainsString('whisper:install', $checks['model']['message']);
        $this->assertSame('ok', $checks['cache_root']['status'], 'a root that does not exist yet is fine when its parent can be written');
        $this->assertDirectoryDoesNotExist($this->root);
    }

    public function test_it_skips_the_test_transcription_when_the_core_is_not_usable_and_says_so(): void
    {
        $checks = $this->run_();

        $this->assertSame('ok', $checks['probe']['status']);
        $this->assertStringContainsString('no test transcription run', $checks['probe']['message']);
    }

    public function test_a_cache_root_that_cannot_be_written_fails(): void
    {
        if (function_exists('posix_geteuid') && posix_geteuid() === 0) {
            $this->markTestSkipped('root can write anywhere');
        }
        mkdir($this->root, 0555, true);

        $checks = $this->run_();

        $this->assertSame('fail', $checks['cache_root']['status']);
    }

    public function test_a_model_given_as_a_path_is_checked_as_a_file(): void
    {
        mkdir($this->root, 0775, true);
        file_put_contents("{$this->root}/custom.bin", 'x');
        config(['whisper.model' => "{$this->root}/custom.bin"]);

        $this->assertSame('ok', $this->run_()['model']['status']);

        config(['whisper.model' => "{$this->root}/nope.bin"]);
        $this->assertSame('fail', $this->run_()['model']['status']);
    }
}
