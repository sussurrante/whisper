#![cfg(feature = "download")]
//! `HTTPS_PROXY` and `NO_PROXY` are honoured by the download client. One test: the process
//! environment is shared by every test in a binary.
mod support;
use support::server::{Reply, Server};
use support::*;
use sussurrante_whisper::{ErrorCategory, Whisper};

#[test]
fn the_download_goes_through_https_proxy_unless_no_proxy_names_the_host() {
    let proxy = Server::start(|_| Reply::status(404));
    // SAFETY: this binary has one test, so nothing else reads or writes the environment.
    unsafe {
        for v in [
            "ALL_PROXY",
            "all_proxy",
            "HTTP_PROXY",
            "http_proxy",
            "https_proxy",
            "no_proxy",
        ] {
            std::env::remove_var(v);
        }
        std::env::set_var("HTTPS_PROXY", proxy.url());
        std::env::remove_var("NO_PROXY");
    }
    let root = scratch("proxy");
    let whisper = |endpoint: &str| {
        Whisper::builder()
            .cache_root(&root)
            .hf_endpoint(endpoint)
            .offline(false)
            .build()
    };

    // An https endpoint is tunnelled: the proxy sees a CONNECT.
    let e = whisper("https://models.invalid:8443")
        .models()
        .download("silero-v6.2.0", |_, _| {})
        .unwrap_err();
    assert_eq!(e.category(), ErrorCategory::DownloadFailed);
    let seen = proxy.requests();
    assert_eq!(seen[0].method, "CONNECT");
    assert_eq!(seen[0].target, "models.invalid:8443");

    // NO_PROXY bypasses it: the origin server gets the request directly.
    let origin = Server::start(|_| Reply::status(404));
    unsafe { std::env::set_var("NO_PROXY", "127.0.0.1") };
    let before = proxy.requests().len();
    let e = whisper(&origin.url())
        .models()
        .download("silero-v6.2.0", |_, _| {})
        .unwrap_err();
    assert_eq!(e.category(), ErrorCategory::DownloadFailed);
    assert_eq!(origin.requests().len(), 1);
    assert_eq!(proxy.requests().len(), before);
}
