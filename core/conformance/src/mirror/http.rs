use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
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
        });
        let accept_state = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let st = Arc::clone(&accept_state);
                std::thread::spawn(move || {
                    let _ = handle(stream, &st);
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
    let range = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("range"))
        .map(|(_, v)| v.trim().to_string());
    Ok(Request {
        method,
        path,
        range,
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

fn handle(mut stream: TcpStream, st: &State) -> std::io::Result<()> {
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
    let (status, sent, note) = match (case_error, route(st, path)) {
        (Some(e), _) => {
            let body = e.into_bytes();
            stream.write_all(&head(
                404,
                "Not Found",
                &[("Content-Length", body.len().to_string())],
            ))?;
            stream.write_all(&body)?;
            (404u16, body.len() as u64, "unknown case")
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
            stream.write_all(&body)?;
            return Ok(());
        }
        (None, Target::NotFound(why)) => {
            stream.write_all(&head(404, "Not Found", &[("Content-Length", "0".into())]))?;
            (404, 0, why)
        }
        (None, Target::File(_)) if faults.status_404 => {
            stream.write_all(&head(404, "Not Found", &[("Content-Length", "0".into())]))?;
            (404, 0, "status_404")
        }
        (None, Target::File(p)) => serve_file(&mut stream, st, &p, &req, is_head, &faults)?,
    };
    let _ = stream.flush();
    let mut log = st.log.lock().unwrap();
    let mut line = json!({
        "seq": log.len(),
        "case": case,
        "method": req.method,
        "path": path,
        "range": req.range,
        "status": status,
        "sent": sent,
        "note": note,
    });
    if let Some(f) = &st.config.log_file {
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(f)
        {
            let _ = writeln!(file, "{line}");
        }
    }
    line["seq"] = json!(log.len());
    log.push(line);
    Ok(())
}

fn serve_file(
    stream: &mut TcpStream,
    st: &State,
    path: &Path,
    req: &Request,
    is_head: bool,
    faults: &Faults,
) -> std::io::Result<(u16, u64, &'static str)> {
    let data = std::fs::read(path)?;
    let total = data.len() as u64;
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
                stream.write_all(&head(
                    416,
                    "Range Not Satisfiable",
                    &[
                        ("Content-Range", format!("bytes */{total}")),
                        ("Content-Length", "0".into()),
                    ],
                ))?;
                return Ok((416, 0, "range not satisfiable"));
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
    stream.write_all(&head(status, reason, &headers))?;
    if is_head || total == 0 {
        return Ok((status, 0, note));
    }
    let body = data[start as usize..=end as usize].to_vec();
    Ok((status, write_body(stream, st, body, start, faults)?, note))
}

/// Send `body` (which starts at absolute file offset `start`), applying the byte faults.
fn write_body(
    stream: &mut TcpStream,
    st: &State,
    mut body: Vec<u8>,
    start: u64,
    faults: &Faults,
) -> std::io::Result<u64> {
    if let Some(at) = faults.corrupt_byte {
        if at >= start && at - start < body.len() as u64 {
            body[(at - start) as usize] ^= 0xff;
        }
    }
    // Cut at an absolute offset; a request that starts at or after it is untouched.
    if let Some(at) = faults.truncate_after {
        if start < at && at - start < body.len() as u64 {
            body.truncate((at - start) as usize);
        }
    }
    let chunk = if faults.slow {
        st.config.slow_chunk.max(1)
    } else {
        body.len().max(1)
    };
    let mut sent = 0u64;
    for piece in body.chunks(chunk) {
        stream.write_all(piece)?;
        sent += piece.len() as u64;
        if faults.slow {
            stream.flush()?;
            std::thread::sleep(Duration::from_millis(st.config.slow_delay_ms));
        }
    }
    Ok(sent)
}
