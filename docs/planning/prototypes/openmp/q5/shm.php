<?php
$o = FFI::cdef('int other_sum(int);', $argv[1]); $o->other_sum(1000);
echo "env: ", json_encode(array_filter(getenv(), fn($k) => str_contains($k, 'KMP'), ARRAY_FILTER_USE_KEY)), "\n";
echo "shm: ", json_encode(glob('/dev/shm/*')), " tmp: ", json_encode(glob('/tmp/__KMP*')), "\n";
