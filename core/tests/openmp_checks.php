<?php
// ADR 0004's release requirements that need PHP, checked on the built cdylib of a target (#38):
//   callbacks  the abort hook runs (on the calling thread, or PHP's FFI would crash) and does not
//              change the Transcript;
//   alarm      a SIGALRM handler runs at the next abort poll during an FFI call, and the call
//              returns `aborted` soon after;
//   fork       a pcntl_fork child that transcribes completes, with the parent's Transcript.
// Byte identity to OpenMP off is a Rust test (whisper-cli/tests/openmp.rs).
//
//   php openmp_checks.php <cdylib> <model> <audio.wav>      (needs ext-ffi and pcntl)
declare(strict_types=1);

[$_, $lib, $model, $audio] = $argv;
$ffi = FFI::cdef(<<<'H'
typedef unsigned long size_t;
typedef struct wsp_model wsp_model;
char *wsp_info(void);
wsp_model *wsp_model_load(const char *path, char **error_envelope);
char *wsp_transcribe_file_run(wsp_model *m, const char *path, const char *options, const char *run,
                              int (*abort)(void *), void *user_data);
void wsp_model_free(wsp_model *m);
void wsp_string_free(char *s);
H, $lib);

function take(FFI $ffi, $p): array
{
    $s = FFI::string($p);
    $ffi->wsp_string_free($p);

    return json_decode($s, true, 512, JSON_THROW_ON_ERROR);
}

function ms(int $t0): int
{
    return intdiv(hrtime(true) - $t0, 1_000_000);
}

function check(string $name, bool $ok, array $detail = []): void
{
    echo json_encode(['check' => $name, 'ok' => $ok] + $detail), "\n";
    if (! $ok) {
        exit(1);
    }
}

$err = $ffi->new('char*');
$m = $ffi->wsp_model_load($model, FFI::addr($err));
check('model_loads', $m !== null);
$opts = '{"threads":4}';
$run = fn (?callable $abort = null) => take($ffi, $ffi->wsp_transcribe_file_run($m, $audio, $opts, null, $abort, null));

// callbacks
$plain = $run();
check('plain_run_ok', $plain['ok'] === true);
$polls = 0;
$hooked = $run(function ($ud) use (&$polls): int {
    $polls++;

    return 0;
});
check('callbacks_on_the_calling_thread', $polls > 0 && $hooked['ok'] === true
    && json_encode($hooked['result']) === json_encode($plain['result']), ['polls' => $polls]);

// alarm
pcntl_async_signals(true);
$flag = false;
$handlerAt = null;
$t0 = hrtime(true);
pcntl_signal(SIGALRM, function () use (&$flag, &$handlerAt, $t0): void {
    $flag = true;
    $handlerAt = ms($t0);
});
$seenAt = null;
$abort = function ($ud) use (&$flag, &$seenAt, $t0): int {
    $stop = $flag; // read once: the handler can run between two reads
    if ($stop && $seenAt === null) {
        $seenAt = ms($t0);
    }

    return $stop ? 1 : 0;
};
pcntl_alarm(1);
$r = null;
for ($i = 0; $i < 30 && ($r === null || $r['ok']); $i++) {
    $r = $run($abort);
}
$returnedAt = ms($t0);
check('sigalrm_handled_at_the_next_abort_poll', $flag && ! $r['ok'] && $r['error']['code'] === 'aborted'
    && $seenAt !== null && $returnedAt - $seenAt < 2000,
    ['handler_ms' => $handlerAt, 'hook_saw_ms' => $seenAt, 'returned_ms' => $returnedAt, 'code' => $r['error']['code'] ?? null]);
pcntl_signal(SIGALRM, SIG_DFL);

// fork
$pid = pcntl_fork();
if ($pid === 0) {
    $c = $run();
    exit($c['ok'] === true && json_encode($c['result']) === json_encode($plain['result']) ? 0 : 3);
}
$t = hrtime(true);
$status = 0;
$done = false;
while (ms($t) < 180_000) {
    if (pcntl_waitpid($pid, $status, WNOHANG) === $pid) {
        $done = true;
        break;
    }
    usleep(100_000);
}
if (! $done) {
    posix_kill($pid, SIGKILL);
    pcntl_waitpid($pid, $status);
}
check('forked_child_completes_with_the_parents_transcript', $done && pcntl_wexitstatus($status) === 0,
    ['waited_ms' => ms($t), 'exit' => $done ? pcntl_wexitstatus($status) : 'hung, killed']);

$ffi->wsp_model_free($m);
echo "all OpenMP release checks passed\n";
