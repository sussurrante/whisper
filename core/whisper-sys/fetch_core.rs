//! The download of the prebuilt Native core (ADR 0006): the target's static archive of the
//! release the pin file names, checked against its pinned SHA-256 before it is unpacked, and
//! the object inside checked again. Included by `build.rs` (`#[path]`).
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const OBJECT: &str = "libwsp_engine.a";

pub struct Request<'a> {
    /// The text of `core-pin.json`.
    pub pin: &'a str,
    /// This crate's version: the pin must be of the same core.
    pub version: &'a str,
    pub target: &'a str,
    /// `SUSSURRANTE_WHISPER_MIRROR`; GitHub when `None`.
    pub mirror: Option<&'a str>,
    pub offline: bool,
    pub out: &'a Path,
}

/// The directory holding the verified object, or `None` when offline and nothing was
/// downloaded before.
pub fn fetch(r: &Request) -> Result<Option<PathBuf>, String> {
    let pin: serde_json::Value =
        serde_json::from_str(r.pin).map_err(|e| format!("core-pin.json: {e}"))?;
    let text = |v: &serde_json::Value, what: &str| {
        v.as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("core-pin.json has no {what}"))
    };
    let version = text(&pin["core_version"], "core_version")?;
    if version != r.version {
        return Err(format!(
            "core-pin.json pins core {version}, this crate is {}",
            r.version
        ));
    }
    let entry = &pin["targets"][r.target]["static"];
    if entry.is_null() {
        return Err(format!(
            "core-pin.json has no static archive for {}",
            r.target
        ));
    }
    let asset = text(&entry["asset"], "asset")?;
    let sha = text(&entry["sha256"], "sha256")?;
    let object_sha = text(&entry["files"][OBJECT], OBJECT)?;
    let size = entry["size"].as_u64().ok_or("core-pin.json has no size")?;

    let object = r.out.join(OBJECT);
    if std::fs::read(&object).is_ok_and(|b| hex(&b) == object_sha) {
        return Ok(Some(r.out.to_path_buf()));
    }
    if r.offline {
        return Ok(None);
    }

    let url = format!(
        "{}/{}/releases/download/{}/{asset}",
        r.mirror
            .unwrap_or("https://github.com")
            .trim_end_matches('/'),
        text(&pin["repository"], "repository")?,
        text(&pin["tag"], "tag")?,
    );
    let archive = download(&url, size)?;
    if hex(&archive) != sha {
        return Err(format!("{url}: the SHA-256 is not the pinned one"));
    }
    let bytes = unpack(&archive).map_err(|e| format!("{asset}: {e}"))?;
    if hex(&bytes) != object_sha {
        return Err(format!(
            "{asset}: the SHA-256 of {OBJECT} is not the pinned one"
        ));
    }
    std::fs::create_dir_all(r.out).map_err(|e| format!("{}: {e}", r.out.display()))?;
    std::fs::write(&object, bytes).map_err(|e| format!("{}: {e}", object.display()))?;
    Ok(Some(r.out.to_path_buf()))
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// At most one byte more than `size`, so a longer body fails the hash without being kept.
fn download(url: &str, size: u64) -> Result<Vec<u8>, String> {
    // ring, handed to the client: no cmake or assembler (docs/upstream.md).
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(provider))
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(std::time::Duration::from_secs(30)))
        .timeout_per_read(Some(std::time::Duration::from_secs(30)))
        .build()
        .into();
    let response = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    let mut body = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(size.saturating_add(1))
        .read_to_end(&mut body)
        .map_err(|e| format!("{url}: {e}"))?;
    Ok(body)
}

fn unpack(archive: &[u8]) -> Result<Vec<u8>, String> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        if entry.path().map_err(|e| e.to_string())?.as_os_str() == OBJECT {
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            return Ok(bytes);
        }
    }
    Err(format!("no {OBJECT} in the archive"))
}
