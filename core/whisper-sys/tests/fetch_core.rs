//! The download of the prebuilt core (ADR 0006), driven against a local server.
#[path = "../fetch_core.rs"]
mod fetch_core;

use fetch_core::{fetch, Request};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

const TARGET: &str = "linux-x86_64-v3";
const ASSET: &str = "sussurrante-whisper-core-1.0.0-linux-x86_64-v3-static.tar.gz";

fn hex(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn archive(object: &[u8]) -> Vec<u8> {
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut b = tar::Builder::new(gz);
    for (name, bytes) in [("LICENSE", &b"l"[..]), ("libwsp_engine.a", object)] {
        let mut h = tar::Header::new_gnu();
        h.set_size(bytes.len() as u64);
        h.set_mode(0o644);
        b.append_data(&mut h, name, bytes).unwrap();
    }
    b.into_inner().unwrap().finish().unwrap()
}

fn pin(bytes: &[u8], sha: &str, object: &[u8]) -> String {
    serde_json::json!({
        "schema": 1, "core_version": "1.0.0", "tag": "core-v1.0.0", "repository": "o/r",
        "targets": { TARGET: { "static": {
            "asset": ASSET, "sha256": sha, "size": bytes.len(),
            "files": { "libwsp_engine.a": hex(object) } } } }
    })
    .to_string()
}

/// Serves `body` to every request and records the request lines.
fn serve(body: Vec<u8>) -> (String, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(vec![]));
    let log = seen.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut buf = [0; 4096];
            let n = s.read(&mut buf).unwrap();
            let line = String::from_utf8_lossy(&buf[..n])
                .lines()
                .next()
                .unwrap()
                .to_string();
            log.lock().unwrap().push(line);
            write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            let _ = s.write_all(&body);
        }
    });
    (url, seen)
}

fn request<'a>(pin: &'a str, mirror: &'a str, out: &'a std::path::Path) -> Request<'a> {
    Request {
        pin,
        version: "1.0.0",
        target: TARGET,
        mirror: Some(mirror),
        offline: false,
        out,
    }
}

#[test]
fn downloads_the_pinned_static_archive_from_the_mirror() {
    let body = archive(b"object");
    let (url, seen) = serve(body.clone());
    let out = tempfile::tempdir().unwrap();
    let pin = pin(&body, &hex(&body), b"object");
    let dir = fetch(&request(&pin, &url, out.path())).unwrap().unwrap();
    assert_eq!(
        std::fs::read(dir.join("libwsp_engine.a")).unwrap(),
        b"object"
    );
    assert_eq!(
        seen.lock().unwrap()[0],
        format!("GET /o/r/releases/download/core-v1.0.0/{ASSET} HTTP/1.1")
    );
}

#[test]
fn a_wrong_sha256_is_refused_and_nothing_is_unpacked() {
    let body = archive(b"object");
    let (url, _) = serve(body.clone());
    let out = tempfile::tempdir().unwrap();
    let pin = pin(&body, &hex(b"other"), b"object");
    let e = fetch(&request(&pin, &url, out.path())).unwrap_err();
    assert!(e.contains("SHA-256"), "{e}");
    assert!(!out.path().join("libwsp_engine.a").exists());
}

#[test]
fn a_wrong_object_inside_a_right_archive_is_refused() {
    let body = archive(b"object");
    let (url, _) = serve(body.clone());
    let out = tempfile::tempdir().unwrap();
    let pin = pin(&body, &hex(&body), b"another");
    assert!(fetch(&request(&pin, &url, out.path()))
        .unwrap_err()
        .contains("SHA-256"));
}

#[test]
fn offline_downloads_nothing_but_reuses_what_was_verified() {
    let body = archive(b"object");
    let (url, seen) = serve(body.clone());
    let out = tempfile::tempdir().unwrap();
    let pin = pin(&body, &hex(&body), b"object");
    let mut r = request(&pin, &url, out.path());
    r.offline = true;
    assert!(fetch(&r).unwrap().is_none());
    assert!(seen.lock().unwrap().is_empty());
    r.offline = false;
    fetch(&r).unwrap();
    r.offline = true;
    assert!(fetch(&r).unwrap().is_some());
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[test]
fn a_pin_of_another_core_version_or_without_the_target_is_refused() {
    let out = tempfile::tempdir().unwrap();
    let pin = pin(b"x", &hex(b"x"), b"o");
    let mut r = request(&pin, "http://127.0.0.1:9", out.path());
    r.version = "1.0.1";
    assert!(fetch(&r).unwrap_err().contains("1.0.0"));
    r.version = "1.0.0";
    r.target = "macos-arm64";
    assert!(fetch(&r).unwrap_err().contains("macos-arm64"));
}
