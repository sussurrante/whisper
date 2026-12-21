<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Feature;

use Sussurrante\Whisper\Laravel\Tests\TestCase;

/** The success path (a real core and model through the fake mirror) is the CI `success-bar` job. */
final class InstallCommandTest extends TestCase
{
    private string $root;

    protected function setUp(): void
    {
        parent::setUp();
        $this->root = sys_get_temp_dir() . '/whisper-install-' . bin2hex(random_bytes(4));
        // Nothing can be downloaded: the mirror is a closed port, so the command must fail cleanly.
        config(['whisper.cache_root' => $this->root, 'whisper.mirror' => 'http://127.0.0.1:9']);
    }

    protected function tearDown(): void
    {
        exec('rm -rf ' . escapeshellarg($this->root));
        parent::tearDown();
    }

    public function test_it_is_registered(): void
    {
        $this->assertArrayHasKey('whisper:install', \Illuminate\Support\Facades\Artisan::all());
    }

    public function test_it_creates_the_cache_root_with_a_gitignore_before_anything_else(): void
    {
        $this->artisan('whisper:install');

        $this->assertSame("*\n!.gitignore\n", file_get_contents("{$this->root}/.gitignore"));
    }

    public function test_it_fails_with_exit_1_and_the_category_when_the_core_cannot_be_installed(): void
    {
        $this->artisan('whisper:install')->assertExitCode(1)->expectsOutputToContain('Installing the Native core');
    }

    public function test_it_does_not_overwrite_an_existing_gitignore(): void
    {
        mkdir($this->root, 0775, true);
        file_put_contents("{$this->root}/.gitignore", "custom\n");

        $this->artisan('whisper:install');

        $this->assertSame("custom\n", file_get_contents("{$this->root}/.gitignore"));
    }
}
