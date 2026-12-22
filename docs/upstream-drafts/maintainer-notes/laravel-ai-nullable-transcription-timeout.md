# TARGET
- Repo: laravel/ai (default branch `1.x`; issues enabled, discussions disabled)
- URL: https://github.com/laravel/ai/issues/new  (no issue template exists; free-form)
- Recommended route: a small PR to `1.x` is what Laravel's contribution guide asks for ("pull requests that address problems, not GitHub issues"). The change is 3 lines plus a test (verified, see below). Issue first is acceptable only if the PR is not opened.
- Title (issue): Transcription: let `timeout()` be nullable so a provider can tell "not set" from 30
- Title (PR, repo style `[1.x] ...`): [1.x] Let the transcription builder's timeout be unset
- Labels: none (reporters cannot set labels)
- Verified against: laravel/ai v1.7.0 (d9cee421b1097cc35b9697da8b69aae822d46799, the latest tag on 2026-12-22); 1.x head 624f611 has the same lines. PHP 8.5.13.
- POSTING CAVEAT: Laravel's contribution guide says PR descriptions must be written entirely by the contributor and AI-generated ones are closed; AI-generated issues are discouraged too. Treat the body below as facts to restate in your own words, not as text to paste.

# BODY

## Problem

`PendingTranscriptionGeneration` stores the timeout as `int $timeout = 30` (`src/PendingResponses/PendingTranscriptionGeneration.php` line 31; `timeout(int $seconds = 30)` at line 60). It always passes an int on (line 90 for `generate()`, line 124 for `queue()`), so a `TranscriptionProvider::transcribe(..., ?int $timeout = null, ...)` implementation receives `30` both when the caller never called `timeout()` and when they called `->timeout(30)`. It cannot tell "unset" from "30".

The rest of the stack already treats the timeout as optional:

- `TranscriptionProvider::transcribe()` takes `?int $timeout = null` (`src/Contracts/Providers/TranscriptionProvider.php` line 21).
- `GeneratesTranscriptions` takes `?int $timeout = null` (line 27) and applies the default itself with `$prompt->timeout ?? 30` before calling the gateway (line 46).
- `TranscriptionPrompt::$timeout` is `?int` (`src/Prompts/TranscriptionPrompt.php` line 19).
- The image builder is already nullable end to end: `PendingImageGeneration` has `?int $timeout = null` (line 33) and `timeout(?int $timeout)` (line 109).

Only the transcription builder (and `QueuedTranscriptionPrompt::$timeout`, `int $timeout = 30`, line 19) force an int.

This matters for a provider whose request time depends on the input rather than on a network round trip (for example inference that runs on the machine itself): a fixed 30 s default can be wrong for long recordings, and the provider needs to know whether the caller chose a limit or accepted the default.

## Proposed change

Make the builder's value nullable and keep every default where it is today:

- `PendingTranscriptionGeneration`: `protected ?int $timeout = null;` and `timeout(?int $seconds = 30)` (keeping the `30` default argument keeps a bare `->timeout()` call working).
- `QueuedTranscriptionPrompt`: `public readonly ?int $timeout = null`.

Nothing else changes: `GeneratesTranscriptions` still passes `$prompt->timeout ?? 30` to `TranscriptionGateway::generateTranscription(int $timeout = 30)`, so every bundled gateway behaves exactly as before. Only a `TranscriptionProvider::transcribe()` implementation (or a listener on `GeneratingTranscription`, which carries the `TranscriptionPrompt`) now sees `null` when the caller did not set a timeout.

I applied this to v1.7.0 locally: `vendor/bin/pest --exclude-group integration` gives 3518 passed, 24 skipped, and `tests/Feature/TranscriptionFakeTest.php` (which asserts `timeout === 60` and `=== 90`) still passes unchanged. A new test would assert `$prompt->timeout === null` when `timeout()` is not called, for both `generate()` and `queue()`.

Compatibility: widening `int` to `?int` on a public builder method and a constructor argument is source-compatible for callers. A subclass that overrides `timeout(int $seconds)` would be incompatible (a narrower parameter type); I don't know of any.

Alternative (not preferred): keep the builder as is and make `$timeout` nullable on `TranscriptionGateway`. That is a breaking interface change for every gateway, which this proposal avoids.

Happy to send the PR if that is welcome.
