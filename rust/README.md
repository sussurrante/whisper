# Whisper for Rust

Local Whisper speech-to-text for Rust: the `sussurrante-whisper` crate, the Rust language package of the Sussurrante Whisper SDK ([ADR 0012](https://github.com/sussurrante/whisper/blob/main/docs/adr/0012-rust-go-and-laravel-rust-go-providers.md)). The Native core is compiled into your program (the library adapter), so nothing is installed at run time, nothing leaves the machine and there is no API key. The crate is synchronous, with no async runtime and no framework dependency. Edition 2024, minimum supported Rust version 1.89.

**Status: nothing is released.** The crate is not on crates.io yet, and no core is released for its build script to download ([what is left](https://github.com/sussurrante/whisper/blob/main/docs/release-rust.md)); from a checkout of the repository it builds today. What is here is the whole of specification 1.0 that a Rust package declares: file, buffer and samples input, the abort hook, models by ID or by path with the cache the PHP SDK shares, downloads, typed errors, and a `Transcriber` seam with a fake for your tests.

```rust
use std::time::Duration;
use sussurrante_whisper::{Audio, Options, Whisper};

fn main() -> Result<(), sussurrante_whisper::Error> {
    let whisper = Whisper::new();                     // or Whisper::builder()...build()
    whisper.models().download("base", |_done, _total| {})?; // a no-op when it is cached
    let mut model = whisper.load("base")?;            // an ID, or a path (`./ggml-base.bin`)
    let transcript = model.transcribe(
        Audio::file("talk.mp3"),
        &Options::new().language("en").timeout(Duration::from_secs(120)),
    )?;
    println!("{} ({})", transcript.text, transcript.language.as_deref().unwrap_or("?"));
    Ok(())
}
```

## The API

- `Whisper` is `Clone + Send + Sync`. `Whisper::builder()` sets the `Ffmpeg` setting (`Auto`, `Disabled`, `Path`), the default `threads` and `timeout`, and the model settings: `cache_root` (else `SUSSURRANTE_WHISPER_CACHE`), `hf_endpoint` (`HF_ENDPOINT`), `hf_token` (`HF_TOKEN`), `offline` (`HF_HUB_OFFLINE`) and `default_model`.
- `whisper.models()` manages the model cache: `download(id, progress)`, `list()`, `verify(id)`, `prune()`, `path(id)` (the cached file, if present). `load(id)` never downloads: a model that is not cached is `model_missing`. The cache is laid out and locked as the specification says, so a model the PHP SDK downloaded is reused and the other way round. Downloads need the `download` feature (on by default: a synchronous client on rustls with the operating system's certificate verifier, honouring `HTTPS_PROXY` and `NO_PROXY`, no async runtime, no OpenSSL, no cmake); without it everything else still works.
- `sussurrante_whisper::registry()` lists the models the crate knows; `registry::DEFAULT` is the default ID.
- `Model` is the Loaded model: it runs one transcription at a time (`transcribe(&mut self, ..)`) and is `Send + Sync`; share one as `Arc<Mutex<Model>>`. After an `inference_failed` or `internal` error it reloads itself on the next call. Several models can be loaded at once.
- The input is `Audio::file(path)`, `Audio::bytes(data)` (the bytes of an audio file, recognised by content) or `Audio::samples(data)` (16 kHz mono `f32`, taken as they are: no decoding, no resampling, and a value that is not a number is `audio_corrupt`). Borrowed or owned data both work, so an `Audio<'static>` can move into another thread.
- Per call, `Options` carries the language, the prompt, the threads, the timeout and an abort handle. The timeout is best effort under the library adapter: the run ends at the first poll after it expires (one encoder pass at worst), and a model load cannot be interrupted.
- `AbortHandle` stops a call from any thread: pass it with `Options::abort(&handle)`, keep a clone, and call `handle.abort()`. The call ends with the category `aborted` and the model stays usable. A tripped handle stays tripped, so make a new one for the next call.
- `Transcript` serialises to exactly the specification's JSON (without its `diagnostics`); `Error::category()` is the contract, `Error::group()` its group, the message is not.
- `Transcriber` is a trait with one method, implemented by `Model`, so an application can depend on it and test against `FakeTranscriber`: it answers from a queue of transcripts, errors or closures, then with an empty English transcript, and `calls()` shows what it was asked.

```rust
use sussurrante_whisper::{Audio, Error, ErrorCategory, FakeTranscriber, Options, Transcriber};

let mut fake = FakeTranscriber::new();
fake.push_error(Error::new(ErrorCategory::Timeout, "too slow"));
let failure = fake.transcribe(Audio::samples(vec![0.0; 16_000]), &Options::new());
assert_eq!(failure.unwrap_err().category(), ErrorCategory::Timeout);
```

The crate has no async API. From async code, call it inside `tokio::task::spawn_blocking`: an `Audio<'static>` and an owned `Options` move into the closure, and the `Model` goes behind an `Arc<Mutex<_>>`.

| Rust | Wire name |
|---|---|
| `Options::timeout(Duration)` | `timeout_ms` (rounded up to whole milliseconds) |
| `Ffmpeg::{Auto, Disabled, Path}` | `external_decoder`: `null`, `false`, a path |
| `Audio::file` / `Audio::bytes` / `Audio::samples` | a file input / a buffer input / a samples input |
| `Options::abort(&AbortHandle)` | the abort hook (it has no wire form) |
| `ErrorCategory::code()` | the error category, e.g. `invalid_options` |
| `Transcript::diagnostics` | `diag` |

The specification is in the [repository](https://github.com/sussurrante/whisper/blob/main/spec/wire-format.md).

## What your binary carries

The Native core is linked into your executable as one prebuilt object: whisper.cpp and ggml, LLVM's OpenMP runtime (libomp) and, on Linux, the static libstdc++. Its initialisers run before `main`; on a CPU below the target's baseline `load()` answers `cpu_unsupported` before any engine call, and the program is not killed by an illegal instruction (checked on Linux under emulation, with controls; no Mac has a CPU below the baseline). There is no core to install and nothing to load at run time: built from crates.io, the build script downloads the pinned object and checks its SHA-256 (`SUSSURRANTE_WHISPER_MIRROR` names another host, `SUSSURRANTE_WHISPER_LIB_PATH` a directory holding your own `libwsp_engine.a`; offline, `CARGO_NET_OFFLINE`, it downloads nothing). Diagnostics warnings also go to the `log` facade at `warn`; no logger is installed by the crate. An unsupported target (anything but Linux x86-64, Linux arm64 and macOS arm64) fails the build.

- **Two copies of libomp.** A second statically linked libomp in the same process (your own, or another library's) aborts it with `OMP: Error #15`. The workaround is `KMP_DUPLICATE_LIB_OK=TRUE` in the environment before the program starts; the output was identical in the project's measurements. The crate never sets it.
- **macOS and `fork`.** A forked child that uses the core completes with the right Transcript; a child forked after the parent had already run a transcription ran about 7× slower on one 3-core `macos-15` runner, and `KMP_BLOCKTIME=0` for the whole process removed it in that run. Forking before the first use of the core is expected to avoid it but is not measured. Linux fork timing was not measured.
- **Threads.** The default is `min(4, available cores)`; with several worker processes keep `threads × workers` within the cores.
- **Licences.** The crate is MIT. A program that links it also carries whisper.cpp and ggml (MIT), Symphonia (MPL-2.0), LLVM libomp (Apache-2.0 with LLVM exception) and, on Linux, libstdc++ and libgcc (GPL-3.0-or-later with the GCC Runtime Library Exception). If you distribute that program, ship their notices: each core release carries a `THIRD_PARTY_NOTICES` file with the complete list and the texts.
