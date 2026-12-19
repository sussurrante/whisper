//! Available cores (CONTEXT.md): the CPU cores this process may actually use, the ceiling
//! of the automatic thread count. min(affinity mask, cgroup v2 `cpu.max` or v1 CFS quota
//! rounded down), never below 1. On macOS, the performance cores.
use std::fs;
use std::path::Path;

pub fn available_cores() -> u32 {
    #[cfg(target_os = "macos")]
    if let Some(n) = macos_performance_cores() {
        return n.max(1);
    }
    available_cores_in(Path::new("/"), affinity_count())
}

/// The computation over a filesystem root (`proc/` and `sys/` under it) and an affinity
/// count, so tests can feed it a fake tree.
#[doc(hidden)]
pub fn available_cores_in(root: &Path, affinity: usize) -> u32 {
    let mut cores = affinity.max(1);
    for quota in cgroup_quotas(root) {
        cores = cores.min(quota.max(1));
    }
    cores as u32
}

#[cfg(target_os = "linux")]
fn affinity_count() -> usize {
    // SAFETY: cpu_set_t is plain data; sched_getaffinity fills it for this thread (pid 0).
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        if libc::sched_getaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &mut set) == 0 {
            return (libc::CPU_COUNT(&set) as usize).max(1);
        }
    }
    fallback_count()
}

#[cfg(not(target_os = "linux"))]
fn affinity_count() -> usize {
    fallback_count()
}

fn fallback_count() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// Every CPU quota that applies to this process, as whole cores rounded down.
fn cgroup_quotas(root: &Path) -> Vec<usize> {
    let Ok(groups) = fs::read_to_string(root.join("proc/self/cgroup")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in groups.lines() {
        let mut parts = line.splitn(3, ':');
        let (_, controllers, path) = (parts.next(), parts.next(), parts.next());
        let (Some(controllers), Some(path)) = (controllers, path) else {
            continue;
        };
        let mut dirs = vec![String::new()];
        let mut acc = String::new();
        for seg in path.split('/').filter(|s| !s.is_empty()) {
            acc = format!("{acc}/{seg}");
            dirs.push(acc.clone());
        }
        if controllers.is_empty() {
            // cgroup v2: the group and every ancestor up to the mount root may limit it.
            for d in &dirs {
                let f = root.join(format!("sys/fs/cgroup{d}/cpu.max"));
                if let Some(q) = fs::read_to_string(f).ok().and_then(|t| parse_cpu_max(&t)) {
                    out.push(q);
                }
            }
        } else if controllers.split(',').any(|c| c == "cpu") {
            for d in &dirs {
                for mount in [controllers, "cpu"] {
                    let base = root.join(format!("sys/fs/cgroup/{mount}{d}"));
                    let read = |n: &str| fs::read_to_string(base.join(n)).ok();
                    if let (Some(q), Some(p)) =
                        (read("cpu.cfs_quota_us"), read("cpu.cfs_period_us"))
                    {
                        if let Some(c) = quota_cores(q.trim(), p.trim()) {
                            out.push(c);
                        }
                    }
                }
            }
        }
    }
    out
}

/// `cpu.max`: `<quota|max> <period>`.
fn parse_cpu_max(text: &str) -> Option<usize> {
    let mut it = text.split_whitespace();
    quota_cores(it.next()?, it.next()?)
}

/// Whole cores for a quota and period in microseconds; `None` when unlimited or garbled.
fn quota_cores(quota: &str, period: &str) -> Option<usize> {
    let (q, p) = (quota.parse::<i64>().ok()?, period.parse::<i64>().ok()?);
    (q > 0 && p > 0).then(|| (q / p) as usize)
}

/// The performance-core count (`hw.perflevel0.logicalcpu`); `None` where it isn't reported
/// (Intel Macs), when the plain logical count applies. Unverified: macOS runs in CI only.
#[cfg(target_os = "macos")]
fn macos_performance_cores() -> Option<u32> {
    let name = std::ffi::CString::new("hw.perflevel0.logicalcpu").ok()?;
    let mut n: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>();
    // SAFETY: `n` and `len` describe a writable c_int.
    let rc = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut n as *mut libc::c_int).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (rc == 0 && n > 0).then_some(n as u32)
}
