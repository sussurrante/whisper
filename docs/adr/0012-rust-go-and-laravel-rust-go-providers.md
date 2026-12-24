---
status: accepted (2026-12-23, ticket 58)
---

# Build the Rust and Go language packages and the Laravel Rust and Go providers, each provider a separate package

Laravel Rust and Laravel Go 0.5.0 (2026-12-22) ship an AI SDK inside their frameworks (Rust: crate `laravel-rust`, Cargo feature `ai`, `rust-version` 1.99, edition 2024; Go: `go.laravel.com/ai`, `go` 1.27), with transcription. That is the same opening the Laravel PHP provider fills for `laravel/ai`, so we build the Rust language package, then the Go language package, then the Laravel Rust provider and the Laravel Go provider, held to the same specification. Go is no longer deferred ([ADR 0001](0001-build-own-packages.md), amended). The work starts in parallel with the v1 release and never blocks it: the spec freeze rule stands, and a defect the new packages find in the specification is amended there (before the first v1 tag as 1.0, after it as 1.x).

Each provider is a **separate package**: its own crate or module in its own directory, a read-only split like the Laravel PHP provider, depending on the language package and on the framework. The language packages stay framework-agnostic. The providers are versioned on their own, `0.x`, until the framework reaches 1.0 or documents its extension point. Their floors follow the framework (Rust 1.99 and edition 2024; Go 1.27), they are tested in CI on the lowest and the latest supported framework release, and a framework version is **Supported** only if CI ran it. Error mapping follows [ADR 0009](0009-laravel-provider-timeout-and-failover-semantics.md): each error category becomes the framework error that says whether failover applies, and the timeout and abort reach the provider as far as the framework lets them.

Two framework limits are already known and recorded in the [upstream gap register](../upstream.md):

- **Registration by name.** The spikes confirmed it against the source. **Rust** ([#64](https://github.com/sussurrante/whisper/issues/64), `laravel-rust` 0.5.0): not possible natively; the transcription provider trait is `pub(crate)`, `app.ai().extend(..)` and `ai::custom_provider(..)` take only a `TextProvider`, and a custom driver is refused for transcription ([findings](../planning/research/laravel-rust-transcription-extension-point.md)); the provider ships a per-call helper (chosen by the maintainer on 2026-12-23, [#66](https://github.com/sussurrante/whisper/issues/66); a loopback `OpenAiCompatible` entry in front of a local server would register by name, and was not built). **Go** ([#65](https://github.com/sussurrante/whisper/issues/65), `go.laravel.com` v0.5.0): possible. `Options.AIProviders` and `Registrar.AIProvider` take only an `ai.TextProvider`, but a provider type that also implements it (error-returning stubs) is registered by name from a package, and `AI_TRANSCRIPTION_PROVIDER` then selects it; a transcription-only type cannot be registered from a package, and `ai.CustomService` stays as the per-call option ([findings](../planning/research/laravel-go-extension-point.md)). Where a framework cannot register by name, a report is drafted for the maintainer to post.
- **No language in the transcription response.** The framework's transcription response has no language field (confirmed for Rust by #64 and for Go by #65), so the language and the detected language (and the probability) are lost in the providers, as in the Laravel PHP provider ([#1320](https://github.com/laravel/ai/issues/1320)). A user who needs them uses the language package.

## Considered options

- **A Cargo feature of the Rust crate, and a sub-package of the Go module:** one package to install, and one place to document. But the language package would inherit the framework's floor (Rust 1.99 against MSRV 1.89; Go 1.27 against 1.26) and a pre-1.0 dependency, and a framework break would force a release of the language package, whose version is tied to the specification. Rejected.
- **Separate packages, versioned with the language package:** the providers would carry the language package's 1.0 promise over a framework that has none. Rejected for independent `0.x` versions.
- **Only the language packages, and tell framework users to call them directly:** nothing to maintain, but Whisper could not be named in a failover list, which is what the provider is for. Rejected.
- **Wait for the frameworks to document their extension points:** no work wasted if they change, but nothing learned. The spikes cost little and record what is missing. Rejected.
- **Go language package last, after the providers, or not at all:** leaves the Go providers without a base. Rejected; the order is Rust, Go, then the providers.

## Consequences

- Four new packages, all *planned* in the [support matrix](../support-matrix.md) until built. The Laravel Rust and Laravel Go providers are the maintainer's to release; no agent tags or publishes (hard rule 6), and nothing is posted to the Laravel repositories (hard rule 5).
- The providers can break whenever the framework does. The two-sided CI (lowest and latest) catches it and the `0.x` version says so; the cost is a maintenance load that follows a pre-1.0 framework.
- A framework version between the lowest and the latest that CI does not run is unverified.
- The glossary's **Laravel provider** is general (Laravel PHP, Rust and Go provider); the PHP one keeps its name in ADR 0009 and the docs written before this record.
- Reshape triggers (reopen this decision):
  - a framework ships a first-party local Whisper provider;
  - a framework documents a transcription extension point that makes a provider part of a language package safe;
  - the spikes find that a provider cannot be built without patching the framework.
