//! Run parameters (`run.schema.json`) and the poll behind the timeout and the abort hook.
//!
//! The Timeout is the caller's wall clock over the whole call (CONTEXT.md), counted from
//! the call's start. It and the host's abort hook share one poll: the core checks it where
//! the engine lets it (before and after decoding and language detection, once per decoded packet inside the decode loop, and at the
//! engine's own checkpoints), and the first check that finds the Timeout expired or the
//! hook answering true ends the run. A timeout is its own outcome, distinct from `aborted`.
use crate::audio::ExternalDecoder;
use crate::error::Error;
use serde::Deserialize;
use std::cell::Cell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub struct RunParams {
    pub timeout_ms: Option<u64>,
    pub external_decoder: ExternalDecoder,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    external_decoder: Option<serde_json::Value>,
}

impl RunParams {
    /// Parse and validate. An empty string means `{}`.
    pub fn from_json(json: &str) -> Result<RunParams, Error> {
        let json = if json.trim().is_empty() { "{}" } else { json };
        let bad = |e: String| Error::new("invalid_options", format!("run parameters: {e}"));
        let v: serde_json::Value = serde_json::from_str(json).map_err(|e| bad(e.to_string()))?;
        if !v.is_object() {
            return Err(bad("must be a JSON object".into()));
        }
        let w: Wire = serde_json::from_value(v).map_err(|e| bad(e.to_string()))?;
        if w.timeout_ms == Some(0) {
            return Err(bad("timeout_ms must be at least 1".into()));
        }
        let external_decoder = match w.external_decoder {
            None | Some(serde_json::Value::Null) => ExternalDecoder::Auto,
            Some(serde_json::Value::Bool(false)) => ExternalDecoder::Off,
            Some(serde_json::Value::String(s)) if !s.is_empty() => {
                ExternalDecoder::Path(PathBuf::from(s))
            }
            Some(_) => {
                return Err(bad(
                    "external_decoder must be a non-empty path, false or null".into(),
                ))
            }
        };
        Ok(RunParams {
            timeout_ms: w.timeout_ms,
            external_decoder,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Stop {
    Timeout,
    Aborted,
    HookPanicked,
}

/// What ended the run, if anything. Not `Sync`: it lives on the calling thread.
pub struct Poller<'a> {
    expires_at: Option<Instant>,
    hook: Option<&'a dyn Fn() -> bool>,
    stop: Cell<Option<Stop>>,
}

impl<'a> Poller<'a> {
    pub fn new(
        start: Instant,
        timeout_ms: Option<u64>,
        hook: Option<&'a dyn Fn() -> bool>,
    ) -> Self {
        Poller {
            expires_at: timeout_ms.and_then(|ms| start.checked_add(Duration::from_millis(ms))),
            hook,
            stop: Cell::new(None),
        }
    }

    /// True when the run must end. The host's hook is asked first, on every poll; a panic in
    /// it is caught here and stops the run.
    pub fn poll(&self) -> bool {
        if self.stop.get().is_some() {
            return true;
        }
        if let Some(hook) = self.hook {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(hook)) {
                Ok(true) => return self.stop_with(Stop::Aborted),
                Ok(false) => {}
                Err(_) => return self.stop_with(Stop::HookPanicked),
            }
        }
        if self.expires_at.is_some_and(|d| Instant::now() >= d) {
            return self.stop_with(Stop::Timeout);
        }
        false
    }

    fn stop_with(&self, s: Stop) -> bool {
        self.stop.set(Some(s));
        true
    }

    /// `Err` with the run-outcome category when the poll says stop.
    pub fn check(&self) -> Result<(), Error> {
        if self.poll() {
            Err(self.outcome(Error::new("aborted", "")))
        } else {
            Ok(())
        }
    }

    /// Name the engine's "stopped at the abort poll" for what actually stopped it.
    pub fn outcome(&self, e: Error) -> Error {
        match (self.stop.get(), e.code) {
            (Some(Stop::Timeout), _) => Error::new("timeout", "the timeout expired"),
            (Some(Stop::Aborted), _) => Error::new("aborted", "the host aborted the transcription"),
            (Some(Stop::HookPanicked), _) => Error::new("internal", "the abort hook panicked"),
            (None, _) => e,
        }
    }
}
