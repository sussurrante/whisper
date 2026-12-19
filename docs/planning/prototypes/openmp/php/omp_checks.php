<?php
// ADR 0004 checks. php omp_checks.php <lib> <cmd> <model> <file> [args]
//  cb | alarm <secs> | fork | imagick | other <libother.so> <before|after>
declare(strict_types=1);
[$_, $lib, $cmd, $model, $file] = $argv;
$hdr = "typedef unsigned long size_t;\n" . file_get_contents(__DIR__ . '/../crates/ffi/include/wsp.h');
$O = '{"threads":4}';
$ffi = null;
function ffi(): FFI { global $ffi, $hdr, $lib; return $ffi ??= FFI::cdef($hdr, $lib); }
function take($p): string { $s = FFI::string($p); ffi()->wsp_string_free($p); return $s; }
function load(string $model) { $e = ffi()->new('char*'); $m = ffi()->wsp_model_load($model, FFI::addr($e)); if (!$m) { fwrite(STDERR, "load failed\n"); exit(2); } return $m; }
function ms(int $t0): int { return intdiv(hrtime(true) - $t0, 1000000); }
function run($m, string $file, string $O, $p = null, $a = null): array { return json_decode(take(ffi()->wsp_transcribe_path($m, $file, $O, $p, $a, null)), true); }
function rhash(array $r): string { return substr(hash('sha256', json_encode($r['result'] ?? $r)), 0, 12); }
function threads(): int { return (int) trim(shell_exec('ls /proc/' . getmypid() . '/task | wc -l')); }
function im_op(): array {   // OpenMP-heavy ImageMagick work
    Imagick::setResourceLimit(Imagick::RESOURCETYPE_THREAD, 4);   // the extension defaults to 1 thread (imagick.set_single_thread=1)
    $im = new Imagick(); $im->newPseudoImage(3000, 3000, 'gradient:red-blue'); $im->swirlImage(90);
    $t0 = hrtime(true); $im->blurImage(0, 12); $im->resizeImage(1200, 1200, Imagick::FILTER_LANCZOS, 1);
    return ['ms' => ms($t0), 'sig' => substr($im->getImageSignature(), 0, 12), 'threads_after_op' => threads()];
}
$m = null;
switch ($cmd) {
case 'cb':
    $m = load($model); $np = $na = 0;
    $p = function (int $x, $ud) use (&$np) { $np++; }; $a = function ($ud) use (&$na): bool { $na++; return false; };
    $r = run($m, $file, $O, $p, $a);
    echo json_encode(['php_progress_calls' => $np, 'php_abort_calls' => $na, 'diag' => $r['diag']]), "\n";
    break;
case 'alarm':
    $secs = (int) $argv[5]; $m = load($model);
    pcntl_async_signals(true);
    $tHandler = null; $flag = false; $t0 = hrtime(true);
    pcntl_signal(SIGALRM, function () use (&$flag, &$tHandler, $t0) { $flag = true; $tHandler = ms($t0); });
    $firstSeen = null; $polls = 0;
    $a = function ($ud) use (&$flag, &$firstSeen, &$polls, $t0): bool { $polls++; if ($flag && $firstSeen === null) $firstSeen = ms($t0); return $flag; };
    pcntl_alarm($secs);
    $r = run($m, $file, $O, null, $a);
    $tEnd = ms($t0);
    echo json_encode(['alarm_s' => $secs, 'handler_ran_at_ms' => $tHandler, 'abort_cb_saw_flag_at_ms' => $firstSeen, 'run_returned_at_ms' => $tEnd, 'polls' => $polls, 'ok' => $r['ok'], 'code' => $r['error']['code'] ?? null, 'diag' => $r['diag'] ?? null]), "\n";
    break;
case 'fork':
    $m = load($model); $r = run($m, $file, $O); $h = rhash($r);
    echo json_encode(['parent_first' => $h, 'ok' => $r['ok'], 'threads_after' => threads()]), "\n";
    $pid = pcntl_fork();
    if ($pid === 0) {
        $t = hrtime(true); $r2 = run($m, $file, $O);
        fwrite(STDOUT, json_encode(['child_done' => true, 'same_as_parent' => rhash($r2) === $h, 'ms' => ms($t)]) . "\n"); exit(0);
    }
    $t = hrtime(true); $status = null; $done = false; $limit = (int) ($argv[5] ?? 60);
    while (ms($t) < $limit * 1000) { if (pcntl_waitpid($pid, $status, WNOHANG) === $pid) { $done = true; break; } usleep(100000); }
    if (!$done) { posix_kill($pid, SIGKILL); pcntl_waitpid($pid, $status); }
    echo json_encode(['child_completed' => $done, 'waited_ms' => ms($t), 'exit' => $done ? pcntl_wexitstatus($status) : 'killed after timeout']), "\n";
    break;
case 'imagick':
    echo json_encode(['maps_gomp' => array_values(array_unique(preg_grep('/gomp|libomp/', file('/proc/self/maps', FILE_IGNORE_NEW_LINES) ?: [])))]), "\n";
    $b = im_op(); echo json_encode(['imagick_before' => $b, 'threads' => threads()]), "\n";
    $m = load($model); $r = run($m, $file, $O); echo json_encode(['transcribe1' => rhash($r), 'ok' => $r['ok'], 'threads' => threads()]), "\n";
    $a = im_op(); echo json_encode(['imagick_after' => $a, 'same_sig' => $a['sig'] === $b['sig']]), "\n";
    $r = run($m, $file, $O); echo json_encode(['transcribe2' => rhash($r), 'ok' => $r['ok']]), "\n";
    $c = im_op(); echo json_encode(['imagick_after2' => $c, 'same_sig' => $c['sig'] === $b['sig']]), "\n";
    break;
case 'two': // two copies of the cdylib (each with its own static runtime) in one process
    $ffi2 = FFI::cdef($hdr, $argv[5]);
    $m1 = load($model); $r = run($m1, $file, $O); echo json_encode(['copy1' => rhash($r), 'ok' => $r['ok'], 'threads' => threads()]), "\n";
    $e = $ffi2->new('char*'); $m2 = $ffi2->wsp_model_load($model, FFI::addr($e));
    $r2 = json_decode(FFI::string($ffi2->wsp_transcribe_path($m2, $file, $O, null, null, null)), true);
    echo json_encode(['copy2' => rhash($r2), 'ok' => $r2['ok'], 'threads' => threads(), 'shm' => glob('/dev/shm/*')]), "\n";
    $r = run($m1, $file, $O); echo json_encode(['copy1_again' => rhash($r)]), "\n";
    break;
case 'other': // another OpenMP runtime loaded through a second FFI lib (libother.so exports int other_sum(int))
    $other = $argv[5]; $order = $argv[6];
    $o = null; $loadOther = function () use ($other, &$o) { $o = FFI::cdef('int other_sum(int);', $other); return $o->other_sum(1000000); };
    if ($order === 'before') { echo json_encode(['other_sum' => $loadOther()]), "\n"; }
    $m = load($model); $r = run($m, $file, $O); echo json_encode(['transcribe' => rhash($r), 'ok' => $r['ok']]), "\n";
    if ($order === 'after') { echo json_encode(['other_sum' => $loadOther()]), "\n"; }
    echo json_encode(['other_sum_again' => $o->other_sum(1000000)]), "\n";
    break;
}
if ($m) ffi()->wsp_model_free($m);
