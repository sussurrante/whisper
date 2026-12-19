//! Available cores (CONTEXT.md): min(affinity, cgroup v2 `cpu.max` or v1 CFS quota rounded
//! down), at least 1. Tested against a fake `/proc` and `/sys` tree.
use std::fs;
use std::path::Path;
use sussurrante_whisper_core::cores::available_cores_in;

fn put(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn v2(root: &Path, group: &str, cpu_max: &str) {
    put(root, "proc/self/cgroup", &format!("0::{group}\n"));
    put(
        root,
        &format!("sys/fs/cgroup{}/cpu.max", group.trim_end_matches('/')),
        cpu_max,
    );
}

#[test]
fn without_cgroup_files_it_is_the_affinity_count() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(available_cores_in(d.path(), 22), 22);
}

#[test]
fn a_v2_quota_is_rounded_down() {
    let d = tempfile::tempdir().unwrap();
    v2(d.path(), "/job", "250000 100000\n");
    assert_eq!(available_cores_in(d.path(), 22), 2);
}

#[test]
fn a_v2_max_quota_leaves_the_affinity_count() {
    let d = tempfile::tempdir().unwrap();
    v2(d.path(), "/job", "max 100000\n");
    assert_eq!(available_cores_in(d.path(), 8), 8);
}

#[test]
fn a_quota_above_the_affinity_does_not_raise_it() {
    let d = tempfile::tempdir().unwrap();
    v2(d.path(), "/job", "1600000 100000\n");
    assert_eq!(available_cores_in(d.path(), 4), 4);
}

#[test]
fn a_fractional_quota_still_leaves_one_core() {
    let d = tempfile::tempdir().unwrap();
    v2(d.path(), "/job", "50000 100000\n");
    assert_eq!(available_cores_in(d.path(), 8), 1);
}

#[test]
fn the_tightest_ancestor_quota_wins() {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), "proc/self/cgroup", "0::/a/b\n");
    put(d.path(), "sys/fs/cgroup/a/b/cpu.max", "max 100000\n");
    put(d.path(), "sys/fs/cgroup/a/cpu.max", "300000 100000\n");
    assert_eq!(available_cores_in(d.path(), 22), 3);
}

#[test]
fn a_container_root_cgroup_is_read_at_the_mount_root() {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), "proc/self/cgroup", "0::/\n");
    put(d.path(), "sys/fs/cgroup/cpu.max", "200000 100000\n");
    assert_eq!(available_cores_in(d.path(), 22), 2);
}

#[test]
fn a_v1_cfs_quota_is_rounded_down() {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), "proc/self/cgroup", "4:cpu,cpuacct:/job\n");
    put(
        d.path(),
        "sys/fs/cgroup/cpu,cpuacct/job/cpu.cfs_quota_us",
        "350000\n",
    );
    put(
        d.path(),
        "sys/fs/cgroup/cpu,cpuacct/job/cpu.cfs_period_us",
        "100000\n",
    );
    assert_eq!(available_cores_in(d.path(), 22), 3);
}

#[test]
fn a_v1_quota_of_minus_one_is_unlimited() {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), "proc/self/cgroup", "4:cpu,cpuacct:/job\n");
    put(
        d.path(),
        "sys/fs/cgroup/cpu,cpuacct/job/cpu.cfs_quota_us",
        "-1\n",
    );
    put(
        d.path(),
        "sys/fs/cgroup/cpu,cpuacct/job/cpu.cfs_period_us",
        "100000\n",
    );
    assert_eq!(available_cores_in(d.path(), 6), 6);
}

#[test]
fn unreadable_or_garbled_files_are_ignored() {
    let d = tempfile::tempdir().unwrap();
    v2(d.path(), "/job", "banana\n");
    assert_eq!(available_cores_in(d.path(), 5), 5);
    assert_eq!(available_cores_in(d.path(), 0), 1);
}

#[test]
fn the_real_machine_has_at_least_one() {
    assert!(sussurrante_whisper_core::available_cores() >= 1);
}
