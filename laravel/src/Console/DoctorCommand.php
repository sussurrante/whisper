<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Console;

use Illuminate\Console\Command;
use Sussurrante\Whisper\Laravel\Doctor\Doctor;
use Sussurrante\Whisper\Laravel\Doctor\HostFacts;
use Sussurrante\Whisper\Laravel\Doctor\Status;

final class DoctorCommand extends Command
{
    protected $signature = 'whisper:doctor {--json : Print the checks as JSON} {--no-probe : Skip the one-second test transcription} {--queue= : Count only the Horizon supervisors that serve this queue}';

    protected $description = 'Check that Whisper can run here and is sized for the queue (exit 1 on a failure)';

    public function handle(HostFacts $host): int
    {
        $checks = Doctor::evaluate($host->gather(! $this->option('no-probe'), $this->option('queue') ?: null));
        $overall = Doctor::overall($checks);

        if ($this->option('json')) {
            $this->line((string) json_encode([
                'status' => $overall->value,
                'checks' => array_map(fn($c) => ['name' => $c->name, 'status' => $c->status->json(), 'message' => $c->message], $checks),
            ], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR));

            return $overall === Status::Fail ? self::FAILURE : self::SUCCESS;
        }
        foreach ($checks as $check) {
            $label = match ($check->status) {
                Status::Ok => '<info>ok  </info>',
                Status::Info => 'info',
                Status::Warn => '<comment>warn</comment>',
                Status::Fail => '<error>fail</error>',
            };
            $this->line(sprintf('%s  %-13s %s', $label, $check->name, $check->message));
        }
        $this->newLine();
        $this->line("Result: {$overall->value}");

        return $overall === Status::Fail ? self::FAILURE : self::SUCCESS;
    }
}
