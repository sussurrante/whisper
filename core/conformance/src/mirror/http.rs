use serde_json::{json, Value};
use std::io::Seek;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the mirror serves and how.
pub struct Config {
    /// `registry.json`-shaped file: which `(repo, revision, file)` triples exist.
    pub registry: PathBuf,
    /// Where the files are: `<models_dir>/<file>` (the layout `cargo xtask core fetch` writes).
    pub models_dir: PathBuf,
    /// Conformance cases, searched as `<dir>/<group>/<id>.json` for a case's `mirror` faults.
    pub cases_dir: Option<PathBuf>,
    /// Core release assets: `<dir>/<tag>/<asset>`.
    pub core_dir: Option<PathBuf>,
    /// The `slow` fault sends this many bytes, then sleeps.
    pub slow_chunk: usize,
    pub slow_delay_ms: u64,
    /// Address to listen on; port 0 picks a free one.
    pub bind: String,
    /// Also append every log line to this file.
    pub log_file: Option<PathBuf>,
    /// An idle connection is closed after this long without a complete request head.
    pub read_timeout_ms: u64,
    /// A client that stops reading is dropped after this long.
    pub write_timeout_ms: u64,
    /// At most this many connections are handled at once; the rest get 503.
    pub max_connections: usize,
}

impl Config {
    pub fn new(registry: &Path, models_dir: &Path) -> Config {
        Config {
            registry: registry.to_path_buf(),
            models_dir: models_dir.to_path_buf(),
            cases_dir: None,
            core_dir: None,
            slow_chunk: 16 * 1024,
            slow_delay_ms: 50,
            bind: "127.0.0.1:0".to_string(),
            log_file: None,
            read_timeout_ms: 10_000,
            write_timeout_ms: 30_000,
            max_connections: 64,
        }
    }
}

#[derive(Default, Clone)]
struct Faults {
    truncate_after: Option<u64>,
    corrupt_byte: Option<u64>,
    ignore_range: bool,
    status_404: bool,
    slow: bool,
}

impl Faults {
    fn from_case(mirror: &Value) -> Faults {
        Faults {
            truncate_after: mirror["truncate_after"].as_u64(),
            corrupt_byte: mirror["corrupt_byte"].as_u64(),
            ignore_range: mirror["ignore_range"].as_bool().unwrap_or(false),
            status_404: mirror["status_404"].as_bool().unwrap_or(false),
            slow: mirror["slow"].as_bool().unwrap_or(false),
        }
    }
}

struct State {
    config: Config,
    /// `(repo, revision, file)` of every registry model.
    triples: Vec<(String, String, String)>,
    log: Mutex<Vec<Value>>,
    active: AtomicUsize,
}

pub struct Mirror {
    addr: SocketAddr,
    state: Arc<State>,
}

impl Mirror {
    /// Bind and serve on background threads for the life of the process.
    pub fn start(config: Config) -> Result<Mirror, String> {
        let text = std::fs::read_to_string(&config.registry)
            .map_err(|e| format!("{}: {e}", config.registry.display()))?;
        let registry: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let mut triples = Vec::new();
        for m in registry["models"]
            .as_array()
            .ok_or("registry has no models")?
        {
            let s = &m["source"];
            match (
                s["repo"].as_str(),
                s["revision"].as_str(),
                s["file"].as_str(),
            ) {
                (Some(r), Some(v), Some(f)) => {
                    triples.push((r.to_string(), v.to_string(), f.to_string()))
                }
                _ => return Err("malformed registry entry".into()),
            }
        }
        let listener = TcpListener::bind(&config.bind).map_err(|e| format!("bind: {e}"))?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let state = Arc::new(State {
            config,
            triples,
            log: Mutex::new(Vec::new()),
            active: AtomicUsize::new(0),
        });
        let accept_state = Arc::clone(&state);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let st = Arc::clone(&accept_state);
                if st.active.fetch_add(1, Ordering::SeqCst) >= st.config.max_connections {
                    st.active.fetch_sub(1, Ordering::SeqCst);
                    let _ = stream.write_all(&head(
                        503,
                        "Service Unavailable",
                        &[("Content-Length", "0".into())],
                    ));
                    continue;
                }
                std::thread::spawn(move || {
                    let _ = handle(stream, &st);
                    st.active.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        Ok(Mirror { addr, state })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The request log so far, one JSON object per request.
    pub fn log(&self) -> Vec<Value> {
        self.state.log.lock().unwrap().clone()
    }

    /// The models served: how many registry files the mirror can actually find on disk.
    pub fn available(&self) -> (usize, usize) {
        let have = self
            .state
            .triples
            .iter()
            .filter(|t| self.state.config.models_dir.join(&t.2).is_file())
            .count();
        (have, self.state.triples.len())
    }
}

struct Request {
    method: String,
    path: String,
    range: Option<String>,
    auth: bool,
}

fn read_request(stream: &mut TcpStream) -> std::io::Result<Request> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut chunk)?;
        if n == 0 || buf.len() > 64 * 1024 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let head = String::from_utf8_lossy(&buf).into_owned();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or("").split_whitespace();
    let method = first.next().unwrap_or("").to_string();
    let path = first.next().unwrap_or("").to_string();
    let mut range = None;
    let mut auth = false;
    for (k, v) in lines.filter_map(|l| l.split_once(':')) {
        if k.trim().eq_ignore_ascii_case("range") {
            range = Some(v.trim().to_string());
        } else if k.trim().eq_ignore_ascii_case("authorization") {
            auth = true;
        }
    }
    Ok(Request {
        method,
        path,
        range,
        auth,
    })
}

enum Target {
    File(PathBuf),
    Log(Option<String>),
    NotFound(&'static str),
}

/// Split a leading `/case/<id>` off the path.
fn split_case(path: &str) -> (Option<String>, &str) {
    if let Some(rest) = path.strip_prefix("/case/") {
        if let Some((id, tail)) = rest.split_once('/') {
            return (Some(id.to_string()), &rest[id.len()..][..tail.len() + 1]);
        }
    }
    (None, path)
}

fn safe(segment: &str) -> bool {
    !segment.is_empty() && segment != "." && segment != ".." && !segment.contains(['\\', '\0'])
}

fn route(st: &State, path: &str) -> Target {
    let path = path.split('?').next().unwrap_or("");
    if path == "/_log" {
        return Target::Log(None);
    }
    if let Some(case) = path.strip_prefix("/_log/") {
        return Target::Log(Some(case.to_string()));
    }
    let segs: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    if segs.len() >= 5 && segs[2] == "resolve" {
        let repo = format!("{}/{}", segs[0], segs[1]);
        let file = segs[4..].join("/");
        let hit = st
            .triples
            .iter()
            .any(|t| t.0 == repo && t.1 == segs[3] && t.2 == file);
        if !hit {
            return Target::NotFound("not in the registry");
        }
        if !safe(&file) {
            return Target::NotFound("bad file name");
        }
        let p = st.config.models_dir.join(&file);
        return if p.is_file() {
            Target::File(p)
        } else {
            Target::NotFound("registry file missing from the model cache")
        };
    }
    if segs.len() == 6 && segs[2] == "releases" && segs[3] == "download" {
        let (Some(dir), true, true) = (&st.config.core_dir, safe(segs[4]), safe(segs[5])) else {
            return Target::NotFound("no core release directory");
        };
        let p = dir.join(segs[4]).join(segs[5]);
        return if p.is_file() {
            Target::File(p)
        } else {
            Target::NotFound("no such core release asset")
        };
    }
    Target::NotFound("no such route")
}

fn find_case(cases_dir: &Path, id: &str) -> Option<Value> {
    if !safe(id) {
        return None;
    }
    for group in std::fs::read_dir(cases_dir).ok()?.flatten() {
        let p = group.path().join(format!("{id}.json"));
        if let Ok(text) = std::fs::read_to_string(p) {
            return serde_json::from_str(&text).ok();
        }
    }
    None
}

fn head(status: u16, reason: &str, extra: &[(&str, String)]) -> Vec<u8> {
    let mut h = format!("HTTP/1.1 {status} {reason}\r\nConnection: close\r\n");
    for (k, v) in extra {
        h.push_str(&format!("{k}: {v}\r\n"));
    }
    h.push_str("\r\n");
    h.into_bytes()
}

fn parse_range(spec: &str, total: u64) -> Option<(u64, u64)> {
    let r = spec.trim().strip_prefix("bytes=")?;
    let (a, b) = r.split_once('-')?;
    let start: u64 = a.parse().ok()?;
    let end: u64 = if b.is_empty() {
        total.checked_sub(1)?
    } else {
        b.parse::<u64>().ok()?.min(total.checked_sub(1)?)
    };
    (start <= end).then_some((start, end))
}

/// Append the log entry for a request whose head has been written; returns its index.
fn log_begin(
    st: &State,
    req: &Request,
    case: &Option<String>,
    path: &str,
    status: u16,
    note: &str,
) -> usize {
    let mut log = st.log.lock().unwrap();
    let idx = log.len();
    log.push(json!({
        "seq": idx,
        "case": case,
        "method": req.method,
        "path": path,
        "range": req.range,
        "auth": req.auth,
        "status": status,
        "sent": 0,
        "note": note,
    }));
    idx
}

/// Record how many body bytes went out, and a note; also append the final line to `--log`.
fn log_finish(st: &State, idx: usize, sent: u64, note: Option<&str>) {
    let mut log = st.log.lock().unwrap();
    log[idx]["sent"] = json!(sent);
    if let Some(n) = note {
        log[idx]["note"] = json!(n);
    }
    if let Some(f) = &st.config.log_file {
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(f)
        {
            let _ = writeln!(file, "{}", log[idx]);
        }
    }
}

fn handle(mut stream: TcpStream, st: &State) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_millis(st.config.read_timeout_ms)))?;
    stream.set_write_timeout(Some(Duration::from_millis(st.config.write_timeout_ms)))?;
    let req = read_request(&mut stream)?;
    let (case, path) = split_case(&req.path);
    let mut faults = Faults::default();
    let mut case_error = None;
    if let Some(id) = &case {
        match st
            .config
            .cases_dir
            .as_deref()
            .and_then(|d| find_case(d, id))
        {
            Some(c) => faults = Faults::from_case(&c["mirror"]),
            None => case_error = Some(format!("unknown case '{id}'")),
        }
    }
    let is_head = req.method == "HEAD";
    // A short reply: log it once its head is out, then finish it.
    let mut short = |stream: &mut TcpStream,
                     status: u16,
                     reason: &str,
                     headers: &[(&str, String)],
                     body: &[u8],
                     note: &str| {
        let r = stream.write_all(&head(status, reason, headers));
        let idx = log_begin(st, &req, &case, path, status, note);
        let r = r.and_then(|_| stream.write_all(body));
        log_finish(
            st,
            idx,
            if r.is_ok() { body.len() as u64 } else { 0 },
            r.is_err().then_some("client_closed"),
        );
        r
    };
    match (case_error, route(st, path)) {
        (Some(e), _) => {
            let body = e.into_bytes();
            short(
                &mut stream,
                404,
                "Not Found",
                &[("Content-Length", body.len().to_string())],
                &body,
                "unknown case",
            )
        }
        (None, Target::Log(only)) => {
            let lines: Vec<String> = st
                .log
                .lock()
                .unwrap()
                .iter()
                .filter(|l| only.as_ref().is_none_or(|c| l["case"] == c.as_str()))
                .map(|l| l.to_string())
                .collect();
            let body = lines
                .iter()
                .map(|l| format!("{l}\n"))
                .collect::<String>()
                .into_bytes();
            stream.write_all(&head(
                200,
                "OK",
                &[("Content-Length", body.len().to_string())],
            ))?;
            stream.write_all(&body)
        }
        (None, Target::NotFound(why)) => short(
            &mut stream,
            404,
            "Not Found",
            &[("Content-Length", "0".into())],
            b"",
            why,
        ),
        (None, Target::File(_)) if faults.status_404 => short(
            &mut stream,
            404,
            "Not Found",
            &[("Content-Length", "0".into())],
            b"",
            "status_404",
        ),
        (None, Target::File(p)) => {
            serve_file(&mut stream, st, &p, &req, &case, path, is_head, &faults)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn serve_file(
    stream: &mut TcpStream,
    st: &State,
    path: &Path,
    req: &Request,
    case: &Option<String>,
    url_path: &str,
    is_head: bool,
    faults: &Faults,
) -> std::io::Result<()> {
    let mut file = std::fs::File::open(path)?;
    let total = file.metadata()?.len();
    let mut start = 0u64;
    let mut end = total.saturating_sub(1);
    let mut status = 200u16;
    let mut headers = vec![("Accept-Ranges", "bytes".to_string())];
    let mut note = "";
    if let (Some(spec), false) = (&req.range, faults.ignore_range) {
        match parse_range(spec, total) {
            Some((a, b)) if a < total => {
                start = a;
                end = b;
                status = 206;
                headers.push(("Content-Range", format!("bytes {a}-{b}/{total}")));
            }
            _ => {
                let r = stream.write_all(&head(
                    416,
                    "Range Not Satisfiable",
                    &[
                        ("Content-Range", format!("bytes */{total}")),
                        ("Content-Length", "0".into()),
                    ],
                ));
                let idx = log_begin(st, req, case, url_path, 416, "range not satisfiable");
                log_finish(st, idx, 0, r.is_err().then_some("client_closed"));
                return r;
            }
        }
    } else if req.range.is_some() {
        note = "ignore_range";
    }
    let len = if total == 0 { 0 } else { end - start + 1 };
    headers.push(("Content-Length", len.to_string()));
    let reason = if status == 206 {
        "Partial Content"
    } else {
        "OK"
    };
    let r = stream.write_all(&head(status, reason, &headers));
    let idx = log_begin(st, req, case, url_path, status, note);
    if r.is_err() || is_head || len == 0 {
        log_finish(st, idx, 0, r.is_err().then_some("client_closed"));
        return r;
    }
    let mut sent = 0u64;
    let result = file
        .seek(std::io::SeekFrom::Start(start))
        .and_then(|_| stream_body(stream, st, &mut file, start, len, faults, &mut sent));
    log_finish(st, idx, sent, result.is_err().then_some("client_closed"));
    result
}

/// Stream `len` bytes of `file` (already positioned at absolute offset `start`), applying the
/// byte faults, without holding the file in memory. `sent` counts bytes actually written.
fn stream_body(
    stream: &mut TcpStream,
    st: &State,
    file: &mut std::fs::File,
    start: u64,
    len: u64,
    faults: &Faults,
    sent: &mut u64,
) -> std::io::Result<()> {
    // Cut at an absolute offset; a request that starts at or after it is untouched.
    let mut limit = len;
    if let Some(at) = faults.truncate_after {
        if start < at && at - start < len {
            limit = at - start;
        }
    }
    let chunk = if faults.slow {
        st.config.slow_chunk.max(1)
    } else {
        64 * 1024
    };
    let mut reader = file.take(limit);
    let mut buf = vec![0u8; chunk];
    let mut offset = start;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        if let Some(at) = faults.corrupt_byte {
            if at >= offset && at - offset < n as u64 {
                buf[(at - offset) as usize] ^= 0xff;
            }
        }
        stream.write_all(&buf[..n])?;
        *sent += n as u64;
        offset += n as u64;
        if faults.slow {
            stream.flush()?;
            std::thread::sleep(Duration::from_millis(st.config.slow_delay_ms));
        }
    }
}
