# laravel/ai: a nullable detected-language field on `TranscriptionResponse`

> **Draft for the maintainer to rewrite and post** (ADR 0001: for laravel/ai, issues and PRs are written by the maintainer; an agent never posts). Facts, references and a reproduction are below; the wording and whether to offer a PR are the maintainer's.

Status: **not yet reported** ([#15](https://github.com/sussurrante/whisper/issues/15) Q12 item 2 and Q15). Register row: [`docs/upstream.md`](../upstream.md), "laravel/ai's `TranscriptionResponse` has no field for the detected language". Post to: an issue on [laravel/ai](https://github.com/laravel/ai/issues), then a small PR only if welcomed.

## Title (suggestion)

`TranscriptionResponse` has no field for the language that was detected.

## Summary

`->language('it')` tells a provider what the audio is in; when it is left out, a provider that detects the language has nowhere to put the answer, and a caller that failed over across providers cannot read it in one way. Add a nullable `?string $language` to `TranscriptionResponse` (null: unknown, or the provider did not detect), filled by gateways whose provider reports it.

## What is true (laravel/ai v1.7.0, latest on 2026-12-22, and v1.3.0, our floor)

- `src/Responses/TranscriptionResponse.php` has four public, non-readonly properties (`text`, `segments`, `usage`, `meta`), a four-argument constructor, `__toString()` (and `HasRawResponse` in 1.7.0, which defines `withRawResponse` and `__serialize`). No language, no `__get`, no `__isset` (so reading an absent property on a response of another class gives a warning, which is why our docs say `$response->language ?? null`).
- The request side takes a language: `PendingTranscriptionGeneration::language()` ("Specify the language (ISO-639-1) of the audio being transcribed", line 38) and the gateways' `?string $language` parameter.
- The gateways that build a `TranscriptionResponse` (OpenAI, OpenAI-compatible, Groq, Mistral, ElevenLabs, Gemini, OpenRouter, the fake gateway) use the language only on the request; a search of `src/Gateway` for `['language']`, `language_code` and `detected` finds request-side uses only. (This says what the SDK maps, not what the providers' APIs return: the agent did not check any provider's API and does not claim any of them reports a language.)
- Prior art: nothing on `TranscriptionResponse` and language among laravel/ai's issues or PRs on 2026-12-22 (`gh search issues` on "transcription language", "TranscriptionResponse language"). [#178](https://github.com/laravel/ai/issues/178) is about segment granularity between providers, a different topic.

## Why it matters to us, and the collision to warn about

Whisper detects the language when none is given, with a probability; the Laravel provider returns `WhisperTranscriptionResponse extends TranscriptionResponse` (`laravel/src/WhisperTranscriptionResponse.php`, class at line 20, constructor from line 22) which declares **`public readonly ?string $language`** and `?float $languageProbability`, and carries the whole `Transcript`. Under failover the response may come from another provider and have no `language`; the documented pattern is `$response->language ?? null` (`laravel/README.md` lines 16 and 58, #15 Q15).

If laravel/ai adds a plain `public ?string $language` to the parent, our redeclaration with `readonly` is a **fatal error at class load** (checked on PHP 8.5):

```php
<?php
class Parent2 { public function __construct(public ?string $language = null) {} }
final class Child2 extends Parent2 { public function __construct(public readonly ?string $language) {} }
echo "ok\n";
// PHP Fatal error:  Cannot redeclare non-readonly property Parent2::$language as readonly Child2::$language
```

So whichever shape upstream picks, our subclass must change in the same release: drop its own `$language` and pass the value to the parent constructor (a trailing optional parameter `?string $language = null` keeps a subclass that calls `parent::__construct` with four arguments working; checked). The agent also checked that a subclass which redeclares it non-readonly with a different default is accepted by PHP, but that would not be the clean outcome.

## Proposed shape

- Property: `public ?string $language` (non-readonly, like its siblings), documented as an ISO-639-1 code, null when the provider did not detect or report one.
- Constructor: a trailing optional `?string $language = null`, so every existing `new TranscriptionResponse(...)` call, including laravel/ai's own and third-party gateways, keeps working.
- Gateways fill it only where their provider's response carries one; nothing else changes. The probability stays out: it is not something other providers have in a common form, and we keep it in the subclass.
- Fake responses (`Transcription::fake`) leave it null unless the test passes it.

Offer, only if welcomed: a small PR (the property, the constructor argument, one gateway test, the docs line), written and reviewed by the maintainer.

## What would let us remove the workaround

The register row's removal condition: `TranscriptionResponse` has a nullable `?string $language` in a release we require. Then in one change: `WhisperTranscriptionResponse` stops declaring `language` and passes it to the parent; the `laravel/ai` floor in `laravel/composer.json` (now `^1.3`) rises to that release and the lowest leg of `.github/workflows/laravel.yml` with it; the `?? null` pattern in the README and #15 Q15 becomes `$response->language`.

## What the agent did not verify

- Whether laravel/ai's maintainers want the field, or would take it in a minor release.
- The layout of any provider's API response; not claimed.
