<?php
// Spike harness: drives the Native core cdylib through PHP FFI.
// php harness.php <lib> <cmd> ...
//   info
//   path    <model> <file> <opts>        -> envelope
//   buffer  <model> <file> <opts>        -> envelope (file read into memory)
//   samples <model> <f32file> <opts>     -> envelope (raw 16 kHz mono f32le)
//   abort   <model> <file> <opts>        -> abort on first poll; prints envelope + counts
//   leak    <model> <file> <opts> <variant:none|reuse|fresh> <n>
declare(strict_types=1);

[$_, $lib, $cmd] = $argv;
$hdr = "typedef unsigned long size_t;\n" . file_get_contents(__DIR__ . '/../crates/ffi/include/wsp.h');
$ffi = FFI::cdef($hdr, $lib);

function take(FFI $ffi, $p): string {       // copy a returned string, then free it through the ABI
    $s = FFI::string($p);
    $ffi->wsp_string_free($p);
    return $s;
}
function load(FFI $ffi, string $model) {
    $err = $ffi->new('char*');
    $m = $ffi->wsp_model_load($model, FFI::addr($err));
    if ($m === null) { fwrite(STDERR, take($ffi, $err) . "\n"); exit(2); }
    return $m;
}
function rss_kb(): int {
    if (is_readable('/proc/self/statm')) {
        return (int) explode(' ', file_get_contents('/proc/self/statm'))[1] * 4;
    }
    return (int) trim((string) shell_exec('ps -o rss= -p ' . getmypid()));   // macOS
}

fwrite(STDERR, json_encode(['sapi' => PHP_SAPI, 'php' => PHP_VERSION, 'ffi_enable' => ini_get('ffi.enable')]) . "\n");

switch ($cmd) {
    case 'info':
        echo take($ffi, $ffi->wsp_info()), "\n";
        break;

    case 'path':
    case 'buffer':
    case 'samples':
        [, , , $model, $file, $opts] = $argv;
        $m = load($ffi, $model);
        $progress = [];
        $pcb = function (int $p, $ud) use (&$progress): void { $progress[] = $p; };
        $acb = function ($ud): bool { return false; };
        if ($cmd === 'path') {
            $r = $ffi->wsp_transcribe_path($m, $file, $opts, $pcb, $acb, null);
        } elseif ($cmd === 'buffer') {
            $bytes = file_get_contents($file);
            $buf = FFI::new('unsigned char[' . strlen($bytes) . ']');
            FFI::memcpy($buf, $bytes, strlen($bytes));
            $r = $ffi->wsp_transcribe_buffer($m, $buf, strlen($bytes), $opts, $pcb, $acb, null);
        } else {
            $bytes = file_get_contents($file);
            $n = intdiv(strlen($bytes), 4);
            $buf = FFI::new("float[$n]");
            FFI::memcpy($buf, $bytes, $n * 4);
            $r = $ffi->wsp_transcribe_samples($m, $buf, $n, $opts, $pcb, $acb, null);
        }
        echo take($ffi, $r), "\n";
        fwrite(STDERR, json_encode(['progress_seen' => $progress]) . "\n");
        $ffi->wsp_model_free($m);
        break;

    case 'abort':
        [, , , $model, $file, $opts] = $argv;
        $m = load($ffi, $model);
        $polls = 0;
        $acb = function ($ud) use (&$polls): bool { $polls++; return true; };
        $t = hrtime(true);
        $r = take($ffi, $ffi->wsp_transcribe_path($m, $file, $opts, null, $acb, null));
        echo $r, "\n";
        fwrite(STDERR, json_encode(['php_abort_polls' => $polls, 'ms' => intdiv(hrtime(true) - $t, 1000000)]) . "\n");
        // The handle must still be usable after an abort.
        $r2 = json_decode(take($ffi, $ffi->wsp_transcribe_path($m, $file, $opts, null, null, null)), true);
        fwrite(STDERR, json_encode(['after_abort_ok' => $r2['ok']]) . "\n");
        $ffi->wsp_model_free($m);
        break;

    case 'leak':
        [, , , $model, $file, $opts, $variant, $n] = $argv;
        $n = (int) $n;
        $m = load($ffi, $model);
        $count = 0;
        $pcbShared = function (int $p, $ud) use (&$count): void { $count++; };
        $acbShared = function ($ud) use (&$count): bool { $count++; return false; };
        // 'cdata': convert the closures to C function pointers ONCE, then pass the CData.
        $pcbC = $acbC = null;
        if ($variant === 'cdata') {
            $slots = $ffi->new('struct { wsp_progress_cb p; wsp_abort_cb a; }');
            $slots->p = $pcbShared; $slots->a = $acbShared;
            $pcbC = $slots->p; $acbC = $slots->a;
            fwrite(STDERR, 'slot type: ' . FFI::typeof($pcbC)->getName() . "\n");
        }
        $first = null;
        for ($i = 0; $i < $n; $i++) {
            switch ($variant) {
                case 'none':  $p = null; $a = null; break;
                case 'reuse': $p = $pcbShared; $a = $acbShared; break;
                case 'cdata': $p = $pcbC; $a = $acbC; break;
                case 'fresh':
                    $p = function (int $x, $ud) use (&$count): void { $count++; };
                    $a = function ($ud) use (&$count): bool { $count++; return false; };
                    break;
                default: throw new RuntimeException("variant $variant");
            }
            $r = take($ffi, $ffi->wsp_transcribe_path($m, $file, $opts, $p, $a, null));
            $res = json_decode($r, true)['result'] ?? null;
            $first ??= $res;
            if ($res !== $first) { fwrite(STDERR, "result drifted at $i\n"); }
            if ($i % 20 === 0 || $i === $n - 1) {
                echo json_encode(['i' => $i, 'rss_kb' => rss_kb(), 'php_mem' => memory_get_usage(), 'php_mem_real' => memory_get_usage(true), 'cb_calls' => $count]), "\n";
            }
            unset($p, $a);
        }
        $ffi->wsp_model_free($m);
        break;

    default:
        fwrite(STDERR, "unknown cmd\n");
        exit(64);
}
