//! Errors carry one error category from `spec/errors.json`; the message is never contractual.
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Error {
    pub code: &'static str,
    pub message: String,
}

impl Error {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Error {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

/// The failure envelope: `{"ok":false,"error":{"code":…,"message":…}}`.
pub fn failure_envelope(e: &Error) -> String {
    #[derive(Serialize)]
    struct Failure<'a> {
        ok: bool,
        error: &'a Error,
    }
    serde_json::to_string(&Failure {
        ok: false,
        error: e,
    })
    .expect("serialisable")
}
