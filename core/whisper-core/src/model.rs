//! A Loaded model and the transcription call: the library adapter's whole surface.
use crate::audio::{self, ExternalDecoder};
use crate::engine::{self, Context};
use crate::error::{failure_envelope, Error};
use crate::options::Options;
use crate::run::{Poller, RunParams};
use crate::transcript::{assemble, Transcript};
use serde::Serialize;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ENGINE_COMMIT: &str = sussurrante_whisper_sys::ENGINE_COMMIT;
/// OS, architecture and ISA baseline (ADR 0005): the key goldens are filed under.
/// Audio shorter than this (100 ms) yields no segments, and the engine is not called.
pub const SHORT_AUDIO_SAMPLES: usize = 1600;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub const TARGET: &str = sussurrante_whisper_sys::isa::LINUX_X86_64.id;
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
pub const TARGET: &str = sussurrante_whisper_sys::isa::LINUX_ARM64.id;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub const TARGET: &str = sussurrante_whisper_sys::isa::MACOS_ARM64.id;

static LOADED_MODELS: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Adapter {
    Ffi,
    Process,
    Library,
}

/// What a transcription is given (CONTEXT.md, Audio input).
#[derive(Clone, Copy, Debug)]
pub enum AudioInput<'a> {
    /// A path; the format is recognised by content.
    File(&'a Path),
    /// Bytes in memory, recognised by content.
    Buffer(&'a [u8]),
    /// 16 kHz mono f32, taken as they are: no format detection, no decoding.
    Samples(&'a [f32]),
}

/// What the caller tells the core about one call.
#[derive(Clone, Copy, Debug)]
pub struct Call {
    pub adapter: Adapter,
    /// When the call was received: the start of `core_ms`. The process adapter takes it in
    /// the CLI's `main`, so the model load counts.
    pub started: Instant,
    /// The model load that happened inside this call, if any: the process adapter's, which
    /// loads and transcribes in one invocation. `None` for a model loaded earlier, so the
    /// Diagnostics `load_ms` is null.
    pub load_ms: Option<u64>,
}

pub struct Model {
    ctx: Mutex<Context>,
    multilingual: bool,
}

impl Drop for Model {
    fn drop(&mut self) {
        LOADED_MODELS.fetch_sub(1, Ordering::SeqCst);
    }
}

use crate::cores::available_cores;

#[derive(Serialize)]
struct Warning {
    code: &'static str,
    message: String,
}

/// `diagnostics.schema.json`; field order as the spec lists the keys.
#[derive(Serialize)]
struct Diagnostics {
    adapter: Adapter,
    target: &'static str,
    core_version: &'static str,
    engine_commit: &'static str,
    threads: u32,
    available_cores: u32,
    load_ms: Option<u64>,
    decode_ms: u64,
    inference_ms: u64,
    core_ms: u64,
    decoder: &'static str,
    filtered_segments: u32,
    warnings: Vec<Warning>,
}

struct Timings {
    decode_ms: u64,
    inference_ms: u64,
}

impl Model {
    pub fn load(path: &Path) -> Result<Model, Error> {
        // First, before any ggml call: a CPU below the baseline would die with SIGILL.
        crate::cpu::check()?;
        let ctx = Context::load(path)?;
        LOADED_MODELS.fetch_add(1, Ordering::SeqCst);
        Ok(Model {
            multilingual: ctx.multilingual,
            ctx: Mutex::new(ctx),
        })
    }

    /// Transcribe an audio file. Always returns an envelope: success or failure.
    pub fn transcribe_file(&self, path: &Path, options_json: &str, call: Call) -> String {
        self.transcribe_with(AudioInput::File(path), options_json, "{}", None, call)
    }

    /// The one transcription entry point: every other (`transcribe_file`, and the C ABI's
    /// buffer and samples functions) is a thin wrapper that calls it.
    ///
    /// With run parameters: `run_json` is the wire form
    /// (`run.schema.json`: `timeout_ms`, `external_decoder`) and `abort` the host's abort
    /// hook, which the core polls at the engine's checkpoints on the calling thread.
    pub fn transcribe_with(
        &self,
        input: AudioInput,
        options_json: &str,
        run_json: &str,
        abort: Option<&dyn Fn() -> bool>,
        call: Call,
    ) -> String {
        let mut warnings = Vec::new();
        match self.run(input, options_json, run_json, abort, call, &mut warnings) {
            Ok((transcript, filtered_segments, threads, decoder, timings)) => {
                let result = serde_json::to_string(&transcript).expect("serialisable");
                let load_ms = call.load_ms;
                let diag = Diagnostics {
                    adapter: call.adapter,
                    target: TARGET,
                    core_version: CORE_VERSION,
                    engine_commit: ENGINE_COMMIT,
                    threads,
                    available_cores: available_cores(),
                    load_ms,
                    decode_ms: timings.decode_ms,
                    inference_ms: timings.inference_ms,
                    core_ms: call.started.elapsed().as_millis() as u64,
                    decoder,
                    filtered_segments,
                    warnings,
                };
                format!(
                    r#"{{"ok":true,"result":{result},"diag":{}}}"#,
                    serde_json::to_string(&diag).expect("serialisable")
                )
            }
            Err(e) => failure_envelope(&e),
        }
    }

    #[allow(clippy::type_complexity)]
    fn run(
        &self,
        input: AudioInput,
        options_json: &str,
        run_json: &str,
        abort: Option<&dyn Fn() -> bool>,
        call: Call,
        warnings: &mut Vec<Warning>,
    ) -> Result<(Transcript, u32, u32, &'static str, Timings), Error> {
        // Option and run validation run first, before the audio is touched (wire-format.md).
        let opts = Options::from_json(options_json)?;
        let run = RunParams::from_json(run_json)?;
        let poller = Poller::new(call.started, run.timeout_ms, abort);
        if !self.multilingual {
            if let Some(l) = opts.language.as_deref().filter(|l| *l != "en") {
                return Err(Error::new(
                    "invalid_options",
                    format!("language '{l}' with an English-only model"),
                ));
            }
        }
        let cores = available_cores();
        let threads = opts.threads.unwrap_or_else(|| cores.min(4));
        if threads > cores {
            warnings.push(Warning {
                code: "threads_exceed_available_cores",
                message: format!("{threads} threads on {cores} available cores"),
            });
        }
        // The team the engine will really get: a host's OpenMP environment can cap it, and the
        // Transcript follows the team that ran (ADR 0010, #37), so Diagnostics report that.
        let threads = engine::effective_threads(threads);
        if LOADED_MODELS.load(Ordering::SeqCst) > 1 {
            warnings.push(Warning {
                code: "multiple_loaded_models",
                message: "more than one model is loaded in this process".into(),
            });
        }

        poller.check()?;
        let t = Instant::now();
        let audio = match input {
            AudioInput::File(p) => audio::decode_file(p, &run.external_decoder, &poller)?,
            AudioInput::Buffer(b) => audio::decode_bytes(b, &run.external_decoder, &poller)?,
            AudioInput::Samples(s) => {
                // Before the copy: the length is the caller's, and could be anything.
                engine::check_sample_count(s.len())?;
                audio::from_samples(s)?
            }
        };
        let decode_ms = t.elapsed().as_millis() as u64;
        let duration_ms = audio.samples.len() as u64 / (audio::SAMPLE_RATE as u64 / 1000);

        engine::check_sample_count(audio.samples.len())?;
        poller.check()?;

        let t = Instant::now();
        let assembled = if audio.samples.is_empty() {
            // Zero-length audio: no engine call, no language.
            assemble(&[], 0, None, None)
        } else if audio.samples.len() < SHORT_AUDIO_SAMPLES {
            // Under 100 ms the engine can't even compute a language: no engine call, no
            // segments. The language is the forced one, `en` for an English-only model, and
            // otherwise unknown (null): nothing was detected.
            let language = opts
                .language
                .clone()
                .or_else(|| (!self.multilingual).then(|| "en".to_string()));
            assemble(&[], duration_ms, language, None)
        } else {
            // Another run may hold the model: wait for it, still polling, so a queued caller's
            // Timeout and abort hook are honoured while it waits.
            let mut ctx = loop {
                match self.ctx.try_lock() {
                    Ok(g) => break g,
                    Err(std::sync::TryLockError::Poisoned(e)) => break e.into_inner(),
                    Err(std::sync::TryLockError::WouldBlock) => {
                        poller.check()?;
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                }
            };
            poller.check()?;
            let (language, probability) = match opts.language.clone() {
                Some(l) => (l, None),
                None if !self.multilingual => ("en".to_string(), None),
                None => {
                    // The engine's language call has no abort poll (upstream-gap register),
                    // so the run is checked on both sides of it.
                    let detected = ctx.detect_language(&audio.samples, threads as i32);
                    poller.check()?;
                    let (l, p) = detected?;
                    (l, Some(p))
                }
            };
            let raw = ctx
                .full_abortable(
                    &audio.samples,
                    threads as i32,
                    &language,
                    opts.prompt.as_deref(),
                    &mut || poller.poll(),
                )
                .map_err(|e| poller.outcome(e))?;
            assemble(&raw, duration_ms, Some(language), probability)
        };
        let inference_ms = t.elapsed().as_millis() as u64;
        Ok((
            assembled.transcript,
            assembled.filtered_segments,
            threads,
            audio.decoder,
            Timings {
                decode_ms,
                inference_ms,
            },
        ))
    }
}

impl Model {
    /// The transcript JSON of a plain `language: auto` engine run, without the separate
    /// pre-detection pass: the reference the ADR 0007 guard test compares against.
    #[doc(hidden)]
    pub fn plain_auto_result_for_tests(&self, path: &Path, threads: u32) -> Result<String, Error> {
        let poller = Poller::new(Instant::now(), None, None);
        let audio = audio::decode_file(path, &ExternalDecoder::Auto, &poller)?;
        let mut ctx = self.ctx.lock().unwrap_or_else(|e| e.into_inner());
        let raw = ctx.full(&audio.samples, threads as i32, "auto", None)?;
        let language = ctx.full_language();
        let duration_ms = audio.samples.len() as u64 / 16;
        Ok(
            serde_json::to_string(&assemble(&raw, duration_ms, language, None).transcript)
                .expect("serialisable"),
        )
    }
}

/// `{core_version, engine_commit, target, isa_features, missing_features, kernel_path}`: not an
/// envelope, it can't fail (and, below the baseline, it doesn't call ggml).
pub fn info_json() -> String {
    #[derive(Serialize)]
    struct Info {
        core_version: &'static str,
        engine_commit: &'static str,
        target: &'static str,
        isa_features: &'static [&'static str],
        missing_features: Vec<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        hide_error: Option<String>,
        /// ggml's own report; `null` below the baseline, where asking ggml would be a SIGILL.
        kernel_path: Option<String>,
    }
    let (missing_features, hide_error) = match crate::cpu::missing_features() {
        Ok(m) => (m, None),
        // A bad hide list: say so, and don't call ggml on a CPU we couldn't judge.
        Err(e) => (Vec::new(), Some(e)),
    };
    let kernel_path =
        (missing_features.is_empty() && hide_error.is_none()).then(engine::kernel_path);
    serde_json::to_string(&Info {
        core_version: CORE_VERSION,
        engine_commit: ENGINE_COMMIT,
        target: TARGET,
        isa_features: crate::cpu::host_target().features,
        missing_features,
        hide_error,
        kernel_path,
    })
    .expect("serialisable")
}
