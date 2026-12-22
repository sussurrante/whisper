# TARGET
- Repo: laravel/ai (default branch `1.x`; issues enabled, discussions disabled)
- URL: https://github.com/laravel/ai/issues/new  (no issue template exists; free-form)
- Recommended route: issue first. Unlike the timeout change this adds public API (a response field and gateway mapping) and one design question (a single string vs. several languages), so ask before writing the PR. Then a PR to `1.x` (minor, backward compatible).
- Title (issue): `TranscriptionResponse` has no field for the detected language
- Labels: none (reporters cannot set labels)
- Verified against: laravel/ai v1.7.0 (d9cee421b1097cc35b9697da8b69aae822d46799, latest tag on 2026-12-22); 1.x head 624f611 has the same `TranscriptionResponse`. PHP 8.5.13.
- POSTING CAVEAT: Laravel's contribution guide discourages AI-generated issues and PR descriptions. Restate this in your own words.

# BODY

## Problem

`->language('it')` tells the provider what language the audio is in (`PendingTranscriptionGeneration::language()`, ISO-639-1). When the caller leaves it out and the provider detects the language, the SDK has nowhere to put the answer: `TranscriptionResponse` (`src/Responses/TranscriptionResponse.php`) has `text`, `segments`, `usage`, `meta` (public, non-readonly, lines 14 to 21), a four-argument constructor and `__toString()`, plus `raw` from `HasRawResponse`. No language.

Some providers do report it:

- ElevenLabs' speech-to-text response has `language_code` and `language_probability` (https://elevenlabs.io/docs/api-reference/speech-to-text/convert).
- OpenAI's `verbose_json` transcription response has `language` (OpenAPI schema `CreateTranscriptionResponseVerboseJson`), and `gpt-transcribe` returns a `languages` array.
- Groq's gateway already requests `verbose_json` by default (`src/Gateway/Groq/GroqGateway.php` line 125); the OpenAI gateway requests `json` (`src/Gateway/OpenAi/OpenAiGateway.php` line 256).

In the SDK, the bundled gateways use the language only on the request side (a search of `src/Gateway` finds `language` as a request parameter, e.g. ElevenLabs `language_code` at `ElevenLabsGateway.php` line 88). I did not check which providers' responses carry it beyond the three above.

## Proposal

A nullable `public ?string $language = null` on `TranscriptionResponse`, plus a trailing optional constructor argument `?string $language = null` so existing `new TranscriptionResponse(...)` calls (the bundled gateways and third-party ones) keep working. Null means the provider did not report one. Gateways fill it only where their API returns it. `Transcription::fake()` leaves it null unless the test sets it.

Open design questions for you:

- Format: providers differ (ElevenLabs documents both `en` and `eng`-style codes on the same page), so the docblock should say "as reported by the provider" rather than promise ISO-639-1 unless the gateways normalize.
- One string vs. a list: `gpt-transcribe` reports several detected languages. A single nullable string is the smaller change; a collection would cover more.

## Compatibility note for custom providers

A provider package that subclasses `TranscriptionResponse` to add its own data may already declare `language`. If it declares `public readonly ?string $language`, adding a plain `public ?string $language` to the parent is a fatal error when the subclass loads (PHP 8.5.13):

```php
class P { public function __construct(public ?string $language = null) {} }
final class C extends P { public function __construct(public readonly ?string $language) {} }
// PHP Fatal error:  Cannot redeclare non-readonly property P::$language as readonly C::$language
```

Redeclaring it non-readonly in the subclass is not a safe fallback either: if the parent's constructor assigns `$this->language` and the child calls `parent::__construct(...)` without it, the parent overwrites the child's promoted value with `null`. So the field should be announced in release notes, and that is the only compatibility risk I see; the parent-side change itself is additive.

## Prior art

I found nothing about a language field on `TranscriptionResponse` among open or closed issues and PRs (searches for "transcription", "language", "detected language", "TranscriptionResponse"). Related but different: #178 (segment granularity differs between providers), #954 (the ElevenLabs request-side `language_code`), #1025 (reports transcribed audio duration on the response).

Happy to send the PR if the field is welcome.
