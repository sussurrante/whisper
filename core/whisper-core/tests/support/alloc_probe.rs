//! Records the big allocations the engine makes, to measure its KV caches exactly.
//!
//! ggml allocates every buffer (the model, the KV caches, the compute buffers) with
//! `posix_memalign`. Defining that symbol in the test or example binary makes the engine's
//! calls come here first; we note the size of each one of 1 MB or more, then call libc's.
//! The probe allocates nothing itself.
#![allow(dead_code)]
use std::ffi::{c_int, c_void};
use std::sync::atomic::{AtomicUsize, Ordering};

const SLOTS: usize = 8192;
const MIN_BYTES: usize = 1 << 20;
static SIZES: [AtomicUsize; SLOTS] = [const { AtomicUsize::new(0) }; SLOTS];
static COUNT: AtomicUsize = AtomicUsize::new(0);
static REAL: AtomicUsize = AtomicUsize::new(0);

type PosixMemalign = unsafe extern "C" fn(*mut *mut c_void, usize, usize) -> c_int;

/// # Safety
/// The libc contract of `posix_memalign`.
#[no_mangle]
pub unsafe extern "C" fn posix_memalign(out: *mut *mut c_void, align: usize, size: usize) -> c_int {
    let mut real = REAL.load(Ordering::Relaxed);
    if real == 0 {
        real = libc::dlsym(libc::RTLD_NEXT, c"posix_memalign".as_ptr()) as usize;
        REAL.store(real, Ordering::Relaxed);
    }
    if size >= MIN_BYTES {
        let i = COUNT.fetch_add(1, Ordering::Relaxed);
        if i < SLOTS {
            SIZES[i].store(size, Ordering::Relaxed);
        }
    }
    let real: PosixMemalign = std::mem::transmute(real);
    real(out, align, size)
}

/// The sizes (bytes) of the allocations of 1 MB or more since the last call.
pub fn take_big_allocations() -> Vec<usize> {
    let n = COUNT.swap(0, Ordering::Relaxed).min(SLOTS);
    (0..n).map(|i| SIZES[i].load(Ordering::Relaxed)).collect()
}
