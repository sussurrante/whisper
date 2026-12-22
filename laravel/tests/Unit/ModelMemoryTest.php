<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Tests\Unit;

use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;
use Sussurrante\Whisper\Laravel\Doctor\ModelMemory;

/** The embedded figures are #37's measurements: they may not drift from `docs/measurements/37/kv-*.json`. */
final class ModelMemoryTest extends TestCase
{
    /** @return array<string, array{string}> */
    public static function models(): array
    {
        return array_combine(ModelMemory::measuredIds(), array_map(fn($id) => [$id], ModelMemory::measuredIds()));
    }

    #[DataProvider('models')]
    public function test_the_constant_is_the_measured_rss_after_the_first_call_in_rounded_mib(string $id): void
    {
        $file = dirname(__DIR__, 3) . "/docs/measurements/37/kv-$id.json";
        if (! is_file($file)) {
            $this->markTestSkipped('the measurement files live in the monorepo, not in the split package');
        }
        $kb = json_decode((string) file_get_contents($file), true, 512, JSON_THROW_ON_ERROR)['rss_kb']['after_first_call'];

        $this->assertSame((int) round($kb / 1024), ModelMemory::megabytes($id));
    }

    public function test_the_six_measured_models_are_the_ones_embedded(): void
    {
        $this->assertSame(['tiny', 'base', 'small', 'medium', 'large-v3-turbo', 'large-v3'], ModelMemory::measuredIds());
    }
}
