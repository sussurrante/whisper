<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Unit;

use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;

/**
 * `$response->language` must keep working whether laravel/ai's TranscriptionResponse has no such
 * field (today) or gains `?string $language` later: a redeclaration as `readonly` would be a fatal
 * error at class load in the second case (docs/upstream.md, hard rule 7). Each case runs in its own
 * PHP process because the parent class is chosen before the autoloader loads it.
 */
final class ResponseLanguageTest extends TestCase
{
    /** @return array<string, array{string, bool}> */
    public static function parents(): array
    {
        return [
            'the installed laravel/ai' => ['installed', false],
            'a parent with the field and a constructor argument' => ['ctor', true],
            'a parent with a readonly field and a constructor argument' => ['ctor-readonly', true],
            'a parent with the field and no constructor argument' => ['prop', true],
        ];
    }

    #[DataProvider('parents')]
    public function test_language_reads_the_detected_language_whatever_the_parent_declares(string $mode, bool $parentDeclares): void
    {
        $out = $this->probe($mode);

        $this->assertSame('it', $out['language']);
        $this->assertTrue($out['isset']);
        $this->assertSame('it', $out['coalesce']);
        $this->assertNull($out['null_language']);
        $this->assertFalse($out['null_isset']);
        $this->assertSame(0.9, $out['probability']);
        $this->assertSame('it', $out['transcript_language']);
        $this->assertSame('ciao', $out['text']);
        $this->assertSame('it', $out['json_language'], 'json_encode($response) still has `language`');
        $this->assertSame('it', $out['roundtrip_language']);
        $this->assertSame($parentDeclares, $out['parent_declares_language'], 'the probe ran against the parent it claims');
    }

    /** @return array<string, mixed> */
    private function probe(string $mode): array
    {
        $cmd = [PHP_BINARY, '-d', 'display_errors=stderr', __DIR__ . '/../Support/response_probe.php', $mode];
        $p = proc_open($cmd, [1 => ['pipe', 'w'], 2 => ['pipe', 'w']], $pipes);
        $this->assertIsResource($p);
        $stdout = stream_get_contents($pipes[1]);
        $stderr = stream_get_contents($pipes[2]);
        $status = proc_close($p);

        $this->assertSame(0, $status, "probe `$mode` failed:\n$stderr$stdout");
        $this->assertSame('', trim($stderr), "probe `$mode` printed diagnostics");

        return json_decode(trim((string) $stdout), true, flags: JSON_THROW_ON_ERROR);
    }
}
