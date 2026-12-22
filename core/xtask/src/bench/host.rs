//! What a benchmark run states about the machine (#22 Q10: CPU model, OS and kernel, cores,
//! pinning). Captured once and handed to every driver as `host.json`.
use serde_json::{json, Value};
use std::fs;
use std::process::Command;

/// The CPU's model name from `/proc/cpuinfo` text (`model name`, or `Model` on some arm64).
pub fn cpu_model_from_cpuinfo(text: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| matches!(k.trim(), "model name" | "Model" | "cpu model"))
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Logical processors listed in `/proc/cpuinfo`.
pub fn processors_in_cpuinfo(text: &str) -> u32 {
    text.lines().filter(|l| l.starts_with("processor")).count() as u32
}

/// The CPUs a `Cpus_allowed_list:` line names (`0-3,8,10-11` is 7): the affinity mask, which is
/// where a `taskset` shows.
pub fn allowed_cpus(status_text: &str) -> Option<u32> {
    let list = status_text
        .lines()
        .find_map(|l| l.strip_prefix("Cpus_allowed_list:"))?
        .trim();
    let mut n = 0;
    for part in list.split(',') {
        match part.split_once('-') {
            Some((a, b)) => n += b.parse::<u32>().ok()? - a.parse::<u32>().ok()? + 1,
            None => {
                part.parse::<u32>().ok()?;
                n += 1;
            }
        }
    }
    Some(n)
}

/// The `Cpus_allowed_list:` value as written (`0-7`): the pinning, as `taskset` set it.
pub fn allowed_list(status_text: &str) -> Option<String> {
    status_text
        .lines()
        .find_map(|l| l.strip_prefix("Cpus_allowed_list:"))
        .map(|v| v.trim().to_string())
}

/// The one-minute load average from `/proc/loadavg` text.
pub fn load1(text: &str) -> Option<f64> {
    text.split_whitespace().next()?.parse().ok()
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// The one-minute load average now.
pub fn read_load1() -> Option<f64> {
    if cfg!(target_os = "macos") {
        run("sysctl", &["-n", "vm.loadavg"]).and_then(|v| {
            v.trim_matches(|c| c == '{' || c == '}' || c == ' ')
                .split_whitespace()
                .next()
                .and_then(|x| x.parse().ok())
        })
    } else {
        fs::read_to_string("/proc/loadavg")
            .ok()
            .and_then(|t| load1(&t))
    }
}

/// Waits until the one-minute load average is at most `max`, so that a run does not start while
/// the tool's own preparation (the release build, hashing models, the baseline build) is still
/// in the average. Returns the load it started at. The reader and the sleeper are injected.
pub fn wait_until_idle(
    mut read: impl FnMut() -> Option<f64>,
    mut sleep: impl FnMut(std::time::Duration),
    max: f64,
    timeout: std::time::Duration,
    step: std::time::Duration,
) -> Result<f64, String> {
    let mut waited = std::time::Duration::ZERO;
    loop {
        let Some(load) = read() else {
            return Err("cannot read the load average on this system".into());
        };
        if load <= max {
            return Ok(load);
        }
        if waited >= timeout {
            return Err(format!(
                "the machine is not idle: the one-minute load average is {load:.2} after waiting {}s, a published run needs at most {max}. Stop what else is running",
                waited.as_secs()
            ));
        }
        eprintln!("bench: waiting for the machine to go idle (one-minute load average {load:.2}, need {max} or less)");
        sleep(step);
        waited += step;
    }
}

pub struct Facts {
    pub host: serde_json::Map<String, Value>,
}

/// The host facts. `machine` is the maintainer's name for the hardware; `indicative` is true
/// for everything but a published run.
pub fn capture(machine: Option<&str>, indicative: bool) -> Facts {
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let mac = cfg!(target_os = "macos");
    let cpu_model = if mac {
        run("sysctl", &["-n", "machdep.cpu.brand_string"])
    } else {
        cpu_model_from_cpuinfo(&cpuinfo)
    }
    .unwrap_or_else(|| "unknown".into());
    let cores = if mac {
        run("sysctl", &["-n", "hw.logicalcpu"]).and_then(|v| v.parse().ok())
    } else {
        Some(processors_in_cpuinfo(&cpuinfo)).filter(|n| *n > 0)
    }
    .or_else(|| {
        std::thread::available_parallelism()
            .ok()
            .map(|n| n.get() as u32)
    })
    .unwrap_or(1);
    let affinity = if mac { None } else { allowed_cpus(&status) };
    // The mask itself, not only its size: on a hybrid CPU "8 cores" does not say which.
    let affinity_list = if mac { None } else { allowed_list(&status) };
    let load1 = if mac {
        run("sysctl", &["-n", "vm.loadavg"]).and_then(|v| {
            v.trim_matches(|c| c == '{' || c == '}' || c == ' ')
                .split_whitespace()
                .next()
                .and_then(|x| x.parse().ok())
        })
    } else {
        fs::read_to_string("/proc/loadavg")
            .ok()
            .and_then(|t| load1(&t))
    };
    let ci = std::env::var_os("CI").is_some() || std::env::var_os("GITHUB_ACTIONS").is_some();
    let mut host = serde_json::Map::new();
    for (k, v) in [
        ("machine", json!(machine)),
        ("indicative", json!(indicative)),
        ("ci", json!(ci)),
        ("cpu_model", json!(cpu_model)),
        (
            "os",
            json!(run("uname", &["-s"]).unwrap_or_else(|| std::env::consts::OS.into())),
        ),
        ("kernel", json!(run("uname", &["-r"]).unwrap_or_default())),
        ("cores", json!(cores)),
        ("affinity_cores", json!(affinity)),
        ("affinity_list", json!(affinity_list)),
        ("load1_before", json!(load1)),
        (
            "runtime_rust",
            json!(run("rustc", &["--version"]).unwrap_or_else(|| "rustc (unknown)".into())),
        ),
    ] {
        host.insert(k.into(), v);
    }
    Facts { host }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_model_and_processor_count_from_cpuinfo() {
        let t = "processor\t: 0\nmodel name\t: AMD EPYC 7763 64-Core Processor\nflags\t: avx2\n\nprocessor\t: 1\nmodel name\t: AMD EPYC 7763 64-Core Processor\n";
        assert_eq!(
            cpu_model_from_cpuinfo(t).as_deref(),
            Some("AMD EPYC 7763 64-Core Processor")
        );
        assert_eq!(processors_in_cpuinfo(t), 2);
        assert_eq!(cpu_model_from_cpuinfo("nothing here"), None);
    }

    #[test]
    fn the_affinity_mask_counts_ranges_and_singles() {
        assert_eq!(
            allowed_cpus("Name:\tx\nCpus_allowed_list:\t0-3,8,10-11\n"),
            Some(7)
        );
        assert_eq!(allowed_cpus("Cpus_allowed_list:\t0-21\n"), Some(22));
        assert_eq!(
            allowed_cpus("Cpus_allowed_list:\t5\n"),
            Some(1),
            "a taskset to one core"
        );
        assert_eq!(allowed_cpus("no such line"), None);
    }

    #[test]
    fn the_pinning_is_kept_as_a_list() {
        assert_eq!(
            allowed_list("Cpus_allowed_list:\t0-3,8\n").as_deref(),
            Some("0-3,8")
        );
        assert_eq!(allowed_list("x"), None);
    }

    #[test]
    fn it_waits_for_the_load_to_fall_and_returns_the_load_it_started_at() {
        use std::time::Duration;
        let mut loads = vec![3.0, 2.0, 0.4].into_iter();
        let mut slept = 0;
        let got = wait_until_idle(
            || loads.next(),
            |_| slept += 1,
            0.5,
            Duration::from_secs(900),
            Duration::from_secs(15),
        );
        assert_eq!(got, Ok(0.4));
        assert_eq!(slept, 2);
    }

    #[test]
    fn it_gives_up_after_the_timeout_naming_the_load() {
        use std::time::Duration;
        let mut slept = 0;
        let e = wait_until_idle(
            || Some(2.5),
            |_| slept += 1,
            0.5,
            Duration::from_secs(60),
            Duration::from_secs(15),
        )
        .unwrap_err();
        assert!(
            e.contains("not idle") && e.contains("2.50") && e.contains("0.5"),
            "{e}"
        );
        assert_eq!(slept, 4);
        let e = wait_until_idle(
            || None,
            |_| {},
            0.5,
            Duration::from_secs(60),
            Duration::from_secs(15),
        )
        .unwrap_err();
        assert!(e.contains("cannot read"), "{e}");
    }

    #[test]
    fn it_does_not_wait_on_an_idle_machine() {
        use std::time::Duration;
        let got = wait_until_idle(
            || Some(0.1),
            |_| panic!("no sleep needed"),
            0.5,
            Duration::from_secs(60),
            Duration::from_secs(15),
        );
        assert_eq!(got, Ok(0.1));
    }

    #[test]
    fn the_one_minute_load_average() {
        assert_eq!(load1("0.42 0.30 0.20 1/512 12345\n"), Some(0.42));
        assert_eq!(load1(""), None);
    }
}
