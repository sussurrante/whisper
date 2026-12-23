# Whisper for Rust

Local Whisper speech-to-text for Rust: the `sussurrante-whisper` crate, the Rust language package of the Sussurrante Whisper SDK ([ADR 0012](https://github.com/sussurrante/whisper/blob/main/docs/adr/0012-rust-go-and-laravel-rust-go-providers.md)). The Native core is compiled into your program (the library adapter), so nothing is installed at run time, nothing leaves the machine and there is no API key. The crate is synchronous, with no async runtime and no framework dependency.

**Status: nothing is released.** A file or a buffer goes in and a `Transcript` comes out, with a model given by ID (downloaded into the model cache the PHP SDK shares) or by path; failures are typed (`ErrorCategory`, `ErrorGroup`). Still to come: the samples input, the abort hook and the `Transcriber` seam ([#61](https://github.com/sussurrante/whisper/issues/61)). The crate is not published and its name is provisional.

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

- `Whisper` is `Clone + Send + Sync`. `Whisper::builder()` sets the `Ffmpeg` setting (`Auto`, `Disabled`, `Path`), the default `threads` and `timeout`, and the model settings: `cache_root` (else `SUSSURRANTE_WHISPER_CACHE`), `hf_endpoint` (`HF_ENDPOINT`), `hf_token` (`HF_TOKEN`), `offline` (`HF_HUB_OFFLINE`) and `default_model`.
- `whisper.models()` manages the model cache: `download(id, progress)`, `list()`, `verify(id)`, `prune()`, `path(id)` (the cached file, if present). `load(id)` never downloads: a model that is not cached is `model_missing`. The cache is laid out and locked as the specification says, so a model the PHP SDK downloaded is reused and the other way round. Downloads need the `download` feature (on by default: a synchronous client on rustls with the operating system's certificate verifier, honouring `HTTPS_PROXY` and `NO_PROXY`, no async runtime, no OpenSSL, no cmake); without it everything else still works.
- `sussurrante_whisper::registry()` lists the models the crate knows; `registry::DEFAULT` is the default ID.
- `Model` is the Loaded model: it runs one transcription at a time (`transcribe(&mut self, ..)`) and is `Send + Sync`; share one as `Arc<Mutex<Model>>`. After an `inference_failed` or `internal` error it reloads itself on the next call.
- Per call, `Options` carries the language, the prompt, the threads and the timeout. The timeout is best effort under the library adapter: the run ends at the first poll after it expires.
- `Transcript` serialises to exactly the specification's JSON (without its `diagnostics`); `Error::category()` is the contract, `Error::group()` its group, the message is not.

| Rust | Wire name |
|---|---|
| `Options::timeout(Duration)` | `timeout_ms` (rounded up to whole milliseconds) |
| `Ffmpeg::{Auto, Disabled, Path}` | `external_decoder`: `null`, `false`, a path |
| `ErrorCategory::code()` | the error category, e.g. `invalid_options` |
| `Transcript::diagnostics` | `diag` |

The specification is in the [repository](https://github.com/sussurrante/whisper/blob/main/spec/wire-format.md).
