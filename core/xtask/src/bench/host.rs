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
    fn the_one_minute_load_average() {
        assert_eq!(load1("0.42 0.30 0.20 1/512 12345\n"), Some(0.42));
        assert_eq!(load1(""), None);
    }
}
