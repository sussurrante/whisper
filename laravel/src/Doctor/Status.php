<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Doctor;

enum Status: string
{
    case Ok = 'ok';
    case Info = 'info';
    case Warn = 'warn';
    case Fail = 'fail';

    /** `--json` has three values per check (#15 Q17): information counts as ok. */
    public function json(): string
    {
        return $this === self::Info ? 'ok' : $this->value;
    }
}
