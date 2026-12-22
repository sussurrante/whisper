<?php

declare(strict_types=1);

/**
 * One transcription of a fixture under one adapter, for docs/herd-check/herd-check.sh.
 *
 *   php probe.php <sdk dir> <auto|ffi|process> <wav> <model id> <cache root>
 *
 * Prints one JSON line (what happened, with the PHP facts that matter) and one `RESULT` line
 * the script parses. Exit 0 only when the transcription worked and read the fixture's famous
 * sentence; 1 on a failure of any kind (the category is the SDK's, or the PHP throwable's class);
 * 2 on a usage error. It reads no configuration and writes nothing but the cache root.
 */

if ($argc !== 6) {
    fwrite(STDERR, "usage: php probe.php <sdk dir> <auto|ffi|process> <wav> <model id> <cache root>\n");
    exit(2);
}
[, $sdk, $adapter, $wav, $model, $cache] = $argv;

$autoload = $sdk . '/vendor/autoload.php';
if (! is_file($autoload)) {
    fwrite(STDERR, "no $autoload: run composer install in the SDK directory\n");
    exit(2);
}
require $autoload;

use Sussurrante\Whisper\Exception\WhisperException;
use Sussurrante\Whisper\Whisper;

$facts = [
    'php' => PHP_VERSION,
    'sapi' => PHP_SAPI,
    'ffi_extension' => extension_loaded('ffi'),
    'ffi_enable' => ini_get('ffi.enable'),
];
$started = hrtime(true);

try {
    $whisper = Whisper::create(adapter: $adapter, model: $model, cacheRoot: $cache);
    $transcript = $whisper->transcribe($wav);
    $used = $whisper->adapter();
    $text = $transcript->text;
    $normalised = trim((string) preg_replace('~[^a-z ]+~', '', strtolower($text)));
    $match = str_contains($normalised, 'ask not what your country can do for you');
    echo json_encode($facts + [
        'requested' => $adapter,
        'used' => $used,
        'ok' => true,
        'ms' => intdiv(hrtime(true) - $started, 1_000_000),
        'language' => $transcript->language,
        'segments' => count($transcript->segments),
        'text' => $text,
    ], JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
    echo "RESULT requested=$adapter used=$used ok=yes match=" . ($match ? 'yes' : 'no') . " category=-\n";
    exit($match ? 0 : 1);
} catch (Throwable $e) {
    $category = $e instanceof WhisperException ? $e->category()->value : 'php:' . $e::class;
    echo json_encode($facts + [
        'requested' => $adapter,
        'used' => null,
        'ok' => false,
        'ms' => intdiv(hrtime(true) - $started, 1_000_000),
        'category' => $category,
        'message' => $e->getMessage(),
    ], JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
    echo "RESULT requested=$adapter used=- ok=no match=no category=$category\n";
    exit(1);
}
