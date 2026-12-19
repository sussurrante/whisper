# Build our own language packages instead of building on whisper.php, whisper-rs or bucky

Every language already has a local whisper.cpp binding, but none meets the bar this project exists for: the package installs with no separate service, no native build and no php.ini edit. So we build our own PHP SDK, Laravel provider and Rust crate (with its own sys layer), and later a Go module, all over one pinned native artefact and held to our specification. whisper.php (PHP) is stale (whisper.cpp 1.7.2), needs `ffi.enable` beyond the CLI, and loads all PCM into memory. whisper-rs (Rust) builds from source with cmake/bindgen, which defeats a zero-toolchain install, and its maintainer refuses any GenAI-assisted contribution, which we can't honestly offer as a heavily AI-assisted solo maintainer. bucky (Go) is close to what we want but tied to another product's release train and to no shared specification, so Go is deferred, not delegated, and the README points to bucky meanwhile.

## Consequences

- "Upstream first" now means **report upstream first, contribute where the upstream's policy honestly allows it**:
  - laravel/ai: small PRs you've reviewed yourself, descriptions written by you.
  - whisper.cpp: rejects predominantly AI-generated PRs. An issue first, and a PR only for small patches you wrote yourself. Otherwise the workaround lives in our pinned C shim and links the upstream issue.
  - whisper-rs: not an upstream for us.
- Every workaround is recorded in the decision log.
- Reshape triggers (reopen this decision):
  - laravel/ai ships a first-party local Whisper provider;
  - the architecture spike shows the "no php.ini change, no native build" bar can't be met on stock Linux/macOS.
