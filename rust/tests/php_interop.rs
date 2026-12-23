#![cfg(feature = "download")]
//! One model cache, two languages (#60): a model the PHP SDK downloaded is reused by the crate and
//! the other way round, and the per-model lock is held across both. The PHP side is the SDK's own
//! model management and its own lock (`tests/support/interop.php`), so this is also the runtime proof
//! that `std::fs::File::lock` and PHP's `flock()` are the same kind of lock: on Linux a `flock` and
//! an `fcntl` lock do not conflict, and these tests would fail if std used the latter.
//!
//! Needs `php` (PHP 8.3+, `PHP=` names it), `composer install` in `php/` and `cargo xtask core fetch`.
//! Where PHP is missing the tests say so and pass, unless `SUSSURRANTE_WHISPER_REQUIRE_PHP` is set (CI).
mod support;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use support::server::{Reply, Server};
use support::*;
use sussurrante_whisper::{ModelState, Whisper};

const ID: &str = "silero-v6.2.0";

struct Php {
    bin: String,
    autoload: PathBuf,
}

impl Php {
    fn find() -> Option<Php> {
        let bin = std::env::var("PHP").unwrap_or_else(|_| "php".into());
        let autoload = Path::new(env!("CARGO_MANIFEST_DIR")).join("../php/vendor/autoload.php");
        let have = autoload.is_file()
            && Command::new(&bin)
                .arg("-v")
                .output()
                .is_ok_and(|o| o.status.success());
        if have {
            return Some(Php { bin, autoload });
        }
        if std::env::var_os("SUSSURRANTE_WHISPER_REQUIRE_PHP").is_some() {
            panic!("PHP and php/vendor are required here (SUSSURRANTE_WHISPER_REQUIRE_PHP): {bin}");
        }
        eprintln!("php_interop: no PHP with php/vendor, skipped");
        None
    }

    fn command(&self, action: &str, root: &Path, rest: &[&str]) -> Command {
        let mut c = Command::new(&self.bin);
        c.arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/support/interop.php"
        ))
        .arg(&self.autoload)
        .arg(action)
        .arg(root)
        .args(rest);
        c
    }

    fn run(&self, action: &str, root: &Path, rest: &[&str]) -> String {
        let out = self.command(action, root, rest).output().unwrap();
        assert!(
            out.status.success(),
            "php {action}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }
}

fn server() -> Server {
    let file = real_silero();
    Server::start(move |r| Reply::file(&file, r.range.as_deref()))
}

fn rust(root: &Path, endpoint: &str, offline: bool) -> Whisper {
    Whisper::builder()
        .cache_root(root)
        .hf_endpoint(endpoint)
        .offline(offline)
        .build()
}

#[test]
#[ignore = "needs PHP, composer install in php/ and the dev cache"]
fn a_model_the_php_sdk_downloaded_is_reused_by_the_crate_without_a_request() {
    let Some(php) = Php::find() else { return };
    let root = scratch("interop-php-first");
    let server = server();
    assert_eq!(php.run("download", &root, &[&server.url()]), "downloaded");
    assert_eq!(server.requests().len(), 1);
    // Offline: any request would be an error.
    let w = rust(&root, &server.url(), true);
    w.models().download(ID, |_, _| {}).unwrap();
    w.models().verify(ID).unwrap();
    let listed = w.models().list().unwrap();
    assert_eq!(
        listed.iter().find(|m| m.id == ID).unwrap().state,
        ModelState::Present
    );
    assert_eq!(server.requests().len(), 1, "the crate made no request");
}

#[test]
#[ignore = "needs PHP, composer install in php/ and the dev cache"]
fn a_model_the_crate_downloaded_is_reused_by_the_php_sdk_without_a_request() {
    let Some(php) = Php::find() else { return };
    let root = scratch("interop-rust-first");
    let server = server();
    rust(&root, &server.url(), false)
        .models()
        .download(ID, |_, _| {})
        .unwrap();
    assert_eq!(server.requests().len(), 1);
    assert_eq!(php.run("list", &root, &[]), "present");
    assert_eq!(php.run("verify", &root, &[]), "verified");
    // Offline in PHP too: present needs no network.
    assert_eq!(
        php.run("download", &root, &["http://127.0.0.1:9"]),
        "downloaded"
    );
    assert_eq!(server.requests().len(), 1, "the PHP SDK made no request");
}

#[test]
#[ignore = "needs PHP, composer install in php/ and the dev cache"]
fn the_crate_waits_for_the_lock_the_php_sdk_holds_and_finds_the_file_it_left() {
    let Some(php) = Php::find() else { return };
    let root = scratch("interop-php-holds");
    let server = server();
    let source = dev_cache().join("models/ggml-silero-v6.2.0.bin");
    let mut child = php
        .command("hold", &root, &["2", source.to_str().unwrap()])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line.trim(), "locked");
    let began = Instant::now();
    rust(&root, &server.url(), false)
        .models()
        .download(ID, |_, _| {})
        .unwrap();
    assert!(
        began.elapsed() >= Duration::from_millis(1500),
        "returned after {:?}",
        began.elapsed()
    );
    assert!(server.requests().is_empty(), "it found the file PHP left");
    assert!(child.wait().unwrap().success());
}

#[test]
#[ignore = "needs PHP, composer install in php/ and the dev cache"]
fn the_php_sdk_waits_for_the_lock_the_crate_holds_during_a_download() {
    let Some(php) = Php::find() else { return };
    let root = scratch("interop-rust-holds");
    let file = real_silero();
    // The server takes its time to answer: the crate holds the lock while it waits.
    let slow = Server::start(move |r| {
        std::thread::sleep(Duration::from_millis(2000));
        Reply::file(&file, r.range.as_deref())
    });
    let (w, url) = (rust(&root, &slow.url(), false), slow.url());
    let handle = std::thread::spawn(move || {
        let _ = url;
        w.models().download(ID, |_, _| {})
    });
    while slow.requests().is_empty() {
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = php.run("acquire", &root, &[]);
    let seconds: f64 = out.split(' ').nth(1).unwrap().parse().unwrap();
    assert!(out.starts_with("waited"), "{out}");
    assert!(seconds > 0.5, "{out}");
    handle.join().unwrap().unwrap();
}
