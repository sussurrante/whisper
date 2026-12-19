<?php
// Item 3. php alarm.php <lib> <model> <file> <threads> <alarm_s> <mode: none|cdata|throw|throw-progress> <handler: kill|log>
declare(strict_types=1);
[$_, $lib, $model, $file, $threads, $alarm, $mode, $handler] = $argv;
$hdr = "typedef unsigned long size_t;\n" . file_get_contents('/p/native-core/crates/ffi/include/wsp.h');
$ffi = FFI::cdef($hdr, $lib);
$err = $ffi->new('char*');
$m = $ffi->wsp_model_load($model, FFI::addr($err));
$t0 = null; $polls = 0; $handlerAt = null;
pcntl_async_signals(true);
if ($handler === 'kill') {
    pcntl_signal(SIGALRM, fn() => posix_kill(getmypid(), SIGKILL));   // Laravel's worker recipe
} else {
    pcntl_signal(SIGALRM, function () use (&$handlerAt, &$t0, &$polls) {
        $handlerAt = hrtime(true);
        fwrite(STDERR, sprintf("HANDLER ran at +%.3f s (after %d abort polls)\n", ($handlerAt - $t0) / 1e9, $polls));
    });
}
$cbs = ['p' => null, 'a' => null];
if ($mode !== 'none') {
    $slots = $ffi->new('struct { wsp_progress_cb p; wsp_abort_cb a; }');
    if ($mode === 'throw') {
        $slots->a = function ($ud) use (&$polls, &$t0): bool { $polls++; if ($polls === 5) throw new RuntimeException('boom from abort cb'); return false; };
        $slots->p = function (int $p, $ud): void {};
    } elseif ($mode === 'throw-progress') {
        $slots->a = function ($ud) use (&$polls): bool { $polls++; return false; };
        $slots->p = function (int $p, $ud): void { if ($p >= 0) throw new RuntimeException('boom from progress cb'); };
    } else { // cdata
        $slots->a = function ($ud) use (&$polls): bool { $polls++; return false; };
        $slots->p = function (int $p, $ud): void {};
    }
    $cbs = ['p' => $slots->p, 'a' => $slots->a];
}
$t0 = hrtime(true);
echo "START ", microtime(true), "\n";
pcntl_alarm((int) $alarm);
try {
    $r = $ffi->wsp_transcribe_path($m, $file, json_encode(['threads' => (int) $threads]), $cbs['p'], $cbs['a'], null);
    $ret = (hrtime(true) - $t0) / 1e9;
    printf("FFI call returned at +%.3f s; polls=%d; result=%s\n", $ret, $polls, substr(FFI::string($r), 0, 80));
    if ($handlerAt) printf("handler ran at +%.3f s\n", ($handlerAt - $t0) / 1e9);
} catch (Throwable $e) {
    printf("CAUGHT %s at +%.3f s: %s\n", get_class($e), (hrtime(true) - $t0) / 1e9, $e->getMessage());
}
