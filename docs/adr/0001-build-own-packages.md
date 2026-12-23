---
status: accepted; amended for Go and the Laravel Rust and Go providers (2026-12-23, ticket 58, ADR 0012)
---

# Build our own language packages instead of building on whisper.php, whisper-rs or bucky

Every language already has a local whisper.cpp binding, but none meets the bar this project exists for: the package installs with no separate service, no native build and no php.ini edit. So we build our own PHP SDK, Laravel PHP provider and Rust crate (with its own sys layer), and later a Go module, all over one pinned native artefact and held to our specification. whisper.php (PHP) is stale (whisper.cpp 1.7.2), needs `ffi.enable` beyond the CLI, and loads all PCM into memory. whisper-rs (Rust) builds from source with cmake/bindgen, which defeats a zero-toolchain install, and its maintainer refuses any GenAI-assisted contribution, which we can't honestly offer as a heavily AI-assisted solo maintainer. bucky (Go) is close to what we want but tied to another product's release train and to no shared specification, so Go is deferred, not delegated, and the README points to bucky meanwhile. *(Amended, ticket 58: Go is no longer deferred; see below.)*

## Consequences

- "Upstream first" now means **report upstream first, contribute where the upstream's policy honestly allows it**:
  - laravel/ai: small PRs you've reviewed yourself, descriptions written by you.
  - whisper.cpp: rejects predominantly AI-generated PRs. An issue first, and a PR only for small patches you wrote yourself. Otherwise the workaround lives in our pinned C shim and links the upstream issue.
  - whisper-rs: not an upstream for us.
- Every workaround is recorded in the decision log.
- Reshape triggers (reopen this decision):
  - laravel/ai ships a first-party local Whisper provider;
  - the architecture spike shows the "no php.ini change, no native build" bar can't be met on stock Linux/macOS.

## Amendment (2026-12-23, ticket 58): Go is built, and so are the Rust and Go Laravel providers

[ADR 0012](0012-rust-go-and-laravel-rust-go-providers.md) decides to build the Go module, and the Laravel Rust and Laravel Go providers. So the reasoning above stands for the PHP SDK, the Laravel PHP provider and the Rust crate, and changes for Go:

- Go is **not deferred**: it follows the Rust crate, and is held to the same specification. The README no longer points Go users to bucky. Bucky is not an upstream for us.
- "Upstream first" now covers the Laravel Rust and Laravel Go frameworks too: report first, drafts in `docs/upstream-drafts/`, the maintainer posts them.
