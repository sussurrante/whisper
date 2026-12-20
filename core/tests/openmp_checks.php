<?php
// ADR 0004's release requirements that need PHP, checked on the built cdylib of a target (#38):
//   callbacks  the abort hook runs (on the calling thread, or PHP's FFI would crash) and does not
//              change the Transcript;
//   alarm      a SIGALRM handler runs at the next abort poll during an FFI call, and the call
//              returns `aborted` soon after;
//   fork       a pcntl_fork child that transcribes completes, with the parent's Transcript.
// Byte identity to OpenMP off is a Rust test (whisper-cli/tests/openmp.rs).
//
//   php openmp_checks.php <cdylib> <model> <audio.wav> [fork-only]   (needs ext-ffi and pcntl)
//
// `fork-only` runs just the fork probe and prints what the child's runs looked like: CI runs it
// once more under a KMP_BLOCKTIME (libomp reads it at start-up, so it has to be in the
// environment of the whole process) to tell a one-time start-up cost in the child from a child
// that is stuck with a team of one thread (ADR 0004).
declare(strict_types=1);

// What the environment held before anything of ours ran (nothing in this script sets it).
$blocktimeAtStart = getenv('KMP_BLOCKTIME') ?: null;
[$_, $lib, $model, $audio] = $argv;
$forkOnly = ($argv[4] ?? null) === 'fork-only';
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


if ($forkOnly) {
    $t = hrtime(true);
    $plain = $run();
    $plainMs = ms($t);
    check('plain_run_ok', $plain['ok'] === true);
}

if (! $forkOnly) {
// callbacks
$t = hrtime(true);
$plain = $run();
$plainMs = ms($t);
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

}

// fork: the child transcribes twice. The first run must give the parent's Transcript; the
// second tells a start-up cost (it is fast) from a permanent team of one (it is slow too).
$summary = fn (array $r, int $ms): array => [
    'ms' => $ms,
    'threads' => $r['diag']['threads'] ?? null,
    'decode_ms' => $r['diag']['decode_ms'] ?? null,
];
$forkProbe = function () use ($run, $plain, $summary): array {
    $file = tempnam(sys_get_temp_dir(), 'forkdiag');
    $pid = pcntl_fork();
    if ($pid === 0) {
        $runs = [];
        $same = true;
        for ($i = 0; $i < 2; $i++) {
            $t = hrtime(true);
            $c = $run();
            $runs[] = $summary($c, ms($t));
            $same = $same && $c['ok'] === true && json_encode($c['result']) === json_encode($plain['result']);
        }
        file_put_contents($file, json_encode(['same' => $same, 'runs' => $runs]));
        exit($same ? 0 : 3);
    }
    $t = hrtime(true);
    $status = 0;
    $done = false;
    while (ms($t) < 300_000) {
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
    $child = json_decode((string) file_get_contents($file), true) ?: [];
    unlink($file);

    return ['done' => $done, 'exit' => $done ? pcntl_wexitstatus($status) : 'hung, killed', 'waited_ms' => ms($t)] + $child;
};

$fork = $forkProbe();
check($forkOnly ? 'fork_probe' : 'forked_child_completes_with_the_parents_transcript',
    $fork['done'] && $fork['exit'] === 0,
    ['kmp_blocktime_at_start' => $blocktimeAtStart, 'kmp_blocktime_after' => getenv('KMP_BLOCKTIME') ?: null, 'parent' => $summary($plain, $plainMs), 'child' => $fork]);

$ffi->wsp_model_free($m);
echo "all OpenMP release checks passed\n";
