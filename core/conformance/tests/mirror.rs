//! The fake mirror, observed through its HTTP interface only.

use conformance::mirror::{fake, Config, Mirror};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// A raw HTTP/1.1 request. A connection cut short yields whatever arrived.
fn request(m: &Mirror, method: &str, path: &str, headers: &[(&str, &str)]) -> Reply {
    let mut s = TcpStream::connect(m.addr()).unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {}\r\n", m.addr());
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("Connection: close\r\n\r\n");
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a response head");
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut lines = head.lines();
    let status = lines
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    Reply {
        status,
        headers,
        body: raw[split + 4..].to_vec(),
    }
}

fn get(m: &Mirror, path: &str) -> Reply {
    request(m, "GET", path, &[])
}

fn get_range(m: &Mirror, path: &str, range: &str) -> Reply {
    request(m, "GET", path, &[("Range", range)])
}

fn write_case(cases: &Path, id: &str, mirror: &str) {
    let dir = cases.join("models");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{id}.json")),
        format!(
            r#"{{"id":"{id}","spec":"x","since":"1.0","op":"download","options":{{"model":"tiny"}},"mirror":{mirror},"expect":{{"ok":true}}}}"#
        ),
    )
    .unwrap();
}

struct Rig {
    _dir: tempfile::TempDir,
    tree: fake::Fake,
    mirror: Mirror,
}

impl Rig {
    fn new() -> Rig {
        Rig::with_cases(&[])
    }

    /// A mirror over a fake tree, with one case file per `(id, mirror block)`.
    fn with_cases(cases: &[(&str, &str)]) -> Rig {
        Rig::configured(cases, |_| {})
    }

    fn configured(cases: &[(&str, &str)], tweak: impl FnOnce(&mut Config)) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let tree = fake::write(dir.path()).unwrap();
        for (id, block) in cases {
            write_case(&tree.cases_dir, id, block);
        }
        let mut config = Config::new(&tree.registry, &tree.models_dir);
        config.cases_dir = Some(tree.cases_dir.clone());
        config.core_dir = Some(tree.core_dir.clone());
        config.slow_chunk = 1024;
        config.slow_delay_ms = 20;
        tweak(&mut config);
        let mirror = Mirror::start(config).unwrap();
        Rig {
            _dir: dir,
            tree,
            mirror,
        }
    }

    fn model_path(&self, prefix: &str) -> String {
        let m = &self.tree.models[0];
        format!("{prefix}/{}/resolve/{}/{}", m.repo, m.revision, m.file)
    }

    fn model_bytes(&self) -> &[u8] {
        &self.tree.models[0].bytes
    }
}

#[test]
fn serves_a_registry_file_at_repo_resolve_revision_file() {
    let rig = Rig::new();
    let r = get(&rig.mirror, &rig.model_path(""));
    assert_eq!(r.status, 200);
    assert_eq!(r.body, rig.model_bytes());
    assert_eq!(
        r.header("content-length"),
        Some(rig.model_bytes().len().to_string().as_str())
    );
    assert_eq!(r.header("accept-ranges"), Some("bytes"));
}

#[test]
fn a_file_the_registry_does_not_list_is_404() {
    let rig = Rig::new();
    let m = &rig.tree.models[0];
    for path in [
        format!("/{}/resolve/{}/ggml-nope.bin", m.repo, m.revision),
        format!("/{}/resolve/wrong-revision/{}", m.repo, m.file),
        format!("/other/repo/resolve/{}/{}", m.revision, m.file),
        "/".to_string(),
    ] {
        assert_eq!(get(&rig.mirror, &path).status, 404, "{path}");
    }
}

#[test]
fn a_registry_file_missing_from_the_cache_is_404() {
    let rig = Rig::new();
    std::fs::remove_file(rig.tree.models_dir.join(&rig.tree.models[0].file)).unwrap();
    assert_eq!(get(&rig.mirror, &rig.model_path("")).status, 404);
}

#[test]
fn an_open_ended_range_answers_206_with_content_range() {
    let rig = Rig::new();
    let r = get_range(&rig.mirror, &rig.model_path(""), "bytes=1000-");
    let total = rig.model_bytes().len();
    assert_eq!(r.status, 206);
    assert_eq!(
        r.header("content-range"),
        Some(format!("bytes 1000-{}/{total}", total - 1).as_str())
    );
    assert_eq!(r.body, &rig.model_bytes()[1000..]);
}

#[test]
fn a_closed_range_answers_exactly_those_bytes() {
    let rig = Rig::new();
    let r = get_range(&rig.mirror, &rig.model_path(""), "bytes=10-19");
    assert_eq!(r.status, 206);
    assert_eq!(r.body, &rig.model_bytes()[10..20]);
    assert_eq!(r.header("content-length"), Some("10"));
}

#[test]
fn a_range_past_the_end_is_416() {
    let rig = Rig::new();
    let total = rig.model_bytes().len();
    let r = get_range(&rig.mirror, &rig.model_path(""), &format!("bytes={total}-"));
    assert_eq!(r.status, 416);
    assert_eq!(
        r.header("content-range"),
        Some(format!("bytes */{total}").as_str())
    );
}

#[test]
fn head_answers_the_size_and_no_body() {
    let rig = Rig::new();
    let r = request(&rig.mirror, "HEAD", &rig.model_path(""), &[]);
    assert_eq!(r.status, 200);
    assert_eq!(
        r.header("content-length"),
        Some(rig.model_bytes().len().to_string().as_str())
    );
    assert!(r.body.is_empty());
}

#[test]
fn the_request_log_records_each_request_for_fetch_counts_and_resumes() {
    let rig = Rig::new();
    get(&rig.mirror, &rig.model_path(""));
    get_range(&rig.mirror, &rig.model_path(""), "bytes=5-");
    get(&rig.mirror, "/nope");
    let log = rig.mirror.log();
    assert_eq!(log.len(), 3);
    assert_eq!(log[0]["method"], "GET");
    assert_eq!(log[0]["status"], 200);
    assert!(log[0]["range"].is_null());
    assert_eq!(log[0]["sent"], rig.model_bytes().len());
    assert_eq!(log[1]["status"], 206);
    assert_eq!(log[1]["range"], "bytes=5-");
    assert_eq!(log[2]["status"], 404);
    assert_eq!(log[0]["seq"], 0);
    assert_eq!(log[2]["seq"], 2);
    // The same lines over HTTP, for a driver in another language.
    let over_http = get(&rig.mirror, "/_log");
    let lines: Vec<&str> = std::str::from_utf8(&over_http.body)
        .unwrap()
        .lines()
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(lines[1]).unwrap(),
        log[1]
    );
}

// ---- faults: selected by a `/case/<id>` prefix on the base URL ----

#[test]
fn without_a_case_prefix_no_fault_applies() {
    let rig = Rig::with_cases(&[("c_404", r#"{"status_404":true}"#)]);
    assert_eq!(get(&rig.mirror, &rig.model_path("")).status, 200);
}

#[test]
fn an_unknown_case_is_404_not_a_silent_fault_free_run() {
    let rig = Rig::new();
    assert_eq!(get(&rig.mirror, &rig.model_path("/case/nope")).status, 404);
}

#[test]
fn status_404_fails_the_case_s_file_requests_only() {
    let rig = Rig::with_cases(&[("c_404", r#"{"status_404":true}"#)]);
    assert_eq!(get(&rig.mirror, &rig.model_path("/case/c_404")).status, 404);
    let head = request(&rig.mirror, "HEAD", &rig.model_path("/case/c_404"), &[]);
    assert_eq!(head.status, 404);
    assert_eq!(get(&rig.mirror, &rig.model_path("")).status, 200);
}

#[test]
fn ignore_range_answers_200_with_the_whole_file() {
    let rig = Rig::with_cases(&[("c_ign", r#"{"ignore_range":true}"#)]);
    let r = get_range(&rig.mirror, &rig.model_path("/case/c_ign"), "bytes=100-");
    assert_eq!(r.status, 200);
    assert!(r.header("content-range").is_none());
    assert_eq!(r.body, rig.model_bytes());
}

#[test]
fn corrupt_byte_flips_that_absolute_offset_in_whole_and_ranged_replies() {
    let rig = Rig::with_cases(&[("c_corrupt", r#"{"corrupt_byte":500}"#)]);
    let mut want = rig.model_bytes().to_vec();
    want[500] ^= 0xff;
    let whole = get(&rig.mirror, &rig.model_path("/case/c_corrupt"));
    assert_eq!(whole.status, 200);
    assert_eq!(whole.body, want);
    let ranged = get_range(
        &rig.mirror,
        &rig.model_path("/case/c_corrupt"),
        "bytes=400-",
    );
    assert_eq!(ranged.body, &want[400..]);
    let after = get_range(
        &rig.mirror,
        &rig.model_path("/case/c_corrupt"),
        "bytes=501-",
    );
    assert_eq!(after.body, &rig.model_bytes()[501..]);
}

#[test]
fn truncate_after_cuts_the_transfer_short_of_its_content_length() {
    let rig = Rig::with_cases(&[("c_cut", r#"{"truncate_after":1000}"#)]);
    let r = get(&rig.mirror, &rig.model_path("/case/c_cut"));
    // The head promises the whole file; only the first 1000 bytes arrive.
    assert_eq!(
        r.header("content-length"),
        Some(rig.model_bytes().len().to_string().as_str())
    );
    assert_eq!(r.body, &rig.model_bytes()[..1000]);
    let log = rig.mirror.log();
    assert_eq!(log[0]["sent"], 1000);
}

#[test]
fn a_resume_from_the_truncation_point_is_served_whole() {
    let rig = Rig::with_cases(&[("c_cut", r#"{"truncate_after":1000}"#)]);
    let r = get_range(&rig.mirror, &rig.model_path("/case/c_cut"), "bytes=1000-");
    assert_eq!(r.status, 206);
    assert_eq!(r.body, &rig.model_bytes()[1000..]);
    // A resume from before the cut is cut at the same absolute offset.
    let r = get_range(&rig.mirror, &rig.model_path("/case/c_cut"), "bytes=400-");
    assert_eq!(r.body, &rig.model_bytes()[400..1000]);
}

#[test]
fn slow_paces_the_body_in_chunks() {
    let rig = Rig::with_cases(&[("c_slow", r#"{"slow":true}"#)]);
    let started = std::time::Instant::now();
    let r = get(&rig.mirror, &rig.model_path("/case/c_slow"));
    // 64 KiB in 1 KiB chunks, 20 ms apart (the rig's settings): at least a second.
    assert_eq!(r.body, rig.model_bytes());
    assert!(started.elapsed() >= std::time::Duration::from_millis(1000));
}

#[test]
fn the_log_carries_the_case_and_can_be_read_per_case() {
    let rig = Rig::with_cases(&[("c_ign", r#"{"ignore_range":true}"#)]);
    get(&rig.mirror, &rig.model_path(""));
    get_range(&rig.mirror, &rig.model_path("/case/c_ign"), "bytes=1-");
    let log = rig.mirror.log();
    assert!(log[0]["case"].is_null());
    assert_eq!(log[1]["case"], "c_ign");
    assert_eq!(log[1]["status"], 200);
    assert_eq!(log[1]["note"], "ignore_range");
    let only = get(&rig.mirror, "/_log/c_ign");
    assert_eq!(std::str::from_utf8(&only.body).unwrap().lines().count(), 1);
}

// ---- core releases ----

#[test]
fn serves_a_core_release_asset_like_github_releases() {
    let rig = Rig::new();
    let c = &rig.tree.core;
    let path = format!(
        "/sussurrante/whisper/releases/download/{}/{}",
        c.tag, c.asset
    );
    let r = get(&rig.mirror, &path);
    assert_eq!(r.status, 200);
    assert_eq!(r.body, c.bytes);
    assert_eq!(
        get(
            &rig.mirror,
            "/sussurrante/whisper/releases/download/core-v9/x"
        )
        .status,
        404
    );
    assert_eq!(
        get(
            &rig.mirror,
            &format!("/s/w/releases/download/../{}", c.asset)
        )
        .status,
        404
    );
}

#[test]
fn core_assets_take_the_same_faults() {
    let rig = Rig::with_cases(&[
        ("c_corrupt", r#"{"corrupt_byte":7}"#),
        ("c_404", r#"{"status_404":true}"#),
    ]);
    let c = &rig.tree.core;
    let path = |p: &str| {
        format!(
            "{p}/sussurrante/whisper/releases/download/{}/{}",
            c.tag, c.asset
        )
    };
    let mut want = c.bytes.clone();
    want[7] ^= 0xff;
    assert_eq!(get(&rig.mirror, &path("/case/c_corrupt")).body, want);
    assert_eq!(get(&rig.mirror, &path("/case/c_404")).status, 404);
}

// ---- robustness and log fidelity ----

fn wait_for_log(m: &Mirror, n: usize) -> Vec<serde_json::Value> {
    for _ in 0..100 {
        let log = m.log();
        if log.len() >= n {
            return log;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("the log never reached {n} entries: {:?}", m.log());
}

#[test]
fn a_download_the_client_abandons_mid_body_is_still_logged() {
    let rig = Rig::with_cases(&[("c_slow", r#"{"slow":true}"#)]);
    let mut s = TcpStream::connect(rig.mirror.addr()).unwrap();
    let path = rig.model_path("/case/c_slow");
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut buf = [0u8; 2048];
    s.read_exact(&mut buf).unwrap();
    drop(s);
    let log = wait_for_log(&rig.mirror, 1);
    // The entry is final once the handler notices the closed socket.
    for _ in 0..100 {
        if rig.mirror.log()[0]["note"] == "client_closed" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let entry = &rig.mirror.log()[0];
    assert_eq!(log[0]["case"], "c_slow");
    assert_eq!(entry["note"], "client_closed");
    assert!(entry["sent"].as_u64().unwrap() < rig.model_bytes().len() as u64);
    assert_eq!(entry["status"], 200);
}

#[test]
fn the_log_says_whether_an_authorization_header_was_sent() {
    let rig = Rig::new();
    get(&rig.mirror, &rig.model_path(""));
    request(
        &rig.mirror,
        "GET",
        &rig.model_path(""),
        &[("Authorization", "Bearer t")],
    );
    let log = rig.mirror.log();
    assert_eq!(log[0]["auth"], false);
    assert_eq!(log[1]["auth"], true);
}

#[test]
fn an_idle_connection_is_closed_after_the_read_timeout() {
    let rig = Rig::configured(&[], |c| c.read_timeout_ms = 200);
    let mut s = TcpStream::connect(rig.mirror.addr()).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    let started = std::time::Instant::now();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    assert!(started.elapsed() < std::time::Duration::from_secs(3));
}

#[test]
fn connections_beyond_the_cap_get_503() {
    let rig = Rig::configured(&[], |c| c.max_connections = 2);
    let _a = TcpStream::connect(rig.mirror.addr()).unwrap();
    let _b = TcpStream::connect(rig.mirror.addr()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(get(&rig.mirror, &rig.model_path("")).status, 503);
}
