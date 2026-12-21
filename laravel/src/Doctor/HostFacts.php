<?php

declare(strict_types=1);

namespace Sussurrante\Whisper\Laravel\Doctor;

/** Where `whisper:doctor` gets its Facts; the container binds the real one, a test binds its own. */
interface HostFacts
{
    /**
     * @param  bool  $probe  run the one-second test transcription (needs the core and the model)
     * @param  ?string  $queue  count only the Horizon supervisors that serve this queue
     */
    public function gather(bool $probe, ?string $queue): Facts;
}
