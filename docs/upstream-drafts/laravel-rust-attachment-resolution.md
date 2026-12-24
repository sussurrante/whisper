# laravel-rust: a package cannot resolve an `Attachment` the way the built-in providers do

> **Draft for the maintainer to rewrite and post** (ADR 0001, ADR 0011, hard rule 5: Laravel's repositories get reports written by the maintainer; an agent never posts). Facts and references are below; the wording is the maintainer's. Nothing here has been posted.

Status: **not posted.** Register row: [`docs/upstream.md`](../upstream.md), "`laravel-rust` 0.5.0's `Attachment::resolve` and `raw_bytes`". Post to: an issue on [laravel/rust-framework](https://github.com/laravel/rust-framework/issues) (no outside pull requests). It is minor next to the missing provider trait ([`laravel-rust-transcription-provider-trait.md`](laravel-rust-transcription-provider-trait.md)): it matters to a package that runs a provider outside the framework's loop, as the Laravel Rust provider's per-call helper does ([#66](https://github.com/sussurrante/whisper/issues/66)), or to one that implements the trait once it is public.

## Title (suggestion)

`ai::Attachment`: `resolve()` and `raw_bytes()` are `pub(crate)`, so a package cannot read the bytes of a `Path`, `Storage` or `Upload` attachment.

## What is true (laravel-rust 0.5.0)

Versions: laravel-rust **0.5.0** (crates.io, 2026-12-22; source commit `f4b1062234b5b20f3d4de43939b1aad4339fc5a7`), read in `laravel-rust-ai-0.5.0/src/ai/message.rs`.

- `Attachment::resolve(&mut self)` (turns a `Path`, `Storage` or `Upload` source into base64 bytes) and `Attachment::raw_bytes(&self)` (decodes a resolved `Base64` source) are `pub(crate)` (`message.rs` lines 366 and 395).
- `AttachmentSource` and the `source` field are public, so a package can match the variants itself, which the Laravel Rust provider does (`laravel-rust/src/audio.rs`): decode `Base64`, join a `Path` to `config().app.base_path`, read a `Storage` file through `storage::disk(..)`, use an `Upload`'s `path()`. It then has its own copy of the framework's resolution rules, and a variant or a rule added later is missed silently (the match has a catch-all arm).
- No public function fetches a `Url` source; a package that wants the bytes of one must bring its own HTTP fetch and its own guard against private addresses. The provider refuses a URL instead.

## What would help (the maintainer's call)

Make `resolve` and `raw_bytes` public, or give the provider trait (when it is public) a request type that arrives already resolved.

## What we do meanwhile ([#66](https://github.com/sussurrante/whisper/issues/66))

`laravel-rust/src/audio.rs` matches `AttachmentSource` itself and refuses a remote URL with `invalid_options`; remove it when the two methods are public.

## Not verified

Nothing here was run against a newer release or the `0.x` branch; the lines were read in 0.5.0, and the behaviour of the matching code is covered by the provider's own tests. Prior art was not searched: repeat before posting.
