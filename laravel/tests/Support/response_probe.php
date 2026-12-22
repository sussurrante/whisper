<?php

declare(strict_types=1);

// Prints what WhisperTranscriptionResponse says about the detected language, as JSON, against the
// installed laravel/ai (mode `installed`) or against a stand-in parent that already has a
// `language` field (modes in parent_with_language.php). A separate process, because the parent
// class can only be chosen before the autoloader loads it.
//
//   php response_probe.php <installed|ctor|ctor-readonly|prop>

$GLOBALS['parent_mode'] = $argv[1] ?? 'installed';

if ($GLOBALS['parent_mode'] !== 'installed') {
    require __DIR__ . '/../../vendor/autoload.php';
    // Composer's autoloader is registered but the parent is declared first, so it is never loaded from vendor.
    require __DIR__ . '/parent_with_language.php';
} else {
    require __DIR__ . '/../../vendor/autoload.php';
}

use Sussurrante\Whisper\Laravel\WhisperTranscriptionResponse;

$r = WhisperTranscriptionResponse::fake('ciao', 'it', 0.9);
$none = WhisperTranscriptionResponse::fake('x', null);
$copy = unserialize(serialize($r));

echo json_encode([
    'language' => $r->language,
    'isset' => isset($r->language),
    'coalesce' => $r->language ?? 'unset',
    'null_language' => $none->language,
    'null_isset' => isset($none->language),
    'probability' => $r->languageProbability,
    'transcript_language' => $r->transcript->language,
    'text' => (string) $r,
    'json_language' => json_decode(json_encode($r), true)['language'] ?? 'absent',
    'roundtrip_language' => $copy->language,
    'parent_declares_language' => property_exists(get_parent_class($r), 'language'),
], JSON_THROW_ON_ERROR), "\n";
