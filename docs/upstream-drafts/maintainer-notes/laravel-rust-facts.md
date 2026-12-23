# laravel/rust-framework: fact sheet for the maintainer (four reports)

Not a report. Source material for four issues on [laravel/rust-framework](https://github.com/laravel/rust-framework/issues), prepared 2026-12-23 by an agent for [#68](https://github.com/sussurrante/whisper/issues/68). Nothing here was posted or is meant to be pasted: write each report yourself, in your own words (ADR 0001, ADR 0011, hard rule 5; Laravel discourages AI-generated issue text, and the repo's `CONTRIBUTING.md` does not mention it either way, so the safe reading is the strict one).

## The repository (checked 2026-12-23)

- Default branch `0.x` (at `ecb1d3f` on 2026-12-23, 55 commits past `v0.5.0`). Issues enabled, discussions disabled, no issue template (`.github` holds only `workflows`). `gh api releases/latest` answers 404 (no release object); the tags are `v0.5.0` (`f4b1062234b5b20f3d4de43939b1aad4339fc5a7`), `v0.4.0`, ...; the latest crate is `laravel-rust` 0.5.0.
- `CONTRIBUTING.md`: **no outside pull requests**; every change starts as an issue (labelled `bug` or `enhancement`, then `approved` by the Laravel team, then an agent opens the PR). So none of the four drafts offers a PR. A bug report wants steps to reproduce (ideally a small example), expected, actual with the full error output, and the `laravel-rust` and Rust versions. A feature request should start with the problem and an example from your application.
- Contributors' issues there read as problem, example, "what we do now" (see #1449, #1338); the drafts follow that.

## Order

1. **Trait** (`laravel-rust-transcription-provider-trait.md`): the root gap; the others matter more once it is answered.
2. **Connection-error failover** (`laravel-rust-connection-error-failover.md`): a plain bug with a 40-line repro; probably the easiest for them to confirm.
3. **Timeout** (`laravel-rust-transcription-timeout.md`): see the correction below before posting.
4. **Language** (`laravel-rust-transcription-response-language.md`): last; link laravel/ai#1320 and the Go twin.

## TARGET blocks

| Report | Title (suggestion) | Route | Verified against |
|---|---|---|---|
| Trait | A package can't add a transcription provider: `TranscriptionProvider` is crate-private and `extend` only takes a `TextProvider`. | issue, feature request | laravel-rust 0.5.0 `f4b1062`; compile-fail crate and `register.rs` reproduced 2026-12-23 |
| Failover | AI failover doesn't move on when a transcription provider times out or refuses the connection: `is_failoverable` never matches the wrapped `ConnectionError`. | issue, bug | 0.5.0 `f4b1062`; both tests reproduced 2026-12-23 |
| Timeout | `ai::transcribe(..).timeout(120.seconds())` can't raise the limit above 30 s for an OpenAI-compatible provider: the value goes to `total_timeout` and each attempt still gets the client's 30 s. | issue, bug (plus two smaller asks) | 0.5.0 `f4b1062`; the four-case matrix reproduced 2026-12-23 |
| Language | `TranscriptionResponse` has no field for the language, and the OpenAI-compatible parser drops the `language` the server returns. | issue, feature request | 0.5.0 `f4b1062`; reproduced 2026-12-23 |

Every report: say `laravel-rust` 0.5.0 and Rust 1.100.1 (the CONTRIBUTING asks for both). The `0.x` branch moved 55 commits after the tag; the lines each report cites were only spot-read there (trait still `pub(crate)`, `extend` still `P: TextProvider`, `is_failoverable` unchanged, the 30 s constant unchanged). If you want to claim anything about `0.x`, re-run the repros against it first.

## Correction to our own findings: the timeout

The #64 findings (F5) and the register row said a recording longer than 30 s fails on the loopback route "unless every call sets `.timeout(..)`". **That is wrong, and was found while drafting.** The OpenAI-compatible transcription call is `client::post(..)...total_timeout(request.timeout).await?` (`providers/openai_compatible.rs:325-330`). `total_timeout` is the budget for the request and its retries; each attempt waits for `min(its own timeout, time left)`, and its own timeout is the client's 30 s default (`laravel-rust-client` `service.rs:77`, `pending.rs:442-482`). Run against 0.5.0 with a stand-in server (the repro in the draft):

| Server takes | `.timeout(..)` | Result |
|---|---|---|
| 6 s | 2 s | timed out after 2.0 s |
| 33 s | none | timed out after 30.0 s |
| 33 s | 120 s | timed out after 30.0 s |
| 33 s | 0 (no limit) | timed out after 30.0 s |

So on the loopback route there is no per-call way to wait longer than 30 s; only a shorter wait works. I corrected the register row and a note in the findings. **Consequences for #66** (not edited, another ticket): the Laravel Rust provider's docs must not say `.timeout(..)` fixes long recordings on the loopback route; the per-call helper (which owns its timeout) is the route for long audio, which weighs on the loopback-versus-helper decision. Not checked: whether an application can raise the default client's 30 s for this provider (it uses the default client through `client::post`); the drafts say so.

## Prior art (searched 2026-12-23, repeat before posting)

`gh search issues --repo laravel/rust-framework` for "transcription", "transcribe", "failover timeout", "ConnectionError", "custom provider", "TranscriptionProvider", "timeout default", "attachment base64", "language", plus a read of the latest 100 issues and PRs by title. Relevant hits only: #1338 and PR #1390 (let apps ask which kinds of AI a provider supports; introspection of built-ins, closed), #799 (a proposal for a separate laravel-ai-rs port, closed), #1449 (the HTTP middleware's default timeout, a different thing), #1352 (agent-loop failover, a different problem). Nothing on any of the four gaps.

## What was run, what was only read

- Run 2026-12-23 against `laravel-rust =0.5.0`, rustc 1.100.1 (and the 15 prototype tests pass): the compile-fail crate (trait), `register.rs`, the two failover tests, the timeout matrix, the language test.
- Read only: that nothing cancels a provider; the Gemini and ElevenLabs paths; the `0.x` spot-reads; `docs.rs` and laravel.com pages (the crate source supersedes them).
- Source files are in the crates.io tarballs `laravel-rust-ai-0.5.0` (`src/ai/...`) and `laravel-rust-client-0.5.0`; `cargo vendor` or `~/.cargo/registry/src` has them after any build.

## What I would not claim

- That any of this is a "bug" in the framework's eyes: the trait being private may be deliberate for now; the failover looks like an oversight (the code names `ConnectionError`) but they decide.
- Anything about other providers (OpenAI, Gemini, ElevenLabs) beyond "they share the HTTP client", which is inference.
