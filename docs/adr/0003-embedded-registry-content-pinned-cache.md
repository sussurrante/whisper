---
status: accepted (2026-12-19, ticket 14)
---

# The model registry ships inside each package, and the model cache is content-pinned and shared across languages

PHP, Rust and (later) Go packages download models into one shared model cache, so its layout and locking are part of the specification, not a per-language detail. The model registry is a JSON file in the specification, embedded in every language package release and never fetched at runtime, because checksums pinned inside the package are the only integrity check a package manager lets us enforce (ticket 05). Each model sits at `<root>/models/<id>/<sha256>.bin` and gets that name only after its SHA-256 verifies. So a file's presence means it was verified, a registry change to an ID's file is a plain cache miss, and loading checks only the size instead of re-hashing gigabytes on every per-job process.

## Considered options

- **By-ID file names (`ggml-base.bin`) plus a sidecar manifest:** readable and matching upstream, but "is this the right, verified file?" needs the manifest or a re-hash.
- **HF-style content-addressed blobs with refs and symlinks:** dedup we don't need, and symlinks we'd rather not depend on (Windows later).
- **Fetching or refreshing the registry at runtime:** it would move the trust anchor out of the package.

## Consequences

- The cache is treated as re-downloadable and defaults to `~/.cache/sussurrante-whisper` on both Linux and macOS (as HF does), behind config and env overrides. Because transcription never downloads, a purged cache makes a worker fail with an error naming the download command.
- Every language must take the same lock, an exclusive `flock(2)` per model, and stage downloads as a `.part` next to the final file.
- Stale files are never deleted automatically; a prune operation does it.
- Amended in ticket 31: `family` is `whisper` for transcription entries and `silero` for VAD entries (ticket 14 listed `whisper` only), and `multilingual` is absent for VAD entries. The registry ships the two Silero VAD models from `ggml-org/whisper-vad` alongside the Whisper models.
- Amended in ticket 43 (the PHP SDK); Rust and Go MUST follow these:
  - **Narrows #14:** `download` of a model already present does nothing, offline or not. #14's "`HF_HUB_OFFLINE=1` makes the download fail fast" now applies only to a download that needs the network (`offline`).
  - **Beyond #14, `verify` deletes a file that fails.** #14 only said verify re-hashes. A file at its final name is supposed to have been verified, and `download` and loading trust the name plus the size, so a corrupt file left there would keep looking verified. The cache is re-downloadable, so removing it is safe. It takes the per-model lock, so it waits for a download in progress.
  - **Beyond #14, the scope of `prune`.** It removes the stale entries (a hash or ID the registry no longer lists, or a current name of the wrong size) and the lock files of stale hashes, and the model directories that end up empty. It never touches a current file, a current `.part`, a symlink, or anything outside `models/<dir>/<64 hex>.{bin,bin.part,lock}`: both default roots also hold the flat `models/ggml-*.bin` of the build tooling's fetch cache, which is not a cache entry.
  - An interrupted transfer fails with `download_failed` and keeps its `.part` for the next call (no automatic retry). A body longer than the registry's size discards the `.part`. A transfer that falls below a throughput floor is cut off like an interruption.
  - Downloads follow redirects by hand over http and https only, never from https to http, and send `HF_TOKEN` only to the endpoint's origin. A symlink is never a cache entry.
