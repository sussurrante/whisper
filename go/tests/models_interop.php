<?php
// The PHP SDK's side of the Go module's model interop tests (php_interop_test.go; the same script as
// the Rust crate's): the SDK's own model management and its own per-model lock, driven from the
// command line.
//   models_interop.php <php/vendor/autoload.php> <action> <cache root> [args...]
// actions: download <endpoint> | verify | list | hold <seconds> <file to leave behind> | acquire
declare(strict_types=1);

use Sussurrante\Whisper\Models\CacheRoot;
use Sussurrante\Whisper\Models\Models;
use Sussurrante\Whisper\Models\Registry;

require $argv[1];
$action = $argv[2];
$root = $argv[3];
$id = 'silero-v6.2.0';
$sha = Registry::embedded()->require($id)['sha256'];

switch ($action) {
    case 'download':
        (new Models(cacheRoot: $root, hfEndpoint: $argv[4], offline: false))->download($id);
        echo "downloaded\n";
        break;
    case 'verify':
        (new Models(cacheRoot: $root, offline: true))->verify($id);
        echo "verified\n";
        break;
    case 'list':
        foreach ((new Models(cacheRoot: $root))->list() as $m) {
            if ($m->id === $id) {
                echo $m->state->value, "\n";
            }
        }
        break;
    case 'hold':
        // The SDK's lock, held while a "download" lands the file, as a downloading process would.
        $lock = CacheRoot::lock($root, $id, $sha, create: true);
        echo "locked\n";
        flush();
        usleep((int) ((float) $argv[4] * 1e6));
        copy($argv[5], "$root/models/$id/$sha.bin");
        flock($lock, LOCK_UN);
        break;
    case 'acquire':
        $began = microtime(true);
        $waited = false;
        $lock = CacheRoot::lock($root, $id, $sha, create: true, onWait: function () use (&$waited): void {
            $waited = true;
        });
        printf("%s %.2f\n", $waited ? 'waited' : 'free', microtime(true) - $began);
        flock($lock, LOCK_UN);
        break;
    default:
        fwrite(STDERR, "unknown action $action\n");
        exit(2);
}
