#![cfg(feature = "download")]
//! Model download, through the public API, against a local HTTP server that stands in for Hugging
//! Face. The model is the real silero file of the tooling's dev cache (the registry pins its hash),
//! so these tests need `cargo xtask core fetch` and run with `--include-ignored`; the
//! `cargo xtask conformance rust` run covers the same ground against the fake mirror's faults.
mod support;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use support::server::{Reply, Server};
use support::*;
use sussurrante_whisper::{ErrorCategory, Whisper};

const ID: &str = "silero-v6.2.0";

fn path_of(root: &std::path::Path, name: &str) -> std::path::PathBuf {
    root.join("models").join(ID).join(name)
}

fn serving(file: Vec<u8>) -> Server {
    Server::start(move |r| {
        if r.target.ends_with("/ggml-silero-v6.2.0.bin") {
            Reply::file(&file, r.range.as_deref())
        } else {
            Reply::status(404)
        }
    })
}

fn whisper(root: &std::path::Path, server: &Server) -> Whisper {
    // The endpoint is a base URL that may carry a path.
    Whisper::builder()
        .cache_root(root)
        .hf_endpoint(format!("{}/mirror/", server.url()))
        .offline(false)
        .build()
}

#[test]
#[ignore = "needs the dev cache: cargo xtask core fetch"]
fn a_download_lands_verified_under_its_content_pinned_name_and_reports_progress() {
    let root = scratch("dl-fresh");
    let (size, sha) = entry(ID);
    let server = serving(real_silero());
    let last = Arc::new(AtomicU64::new(0));
    let seen = Arc::clone(&last);
    whisper(&root, &server)
        .models()
        .download(ID, move |done, total| {
            assert_eq!(total, Some(size));
            seen.store(done, Ordering::SeqCst);
        })
        .unwrap();
    assert_eq!(last.load(Ordering::SeqCst), size);
    assert_eq!(
        std::fs::metadata(path_of(&root, &format!("{sha}.bin")))
            .unwrap()
            .len(),
        size
    );
    assert!(!path_of(&root, &format!("{sha}.bin.part")).exists());
    let seen = server.requests();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].range, None);
    assert!(
        seen[0]
            .target
            .starts_with("/mirror/ggml-org/whisper-vad/resolve/")
            && seen[0].target.ends_with("/ggml-silero-v6.2.0.bin"),
        "{}",
        seen[0].target
    );
    whisper(&root, &server).models().verify(ID).unwrap();
}

#[test]
#[ignore = "needs the dev cache: cargo xtask core fetch"]
fn a_model_that_is_present_needs_no_network_even_offline() {
    let root = scratch("dl-present");
    let (_, sha) = entry(ID);
    put(&root, ID, &format!("{sha}.bin"), &real_silero());
    let server = serving(vec![]);
    let w = Whisper::builder()
        .cache_root(&root)
        .hf_endpoint(server.url())
        .offline(true)
        .build();
    w.models().download(ID, |_, _| {}).unwrap();
    assert!(server.requests().is_empty());
}

#[test]
fn offline_with_nothing_cached_fails_fast_without_a_request() {
    let root = scratch("dl-offline");
    let server = serving(vec![]);
    let w = Whisper::builder()
        .cache_root(&root)
        .hf_endpoint(server.url())
        .offline(true)
        .build();
    let e = w.models().download(ID, |_, _| {}).unwrap_err();
    assert_eq!(e.category(), ErrorCategory::Offline);
    assert!(server.requests().is_empty());
}

#[test]
#[ignore = "needs the dev cache: cargo xtask core fetch"]
fn a_part_is_resumed_with_a_ranged_request() {
    let root = scratch("dl-resume");
    let (_, sha) = entry(ID);
    let real = real_silero();
    put(&root, ID, &format!("{sha}.bin.part"), &real[..1000]);
    let server = serving(real);
    whisper(&root, &server)
        .models()
        .download(ID, |_, _| {})
        .unwrap();
    let seen = server.requests();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].range.as_deref(), Some("bytes=1000-"));
    whisper(&root, &server).models().verify(ID).unwrap();
}

#[test]
#[ignore = "needs the dev cache: cargo xtask core fetch"]
fn a_server_that_ignores_the_range_makes_the_download_start_again() {
    let root = scratch("dl-restart");
    let (_, sha) = entry(ID);
    let real = real_silero();
    // A stale prefix that is not the file's: appending the whole body behind it would corrupt it.
    put(&root, ID, &format!("{sha}.bin.part"), &vec![7u8; 1000]);
    let server = Server::start({
        let real = real.clone();
        move |_| Reply::ok(real.clone())
    });
    whisper(&root, &server)
        .models()
        .download(ID, |_, _| {})
        .unwrap();
    assert_eq!(server.requests()[0].range.as_deref(), Some("bytes=1000-"));
    whisper(&root, &server).models().verify(ID).unwrap();
}

#[test]
#[ignore = "needs the dev cache: cargo xtask core fetch"]
fn an_interrupted_transfer_is_download_failed_and_keeps_its_part_for_the_next_call() {
    let root = scratch("dl-cut");
    let (_, sha) = entry(ID);
    let real = real_silero();
    let server = Server::start({
        let real = real.clone();
        move |r| match r.range {
            None => Reply {
                cut_after: Some(100_000),
                ..Reply::ok(real.clone())
            },
            Some(_) => Reply::file(&real, r.range.as_deref()),
        }
    });
    let w = whisper(&root, &server);
    let e = w.models().download(ID, |_, _| {}).unwrap_err();
    assert_eq!(e.category(), ErrorCategory::DownloadFailed);
    assert_eq!(e.group(), sussurrante_whisper::ErrorGroup::ModelManagement);
    let part = path_of(&root, &format!("{sha}.bin.part"));
    assert_eq!(std::fs::metadata(&part).unwrap().len(), 100_000);
    assert!(!path_of(&root, &format!("{sha}.bin")).exists());
    w.models().download(ID, |_, _| {}).unwrap();
    assert_eq!(server.requests()[1].range.as_deref(), Some("bytes=100000-"));
    w.models().verify(ID).unwrap();
}

#[test]
#[ignore = "needs the dev cache: cargo xtask core fetch"]
fn a_download_whose_hash_is_wrong_is_discarded() {
    let root = scratch("dl-corrupt");
    let (_, sha) = entry(ID);
    let mut bad = real_silero();
    bad[10] ^= 0xff;
    let server = serving(bad);
    let e = whisper(&root, &server)
        .models()
        .download(ID, |_, _| {})
        .unwrap_err();
    assert_eq!(e.category(), ErrorCategory::VerificationFailed);
    assert!(!path_of(&root, &format!("{sha}.bin")).exists());
    assert!(!path_of(&root, &format!("{sha}.bin.part")).exists());
}

#[test]
#[ignore = "needs the dev cache: cargo xtask core fetch"]
fn a_body_longer_than_the_registry_size_discards_the_part() {
    let root = scratch("dl-long");
    let (_, sha) = entry(ID);
    let mut long = real_silero();
    long.extend_from_slice(b"extra");
    let server = serving(long);
    let e = whisper(&root, &server)
        .models()
        .download(ID, |_, _| {})
        .unwrap_err();
    assert_eq!(e.category(), ErrorCategory::VerificationFailed);
    assert!(!path_of(&root, &format!("{sha}.bin.part")).exists());
}

#[test]
fn a_missing_file_is_download_failed() {
    let root = scratch("dl-404");
    let server = Server::start(|_| Reply::status(404));
    let e = whisper(&root, &server)
        .models()
        .download(ID, |_, _| {})
        .unwrap_err();
    assert_eq!(e.category(), ErrorCategory::DownloadFailed);
    assert!(e.message().contains("404"), "{e}");
}

#[test]
fn the_token_goes_to_the_endpoint_and_not_to_the_host_it_redirects_to() {
    let root = scratch("dl-token");
    let cdn = Server::start(|_| Reply::status(404));
    let cdn_url = cdn.url();
    let hub = Server::start(move |_| Reply::redirect(&format!("{cdn_url}/blob")));
    let w = Whisper::builder()
        .cache_root(&root)
        .hf_endpoint(hub.url())
        .hf_token("secret-token")
        .offline(false)
        .build();
    let e = w.models().download(ID, |_, _| {}).unwrap_err();
    assert_eq!(e.category(), ErrorCategory::DownloadFailed);
    assert_eq!(
        hub.requests()[0].authorization.as_deref(),
        Some("Bearer secret-token")
    );
    assert_eq!(cdn.requests().len(), 1, "the redirect was followed");
    assert_eq!(cdn.requests()[0].authorization, None);
}

#[test]
fn a_token_with_whitespace_is_invalid_options() {
    let root = scratch("dl-badtoken");
    let server = Server::start(|_| Reply::status(404));
    let w = Whisper::builder()
        .cache_root(&root)
        .hf_endpoint(server.url())
        .hf_token("two words")
        .offline(false)
        .build();
    let e = w.models().download(ID, |_, _| {}).unwrap_err();
    assert_eq!(e.category(), ErrorCategory::InvalidOptions);
    assert!(server.requests().is_empty());
}

#[test]
fn a_redirect_to_another_scheme_or_from_https_to_http_is_refused() {
    let root = scratch("dl-scheme");
    let server = Server::start(|_| Reply::redirect("file:///etc/passwd"));
    let e = whisper(&root, &server)
        .models()
        .download(ID, |_, _| {})
        .unwrap_err();
    assert_eq!(e.category(), ErrorCategory::DownloadFailed);
    assert!(e.message().contains("scheme"), "{e}");
}

#[test]
fn an_https_endpoint_that_does_not_speak_tls_fails_instead_of_panicking() {
    // The TLS stack needs its crypto provider handed in explicitly: a missing one would panic here,
    // and no plain-http test would notice.
    let root = scratch("dl-tls");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in listener.incoming() {
            drop(s)
        }
    });
    let w = Whisper::builder()
        .cache_root(&root)
        .hf_endpoint(format!("https://127.0.0.1:{port}"))
        .offline(false)
        .build();
    let e = w.models().download(ID, |_, _| {}).unwrap_err();
    assert_eq!(e.category(), ErrorCategory::DownloadFailed);
}

#[test]
fn a_cache_root_that_is_a_file_is_cache_unusable_without_a_request() {
    let root = scratch("dl-rootfile");
    let file = root.join("file");
    std::fs::write(&file, b"x").unwrap();
    let server = Server::start(|_| Reply::status(404));
    let w = Whisper::builder()
        .cache_root(&file)
        .hf_endpoint(server.url())
        .offline(false)
        .build();
    let e = w.models().download(ID, |_, _| {}).unwrap_err();
    assert_eq!(e.category(), ErrorCategory::CacheUnusable);
    assert!(server.requests().is_empty());
}

#[test]
fn an_unknown_id_is_unknown_model_even_offline() {
    let root = scratch("dl-unknown");
    let e = Whisper::builder()
        .cache_root(&root)
        .offline(true)
        .build()
        .models()
        .download("nope", |_, _| {})
        .unwrap_err();
    assert_eq!(e.category(), ErrorCategory::UnknownModel);
}

#[test]
#[ignore = "needs the dev cache: cargo xtask core fetch"]
fn a_second_downloader_waits_for_the_lock_and_finds_the_file_the_first_left() {
    let root = scratch("dl-lock");
    let (_, sha) = entry(ID);
    let real = real_silero();
    let dir = root.join("models").join(ID);
    std::fs::create_dir_all(&dir).unwrap();
    let lock = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(format!("{sha}.lock")))
        .unwrap();
    lock.lock().unwrap();
    let server = serving(real.clone());
    let w = whisper(&root, &server);
    let handle = std::thread::spawn(move || w.models().download(ID, |_, _| {}));
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(
        server.requests().is_empty(),
        "the download waits behind the lock"
    );
    // "The first downloader" finishes: the file appears, then the lock goes.
    std::fs::write(dir.join(format!("{sha}.bin")), &real).unwrap();
    drop(lock);
    handle.join().unwrap().unwrap();
    assert!(
        server.requests().is_empty(),
        "it found the file the first one left"
    );
}
