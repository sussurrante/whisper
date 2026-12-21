<?php

declare(strict_types=1);

/*
 * Process-wide settings of the Whisper provider (laravel/ai driver `whisper`). Every value can be
 * set from the environment. Per-provider settings (`models.transcription.default`, `threads`,
 * `timeout`) go in a `config/ai.php` entry with `'driver' => 'whisper'`; none is required.
 */
return [
    // 'auto' (FFI when usable, else the process adapter), 'ffi' or 'process'.
    'adapter' => env('WHISPER_ADAPTER', 'auto'),

    // Where models and the Native core live. null = storage_path('whisper').
    'cache_root' => env('WHISPER_CACHE_ROOT'),

    // A pre-built Native core directory (checked against the pin like an install). null = the cache root.
    'core_dir' => env('WHISPER_CORE_DIR'),

    // The external decoder: null = auto-detect ffmpeg, false = never use it, a string = its path.
    'ffmpeg' => env('WHISPER_FFMPEG'),

    // Default thread count (null = the Native core's choice) and default Timeout in seconds
    // (null = none: the queue job's own timeout is the guard).
    'threads' => env('WHISPER_THREADS'),
    'timeout' => env('WHISPER_TIMEOUT'),

    // The default Model id (or a path containing "/"). null = the registry default.
    'model' => env('WHISPER_MODEL'),

    // Load `model` when a queue worker or an Octane worker starts. Never under FPM.
    'preload' => env('WHISPER_PRELOAD', false),

    // The log channel for warnings, failovers and swaps. null = the default channel.
    'log_channel' => env('WHISPER_LOG_CHANNEL'),

    // Connection settings kept here so they survive `config:cache`.
    'mirror' => env('WHISPER_MIRROR'),
    'hf_endpoint' => env('HF_ENDPOINT'),
    'hf_token' => env('HF_TOKEN'),
    'offline' => env('HF_HUB_OFFLINE'),
];
