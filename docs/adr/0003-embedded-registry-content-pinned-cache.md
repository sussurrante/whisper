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
