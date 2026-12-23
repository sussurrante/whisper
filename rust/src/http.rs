//! The one HTTP GET the crate makes (a model file): a sync client on rustls with the ring crypto
//! provider and the operating system's certificate verifier, `HTTPS_PROXY`/`NO_PROXY` read from the
//! environment by the client, redirects followed by hand (http and https only, never https to http,
//! the Hugging Face token only to the first origin).
use crate::error::{Error, ErrorCategory};
use std::io::Read;
use std::sync::Arc;
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const MAX_REDIRECTS: usize = 5;

pub(crate) struct Response {
    pub status: u16,
    pub content_range: Option<String>,
    pub body: Box<dyn Read>,
}

fn fail(message: impl Into<String>) -> Error {
    Error::new(ErrorCategory::DownloadFailed, message)
}

fn agent() -> ureq::Agent {
    // The provider is handed to the client, never installed as the process default: the host
    // program's own rustls use is none of our business. ring needs no cmake or assembler (aws-lc-rs
    // does); rustls deprecates its provider for lacking post-quantum key exchange, so there is none
    // here either (docs/upstream.md).
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(provider))
        .build();
    // No total or body timeout: a model is gigabytes. A read that gets nothing for 30 s ends the
    // transfer, and the caller's throughput floor ends a drip.
    ureq::Agent::config_builder()
        .tls_config(tls)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .user_agent(concat!(
            "sussurrante-whisper-rust/",
            env!("CARGO_PKG_VERSION")
        ))
        .build()
        .into()
}

struct Parts {
    scheme: String,
    authority: String,
    path: String,
}

fn split(url: &str) -> Option<Parts> {
    let (scheme, rest) = url.split_once("://")?;
    let (authority, path) = match rest.find(['/', '?', '#']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    Some(Parts {
        scheme: scheme.to_ascii_lowercase(),
        authority: authority.to_ascii_lowercase(),
        path: path.to_string(),
    })
}

fn origin(url: &str) -> String {
    match split(url) {
        Some(p) => {
            let host = p
                .authority
                .rsplit_once('@')
                .map_or(p.authority.as_str(), |(_, h)| h);
            let default = if p.scheme == "https" { 443 } else { 80 };
            // An IPv6 literal's colons are not a port separator.
            let has_port = host.rsplit_once(':').is_some_and(|(h, port)| {
                !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) && !h.ends_with(':')
            });
            if has_port {
                format!("{}://{}", p.scheme, host)
            } else {
                format!("{}://{}:{}", p.scheme, host, default)
            }
        }
        None => String::new(),
    }
}

/// A URL for a message: no credentials, no query (signed CDN URLs carry secrets there).
fn redact(url: &str) -> String {
    match split(url) {
        Some(p) => {
            let host = p
                .authority
                .rsplit_once('@')
                .map_or(p.authority.as_str(), |(_, h)| h);
            let path = p.path.split(['?', '#']).next().unwrap_or("");
            format!("{}://{}{}", p.scheme, host, path)
        }
        None => "an unparsable URL".into(),
    }
}

/// Only http and https are fetched, at the endpoint and at every redirect hop, and a hop never goes
/// from https to http: it would hand the model over in plaintext.
fn assert_hop(from: &str, to: &str) -> Result<(), Error> {
    let scheme = split(to).map(|p| p.scheme).unwrap_or_default();
    if scheme != "http" && scheme != "https" {
        return Err(fail(format!(
            "refusing to fetch a model over the scheme '{scheme}': only http and https are used"
        )));
    }
    if split(from).is_some_and(|p| p.scheme == "https") && scheme == "http" {
        return Err(fail(format!(
            "refusing a redirect from https to http: {} -> {}",
            redact(from),
            redact(to)
        )));
    }
    Ok(())
}

/// A `Location` against the URL it came from.
fn resolve(base: &str, location: &str) -> String {
    if location.split_once(':').is_some_and(|(s, _)| {
        !s.is_empty()
            && s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b))
    }) {
        return location.to_string();
    }
    let Some(p) = split(base) else {
        return location.to_string();
    };
    let root = format!("{}://{}", p.scheme, p.authority);
    if location.starts_with('/') {
        return format!("{root}{location}");
    }
    let path = p.path.split(['?', '#']).next().unwrap_or("");
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    format!("{root}{dir}/{location}")
}

/// GET `url` from byte `from`, following redirects by hand: the Range header goes to every hop, the
/// token only to the first URL's origin, never to the CDN it redirects to. Returns status 200 or 206.
pub(crate) fn open(url: &str, from: u64, token: Option<&str>) -> Result<Response, Error> {
    assert_hop(url, url)?;
    let home = origin(url);
    let agent = agent();
    let mut url = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        let mut request = agent.get(&url).header("Accept-Encoding", "identity");
        if from > 0 {
            request = request.header("Range", format!("bytes={from}-"));
        }
        if let Some(token) = token.filter(|_| origin(&url) == home) {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        let response = request
            .call()
            .map_err(|e| fail(format!("cannot reach {}: {e}", redact(&url))))?;
        let status = response.status().as_u16();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        if (300..400).contains(&status)
            && let Some(location) = header("location")
        {
            let next = resolve(&url, &location);
            assert_hop(&url, &next)?;
            url = next;
            continue;
        }
        if status == 200 || status == 206 {
            let content_range = header("content-range");
            let body = response
                .into_body()
                .into_with_config()
                .limit(u64::MAX)
                .reader();
            return Ok(Response {
                status,
                content_range,
                body: Box::new(body),
            });
        }
        let hint = if token.is_none() && [401, 403].contains(&status) {
            " (set HF_TOKEN?)"
        } else {
            ""
        };
        return Err(fail(format!(
            "the server answered {status} for {}{hint}",
            redact(&url)
        )));
    }
    Err(fail(format!("too many redirects for {}", redact(&url))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_compare_by_scheme_host_and_effective_port() {
        assert_eq!(
            origin("https://Hub.example/a/b"),
            origin("https://hub.example:443/c")
        );
        assert_ne!(
            origin("https://hub.example/a"),
            origin("http://hub.example/a")
        );
        assert_ne!(
            origin("https://hub.example/a"),
            origin("https://cdn.example/a")
        );
        assert_ne!(
            origin("http://127.0.0.1:1/a"),
            origin("http://127.0.0.1:2/a")
        );
    }

    #[test]
    fn a_message_url_loses_its_credentials_and_query() {
        assert_eq!(
            redact("https://user:pw@cdn.example:8443/blob/x?sig=secret#f"),
            "https://cdn.example:8443/blob/x"
        );
    }

    #[test]
    fn locations_resolve_against_their_base() {
        assert_eq!(resolve("http://a/x/y?q", "/z"), "http://a/z");
        assert_eq!(resolve("http://a/x/y?q", "z"), "http://a/x/z");
        assert_eq!(resolve("http://a/x/y", "https://b/c"), "https://b/c");
    }
}
