//! The abort hook: an optional surface of the specification (`surface:abort`).
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A flag that stops a transcription from any thread.
///
/// Give it to a call with [`Options::abort`](crate::Options::abort), keep a clone, and call
/// [`abort`](AbortHandle::abort) when the work is no longer wanted: the call ends with the
/// `aborted` category at the core's next poll (one encoder pass at worst), and the Loaded model
/// stays usable. If the Timeout expires at the same poll, the abort wins, as the specification
/// says. A handle that was tripped stays tripped, so a handle tripped before a call stops that call
/// at its first poll; make a new handle for the next one. Clones share the flag.
#[derive(Clone, Debug, Default)]
pub struct AbortHandle {
    flag: Arc<AtomicBool>,
}

impl AbortHandle {
    /// A handle that has not been tripped.
    pub fn new() -> Self {
        Self::default()
    }

    /// Trip the handle: every call it was given to stops at its next poll.
    pub fn abort(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }

    /// Whether the handle was tripped.
    pub fn is_aborted(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}
