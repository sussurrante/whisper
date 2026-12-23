# laravel/ai: a nullable detected-language field on `TranscriptionResponse`

> **Draft for the maintainer to rewrite and post** (ADR 0001: for laravel/ai, issues and PRs are written by the maintainer; an agent never posts). Facts, references and a reproduction are below; the wording and whether to offer a PR are the maintainer's.

Status: **reported 2026-12-23 as [laravel/ai#1320](https://github.com/laravel/ai/issues/1320)** (written by the maintainer, not from this file) ([#15](https://github.com/sussurrante/whisper/issues/15) Q12 item 2 and Q15). Register row: [`docs/upstream.md`](../upstream.md), "laravel/ai's `TranscriptionResponse` has no field for the detected language". Post to: an issue on [laravel/ai](https://github.com/laravel/ai/issues), then a small PR only if welcomed.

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

Whisper detects the language when none is given, with a probability; the Laravel provider returns `WhisperTranscriptionResponse extends TranscriptionResponse` (`laravel/src/WhisperTranscriptionResponse.php`, class at line 20, constructor from line 22) which carries `?float $languageProbability` and the whole `Transcript`, and offers `$response->language` itself (it declared **`public readonly ?string $language`** until 2026-12-22; see below). Under failover the response may come from another provider and have no `language`; the documented pattern is `$response->language ?? null` (`laravel/README.md` lines 16 and 58, #15 Q15).

If laravel/ai adds a plain `public ?string $language` to the parent, our former redeclaration with `readonly` would have been a **fatal error at class load** (checked on PHP 8.5):

```php
<?php
class Parent2 { public function __construct(public ?string $language = null) {} }
final class Child2 extends Parent2 { public function __construct(public readonly ?string $language) {} }
echo "ok\n";
// PHP Fatal error:  Cannot redeclare non-readonly property Parent2::$language as readonly Child2::$language
```

**The order matters.** `laravel/composer.json` allows `laravel/ai ^1.3`, so the first laravel/ai 1.x release that adds a plain `public ?string $language` makes every install that resolves it fail when `WhisperTranscriptionResponse` is declared; we cannot ship our change in laravel/ai's release. Our subclass therefore has to stop redeclaring `language` as `readonly` **before** upstream ships the field.

> Internal note (not for the upstream text). **Done (2026-12-22, before the first release):** `WhisperTranscriptionResponse` no longer declares `language`; `$response->language` reads from the Transcript through `__get` while the parent has no field, and the value goes to the parent's constructor (or property) when it has one. It was tested against laravel/ai 1.3.0 and 1.7.0 and against stand-in parents with the field (a constructor argument, a readonly field, a plain property); see `laravel/tests/Unit/ResponseLanguageTest.php` and the register row. So upstream may add the field in any release without breaking the provider. The maintainer may also want to say in the upstream issue that the field is coming from a subclass today, so the shape is chosen knowing it.

A non-readonly redeclaration in the subclass is **not** a safe fallback. The agent checked the obvious version: a parent whose constructor takes `?string $language = null` and assigns `$this->language`, and a child that promotes `public ?string $language` and then calls `parent::__construct` without it. The child's promoted value is overwritten with `null` (`var_dump($c->language)` printed `NULL`), because promoted properties are assigned before the constructor body and the parent's body runs after.

## Proposed shape

- Property: `public ?string $language` (non-readonly, like its siblings), documented as an ISO-639-1 code, null when the provider did not detect or report one.
- Constructor: a trailing optional `?string $language = null`, so every existing `new TranscriptionResponse(...)` call, including laravel/ai's own and third-party gateways, keeps working.
- Gateways fill it only where their provider's response carries one; nothing else changes. The probability stays out: it is not something other providers have in a common form, and we keep it in the subclass.
- Fake responses (`Transcription::fake`) leave it null unless the test passes it.

Offer, only if welcomed: a small PR (the property, the constructor argument, one gateway test, the docs line), written and reviewed by the maintainer.

## What would let us remove the workaround

The register row's removal condition: `TranscriptionResponse` has a nullable `?string $language` in a release we require (our subclass already stopped redeclaring the property, so the order is satisfied). Then: the `__get`/`__isset`/`__set` accessors and the constructor reflection in `WhisperTranscriptionResponse` go and it passes the language to the parent; the `laravel/ai` floor in `laravel/composer.json` (now `^1.3`) rises to that release and the `lowest` and `lowest-13` legs of `.github/workflows/laravel.yml` with it; the `?? null` pattern in the README and #15 Q15 becomes `$response->language`.

## What the agent did not verify

- Whether laravel/ai's maintainers want the field, or would take it in a minor release.
- The layout of any provider's API response; not claimed.
