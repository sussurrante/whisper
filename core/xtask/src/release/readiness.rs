//! `cargo xtask release readiness` (#53): is the tree ready for the first v1 release, as far as a
//! machine can tell? It READS the working tree, local git, `git ls-remote` and GET requests
//! through `gh`, and changes nothing: no fetch, no write, no tag, no API call that is not a
//! GET (hard rule 6). Outcomes: `pass`, `pending` (not done yet, expected before the release),
//! `unknown` (could not look: offline, no `gh`, no permission) and `fail` (a violated
//! invariant, such as a tag that already exists). Only `fail` makes the command exit non-zero.
//! What a machine cannot see (the maintainer's decisions) is in docs/release-v1.md.
//!
//! The outside world is behind [`Host`], so the unit tests run on fakes.
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Pass,
    Pending,
    Unknown,
    Fail,
}

#[derive(Debug)]
pub struct Check {
    pub id: String,
    pub status: Status,
    pub detail: String,
}

#[derive(Debug)]
pub enum GhError {
    /// HTTP 404: the thing does not exist
    NotFound,
    /// no `gh`, offline, 403, anything else: we could not look
    Unavailable(String),
}

/// Everything the checks read from outside the working tree.
pub trait Host {
    fn local_tags(&self) -> Result<Vec<String>, String>;
    fn remote_tags(&self) -> Result<Vec<String>, String>;
    /// The commit `origin/main` points to in this clone (no fetch)
    fn origin_main(&self) -> Result<String, String>;
    /// A GET of a GitHub REST path (`repos/<owner>/<repo>/...`), the body
    fn gh_get(&self, path: &str) -> Result<String, GhError>;
}

const TARGETS: [&str; 3] = ["linux-x86_64-v3", "linux-arm64-v8.2", "macos-arm64"];
const TAG_FAMILIES: [&str; 5] = ["core-v", "php-v", "laravel-v", "go/v", "v"];
const TAG_PATTERNS: [&str; 4] = [
    "refs/tags/core-v*",
    "refs/tags/php-v*",
    "refs/tags/laravel-v*",
    "refs/tags/go/v*",
];

/// `owner/name`, each part of `[A-Za-z0-9_.-]`, not `.`/`..` and not starting with `-`: the name
/// goes into API paths and a git URL.
pub fn valid_repo(r: &str) -> bool {
    let parts: Vec<&str> = r.split('/').collect();
    parts.len() == 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && *p != "."
                && *p != ".."
                && !p.starts_with('-')
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        })
}

/// Every item under `key` of a paged listing (`<path>?per_page=100&page=N`), reading pages until
/// one is short. Capped at 50 pages (5,000 items).
fn paged(host: &dyn Host, path: &str, key: &str) -> Result<Vec<Value>, GhError> {
    let mut all = vec![];
    for page in 1..=50 {
        let body = host.gh_get(&format!("{path}?per_page=100&page={page}"))?;
        let v: Value = serde_json::from_str(&body)
            .map_err(|e| GhError::Unavailable(format!("unreadable answer: {e}")))?;
        let items = v[key].as_array().cloned().unwrap_or_default();
        let n = items.len();
        all.extend(items);
        if n < 100 {
            break;
        }
    }
    Ok(all)
}

fn check(id: &str, status: Status, detail: impl Into<String>) -> Check {
    Check {
        id: id.into(),
        status,
        detail: detail.into(),
    }
}

fn read(root: &Path, rel: &str) -> Result<String, String> {
    fs::read_to_string(root.join(rel)).map_err(|e| format!("{rel}: {e}"))
}

fn read_json(root: &Path, rel: &str) -> Result<Value, String> {
    serde_json::from_str(&read(root, rel)?).map_err(|e| format!("{rel}: {e}"))
}

/// A tag of a release family: `core-v…`, `php-v…`, `laravel-v…`, `go/v…` or a plain `v<digit>…`.
fn is_release_tag(t: &str) -> bool {
    TAG_FAMILIES.iter().any(|f| {
        t.strip_prefix(f).is_some_and(|rest| {
            *f != "v" && !rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_digit())
        })
    })
}

fn tags_check(id: &str, place: &str, tags: Result<Vec<String>, String>) -> Check {
    match tags {
        Err(e) => check(
            id,
            Status::Unknown,
            format!("could not list {place} tags: {e}"),
        ),
        Ok(t) => {
            let found: Vec<_> = t.iter().filter(|t| is_release_tag(t)).collect();
            if found.is_empty() {
                check(id, Status::Pass, format!("no release tag exists {place}"))
            } else {
                check(
                    id,
                    Status::Fail,
                    format!("release tags already exist {place}: {found:?}"),
                )
            }
        }
    }
}

fn gh_status(id: &str, e: GhError, absent: &str) -> Check {
    match e {
        GhError::NotFound => check(id, Status::Pending, absent),
        GhError::Unavailable(m) => check(id, Status::Unknown, format!("could not ask GitHub: {m}")),
    }
}

fn core_version(root: &Path) -> Result<String, String> {
    super::plan::workspace_version(&root.join("Cargo.toml"))
}

fn check_core_version(root: &Path) -> Check {
    match core_version(root) {
        Err(e) => check("core-version", Status::Fail, e),
        Ok(v) if v == "1.0.0" => check("core-version", Status::Pass, "Cargo.toml is at 1.0.0"),
        Ok(v) if v == "0.0.0" => check(
            "core-version",
            Status::Pending,
            "Cargo.toml is at 0.0.0: set 1.0.0 at release-v1.md step 2 (the glibc/libm question is decided: ADR 0005)",
        ),
        Ok(v) => check("core-version", Status::Fail, format!("the first release is 1.0.0, Cargo.toml says {v}")),
    }
}

fn check_goldens(root: &Path) -> Check {
    let v = match core_version(root) {
        Ok(v) => v,
        Err(e) => return check("goldens", Status::Fail, e),
    };
    let dir = root.join("spec/conformance/goldens").join(&v);
    if !dir.is_dir() {
        return check(
            "goldens",
            Status::Pending,
            format!(
                "no goldens for core {v}: CI's native-core job blesses them (release-v1.md step 3)"
            ),
        );
    }
    let mut problems = vec![];
    for t in TARGETS {
        match read_json(
            root,
            &format!("spec/conformance/goldens/{v}/{t}/MANIFEST.json"),
        ) {
            Err(_) => problems.push(format!("{t}: no MANIFEST.json")),
            Ok(m) => {
                if m["released"] != false {
                    problems.push(format!(
                        "{t}: sealed (no release exists, so nothing may be)"
                    ));
                }
                if m["core_version"] != v.as_str() {
                    problems.push(format!("{t}: manifest is for another core version"));
                }
            }
        }
    }
    if problems.is_empty() {
        check(
            "goldens",
            Status::Pass,
            format!("core {v}: three targets, unsealed"),
        )
    } else {
        check("goldens", Status::Fail, problems.join("; "))
    }
}

fn check_pin(root: &Path) -> Check {
    let rel = "php/resources/core-pin.json";
    if !root.join(rel).exists() {
        return check(
            "pin-file",
            Status::Pending,
            "no php/resources/core-pin.json (expected until core-v1.0.0 is released: release-v1.md step 8)",
        );
    }
    let v = match core_version(root) {
        Ok(v) => v,
        Err(e) => return check("pin-file", Status::Fail, e),
    };
    let pin = match read_json(root, rel) {
        Ok(p) => p,
        Err(e) => return check("pin-file", Status::Fail, e),
    };
    let mut problems = vec![];
    if pin["schema"] != 1 {
        problems.push("schema is not 1".to_string());
    }
    if pin["core_version"] != v.as_str() {
        problems.push(format!(
            "core_version is {}, Cargo.toml says {v}",
            pin["core_version"]
        ));
    }
    if pin["tag"] != format!("core-v{v}").as_str() {
        problems.push(format!(
            "tag is {} (a dry run's pin names a -dryrun tag), want core-v{v}",
            pin["tag"]
        ));
    }
    for t in TARGETS {
        let e = &pin["targets"][t];
        if !(e["shared"].is_object() && e["static"].is_object()) {
            problems.push(format!("{t}: needs a shared and a static entry"));
        }
    }
    if problems.is_empty() {
        check(
            "pin-file",
            Status::Pass,
            format!("pins core {v} (hashes: run `pin-file --check`, step 8)"),
        )
    } else {
        check("pin-file", Status::Fail, problems.join("; "))
    }
}

fn check_spec_version(root: &Path) -> Check {
    let mut seen: Vec<(String, String)> = vec![];
    match read(root, "spec/wire-format.md") {
        Ok(t) => {
            let v = t
                .lines()
                .next()
                .and_then(|l| l.split("(spec ").nth(1))
                .and_then(|r| r.split(')').next());
            seen.push(("spec/wire-format.md".into(), v.unwrap_or("?").to_string()));
        }
        Err(e) => return check("spec-version", Status::Fail, e),
    }
    match read_json(root, "php/tests/conformance/manifest.json") {
        Ok(m) => seen.push((
            "php conformance manifest".into(),
            m["spec_version"].as_str().unwrap_or("?").to_string(),
        )),
        Err(e) => return check("spec-version", Status::Fail, e),
    }
    let first = seen[0].1.clone();
    let list = seen
        .iter()
        .map(|(w, v)| format!("{w}: {v}"))
        .collect::<Vec<_>>()
        .join(", ");
    if seen.iter().all(|(_, v)| *v == first) && first == "1.0" {
        check("spec-version", Status::Pass, format!("every statement says spec 1.0 ({list}); the freeze itself is the maintainer's step 1"))
    } else {
        check(
            "spec-version",
            Status::Fail,
            format!("expected spec 1.0 everywhere: {list}"),
        )
    }
}

fn check_constraints(root: &Path) -> Check {
    let (php, laravel) = match (
        read_json(root, "php/composer.json"),
        read_json(root, "laravel/composer.json"),
    ) {
        (Ok(p), Ok(l)) => (p, l),
        (Err(e), _) | (_, Err(e)) => return check("package-constraints", Status::Fail, e),
    };
    let mut problems = vec![];
    if php.get("version").is_some() {
        problems.push(
            "php/composer.json has a `version` key: Packagist takes it from the tag".to_string(),
        );
    }
    if laravel.get("version").is_some() {
        problems.push("laravel/composer.json has a `version` key".to_string());
    }
    let req = laravel["require"]["sussurrante/whisper"]
        .as_str()
        .unwrap_or("");
    if !req.starts_with("^1.") {
        problems.push(format!(
            "laravel requires sussurrante/whisper `{req}`, want ^1.x"
        ));
    }
    let alias = laravel["repositories"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["options"]["versions"]["sussurrante/whisper"].as_str())
        .next();
    if alias.is_some_and(|a| !a.starts_with("1.")) {
        problems.push(format!(
            "the path repository aliases the SDK as {}, want 1.x",
            alias.unwrap()
        ));
    }
    if problems.is_empty() {
        check(
            "package-constraints",
            Status::Pass,
            format!(
                "laravel requires sussurrante/whisper {req}; neither package has a `version` key"
            ),
        )
    } else {
        check("package-constraints", Status::Fail, problems.join("; "))
    }
}

fn check_upstream(root: &Path) -> Check {
    let (readme, register) = match (
        read(root, "docs/upstream-drafts/README.md"),
        read(root, "docs/upstream.md"),
    ) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return check("upstream-rows", Status::Fail, e),
    };
    let (mut missing, mut unposted, mut rows) = (vec![], 0, 0);
    for line in readme.lines().filter(|l| l.starts_with("| [`")) {
        let cols: Vec<&str> = line.split('|').map(str::trim).collect();
        let draft = cols
            .get(1)
            .and_then(|c| c.split("](").nth(1))
            .and_then(|r| r.split(')').next());
        let quote = cols
            .get(3)
            .and_then(|c| c.strip_prefix('"'))
            .and_then(|c| c.split('"').next());
        let (Some(draft), Some(quote)) = (draft, quote) else {
            missing.push(format!("unreadable draft row: {line}"));
            continue;
        };
        rows += 1;
        if !root.join("docs/upstream-drafts").join(draft).is_file() {
            missing.push(format!("draft {draft} is not there"));
        }
        match register.lines().find(|l| l.contains(quote)) {
            None => missing.push(format!("no register row for \"{quote}\"")),
            Some(l) if l.contains("not yet reported") => unposted += 1,
            Some(_) => {}
        }
    }
    if rows == 0 {
        check(
            "upstream-rows",
            Status::Fail,
            "docs/upstream-drafts/README.md lists no drafts",
        )
    } else if !missing.is_empty() {
        check("upstream-rows", Status::Fail, missing.join("; "))
    } else if unposted > 0 {
        check("upstream-rows", Status::Pending, format!("all {rows} drafts have their register row; {unposted} not yet posted (maintainer, #51)"))
    } else {
        check(
            "upstream-rows",
            Status::Pass,
            format!("all {rows} reports are posted and linked in the register"),
        )
    }
}

fn check_ruleset_file(root: &Path) -> Check {
    let r = match read_json(root, "governance/rulesets/release-tags.json") {
        Ok(r) => r,
        Err(e) => return check("ruleset-file", Status::Fail, e),
    };
    let have: Vec<&str> = r["conditions"]["ref_name"]["include"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let lacking: Vec<_> = TAG_PATTERNS.iter().filter(|p| !have.contains(p)).collect();
    if r["target"] == "tag" && lacking.is_empty() {
        check(
            "ruleset-file",
            Status::Pass,
            "governance/rulesets/release-tags.json covers the four tag families",
        )
    } else {
        check(
            "ruleset-file",
            Status::Fail,
            format!("the ruleset file is not a tag ruleset over {lacking:?}"),
        )
    }
}

fn check_release_report(root: &Path) -> Check {
    match read(root, ".github/scripts/publish-release.sh") {
        // A file name in a `files+=(...)` line, not a mention in a comment or an echo.
        Ok(t) if t.lines().filter(|l| l.trim_start().starts_with("files+=(")).any(|l| {
            l.split(['"', ' ', '(', ')', '/'])
                .any(|tok| tok.starts_with("conformance-report") && tok.contains('.'))
        }) =>
        {
            check("release-report", Status::Pass, "the publish set includes a conformance report")
        }
        Ok(_) => check(
            "release-report",
            Status::Pending,
            "publish-release.sh attaches no conformance report (#12 Q11, #53 scope): see release-v1.md, gap 1",
        ),
        Err(e) => check("release-report", Status::Fail, e),
    }
}

fn check_herd(root: &Path) -> Check {
    match read(root, "docs/support-matrix.md") {
        Err(e) => check("herd-check", Status::Fail, e),
        Ok(t) => match t.lines().find(|l| l.contains("Laravel Herd")) {
            None => check(
                "herd-check",
                Status::Fail,
                "no Laravel Herd row in docs/support-matrix.md",
            ),
            Some(l) if l.contains("not yet run") => check(
                "herd-check",
                Status::Pending,
                "the Herd row still says \"not yet run\" (maintainer, #52)",
            ),
            Some(_) => check(
                "herd-check",
                Status::Pass,
                "the Herd row no longer says \"not yet run\"",
            ),
        },
    }
}

fn check_bench(root: &Path) -> Check {
    let has = fs::read_dir(root.join("bench/results"))
        .map(|mut d| d.next().is_some())
        .unwrap_or(false);
    if has {
        check(
            "bench-figures",
            Status::Pass,
            "bench/results/ holds published figures",
        )
    } else {
        check(
            "bench-figures",
            Status::Pending,
            "no bench/results/: the maintainer's published run (#48) has not happened",
        )
    }
}

fn check_ci(repo: &str, host: &dyn Host) -> Check {
    let sha = match host.origin_main() {
        Ok(s) => s,
        Err(e) => {
            return check(
                "ci-main",
                Status::Unknown,
                format!("no origin/main in this clone: {e}"),
            )
        }
    };
    let runs = match paged(
        host,
        &format!("repos/{repo}/commits/{sha}/check-runs"),
        "check_runs",
    ) {
        Ok(r) => r,
        Err(GhError::NotFound) => {
            return check(
                "ci-main",
                Status::Unknown,
                format!("GitHub does not know commit {sha} (not pushed?)"),
            )
        }
        Err(e) => return gh_status("ci-main", e, ""),
    };
    let short = &sha[..sha.len().min(7)];
    let bad: Vec<_> = runs
        .iter()
        .filter(|r| {
            r["status"] == "completed"
                && !["success", "skipped", "neutral"]
                    .contains(&r["conclusion"].as_str().unwrap_or(""))
        })
        .collect();
    if !bad.is_empty() {
        check(
            "ci-main",
            Status::Fail,
            format!(
                "{} of {} check runs of {short} did not succeed (re-run the cancelled ones)",
                bad.len(),
                runs.len()
            ),
        )
    } else if runs.is_empty() || runs.iter().any(|r| r["status"] != "completed") {
        check(
            "ci-main",
            Status::Pending,
            format!("checks of {short} are not all finished"),
        )
    } else {
        check(
            "ci-main",
            Status::Pass,
            format!(
                "all {} check runs of {short} succeeded or were skipped",
                runs.len()
            ),
        )
    }
}

fn check_releases(repo: &str, host: &dyn Host) -> Check {
    match host.gh_get(&format!("repos/{repo}/releases?per_page=1")) {
        Err(e) => gh_status("releases", e, "no releases"),
        Ok(b) => match serde_json::from_str::<Value>(&b) {
            Ok(v) if v.as_array().is_some_and(|a| a.is_empty()) => {
                check("releases", Status::Pass, "no GitHub Release exists")
            }
            Ok(_) => check("releases", Status::Fail, "a GitHub Release already exists"),
            Err(e) => check(
                "releases",
                Status::Unknown,
                format!("unreadable answer: {e}"),
            ),
        },
    }
}

fn check_ruleset_imported(root: &Path, repo: &str, host: &dyn Host) -> Check {
    let name = read_json(root, "governance/rulesets/release-tags.json")
        .ok()
        .and_then(|r| r["name"].as_str().map(str::to_string))
        .unwrap_or_default();
    match host.gh_get(&format!("repos/{repo}/rulesets")) {
        Err(e) => gh_status("ruleset-imported", e, "no rulesets"),
        Ok(b) => {
            let v: Value = serde_json::from_str(&b).unwrap_or(Value::Null);
            match v.as_array().and_then(|a| a.iter().find(|r| r["name"] == name.as_str() && r["target"] == "tag")) {
                None => check("ruleset-imported", Status::Pending, "the tag ruleset is not imported (maintainer, #50; before release.yml is used)"),
                Some(r) if r["enforcement"] == "active" => check("ruleset-imported", Status::Pass, "the tag ruleset is imported and active (still check its bypass list by hand: governance/README.md)"),
                Some(r) => check("ruleset-imported", Status::Fail, format!("the tag ruleset is imported but its enforcement is {}", r["enforcement"])),
            }
        }
    }
}

fn check_environment(repo: &str, host: &dyn Host) -> Check {
    match host.gh_get(&format!("repos/{repo}/environments/release")) {
        Err(e) => gh_status(
            "environment-release",
            e,
            "no `release` environment (maintainer, #50)",
        ),
        Ok(b) => {
            let v: Value = serde_json::from_str(&b).unwrap_or(Value::Null);
            let reviewed = v["protection_rules"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|r| r["type"] == "required_reviewers");
            if reviewed {
                check(
                    "environment-release",
                    Status::Pass,
                    "the `release` environment has a required reviewer",
                )
            } else {
                check("environment-release", Status::Fail, "the `release` environment has no required reviewer: `publish` would run unattended")
            }
        }
    }
}

fn check_org_repos(repo: &str, host: &dyn Host) -> Vec<Check> {
    let owner = repo.split('/').next().unwrap_or(repo);
    [
        (".github", "the org's default community files"),
        ("whisper-php", "the PHP SDK split repo"),
        ("whisper-laravel", "the Laravel provider split repo"),
    ]
    .iter()
    .map(|(name, what)| {
        let id = format!("repo-{name}");
        match host.gh_get(&format!("repos/{owner}/{name}")) {
            Ok(_) => check(&id, Status::Pass, format!("{owner}/{name} exists ({what})")),
            Err(e) => gh_status(
                &id,
                e,
                &format!("{owner}/{name} does not exist yet ({what}; maintainer, #50)"),
            ),
        }
    })
    .collect()
}

fn check_split_secret(repo: &str, host: &dyn Host) -> Check {
    let id = "secret-split-push-token";
    match paged(host, &format!("repos/{repo}/actions/secrets"), "secrets") {
        Err(GhError::NotFound) => check(
            id,
            Status::Pending,
            "SPLIT_PUSH_TOKEN is not set (maintainer, #50)",
        ),
        Err(e) => gh_status(id, e, ""),
        Ok(list) if list.iter().any(|s| s["name"] == "SPLIT_PUSH_TOKEN") => check(
            id,
            Status::Pass,
            "the Actions secret SPLIT_PUSH_TOKEN exists",
        ),
        Ok(_) => check(
            id,
            Status::Pending,
            "SPLIT_PUSH_TOKEN is not set (maintainer, #50)",
        ),
    }
}

/// The licence expression the sys and core crates declare (#27 Q7): our MIT code, the engine
/// (MIT), LLVM's libomp, and on Linux the GCC runtime libraries the static object carries, and
/// Symphonia (MPL-2.0) in the core crate's dependencies. `deny.toml` allows the GCC part for the
/// sys and core crates only.
pub const RUST_LICENSE: &str = "MIT AND MPL-2.0 AND Apache-2.0 WITH LLVM-exception AND GPL-3.0-or-later WITH GCC-exception-3.1";

/// The value of `key = "..."` in a manifest's `[package]` table, or `Some("")` for a key that is
/// there in another form (`license.workspace = true`, an array): present, but not a plain string.
fn package_value(manifest: &str, key: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_package = l == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        let Some((k, v)) = l.split_once('=') else {
            continue;
        };
        let k = k.trim();
        if k == key {
            let v = v.trim();
            return Some(
                match v.strip_prefix('"').and_then(|v| v.split('"').next()) {
                    Some(text) => text.to_string(),
                    None => String::new(),
                },
            );
        }
        if k.starts_with(key) && k[key.len()..].starts_with('.') {
            return Some(String::new());
        }
    }
    None
}

/// The Rust crate's items, apart from v1 (ADR 0012: Rust does not block it). A violated invariant
/// is a `fail`; what is left for a release is `pending` and says what.
fn check_rust(root: &Path) -> Vec<Check> {
    let mut out = Vec::new();
    let manifest = read(root, "rust/Cargo.toml");
    // 1. Metadata: what crates.io shows, and the one licence expression of the three crates.
    let metadata = (|| -> Result<String, String> {
        let m = manifest.clone()?;
        let mut missing = Vec::new();
        for key in ["description", "repository", "readme", "rust-version"] {
            if package_value(&m, key).is_none_or(|v| v.is_empty()) {
                missing.push(key.to_string());
            }
        }
        for key in ["keywords", "categories"] {
            if package_value(&m, key).is_none() {
                missing.push(key.to_string());
            }
        }
        match package_value(&m, "readme") {
            Some(readme) if !readme.is_empty() && !root.join("rust").join(&readme).is_file() => {
                missing.push(format!("the readme file rust/{readme}"));
            }
            _ => {}
        }
        // The public crate's own code is MIT (inherited or written); the sys and core crates declare
        // the combined expression of #27 Q7, because they are what carries the engine and its runtime.
        if package_value(&m, "license").is_none() {
            missing.push("rust: no `license`".to_string());
        }
        for (label, path) in [
            ("core", "core/whisper-core/Cargo.toml"),
            ("sys", "core/whisper-sys/Cargo.toml"),
        ] {
            let text = read(root, path)?;
            match package_value(&text, "license") {
                Some(l) if l == RUST_LICENSE => {}
                Some(l) if l.is_empty() => missing.push(format!(
                    "{label}: `license` must be the combined expression, not inherited"
                )),
                Some(l) => missing.push(format!("{label}: license is `{l}`, not `{RUST_LICENSE}`")),
                None => missing.push(format!("{label}: no `license`")),
            }
        }
        if missing.is_empty() {
            Ok("description, repository, readme, keywords, categories and rust-version are set, and the sys and core crates carry the combined licence expression".to_string())
        } else {
            Err(missing.join("; "))
        }
    })();
    out.push(match metadata {
        Ok(d) => check("rust-crate-metadata", Status::Pass, d),
        Err(e) => check("rust-crate-metadata", Status::Fail, e),
    });

    // 2. The names to claim: listed in the tree; claiming is the maintainer's.
    let names = [
        "sussurrante-whisper-sys",
        "sussurrante-whisper-core",
        "sussurrante-whisper",
    ];
    let listed = read(root, "docs/release-rust.md")
        .map(|t| names.iter().all(|n| t.contains(&format!("`{n}`"))))
        .unwrap_or(false);
    out.push(if listed {
        check(
            "rust-crate-names",
            Status::Pending,
            "docs/release-rust.md lists the three crates.io names; claiming them is the maintainer's (hard rule 6), and the tree cannot show it",
        )
    } else {
        check(
            "rust-crate-names",
            Status::Fail,
            "docs/release-rust.md does not list the three crates.io names",
        )
    });

    // 3. Delivery: a crate from crates.io needs the build script to fetch the prebuilt object.
    let delivers = read(root, "core/whisper-sys/build.rs")
        .map(|t| t.contains("SUSSURRANTE_WHISPER_MIRROR"))
        .unwrap_or(false);
    let pinned = root.join("core/whisper-sys/core-pin.json").is_file();
    out.push(if delivers && pinned {
        check(
            "rust-crate-delivery",
            Status::Pass,
            "the sys crate's build.rs has the download route and core/whisper-sys/core-pin.json (ADR 0006)",
        )
    } else if delivers {
        check(
            "rust-crate-delivery",
            Status::Pending,
            "build.rs has the download route (ADR 0006); core/whisper-sys/core-pin.json is missing: copy the core release's pin file there (release-v1.md step 8)",
        )
    } else {
        check(
            "rust-crate-delivery",
            Status::Pending,
            "the sys crate's build.rs builds the engine from the source in the dev cache or links SUSSURRANTE_WHISPER_LIB_PATH; the prebuilt-object download of ADR 0006 (pinned SHA-256, docs.rs skip, SUSSURRANTE_WHISPER_MIRROR) is not built, so a crate from crates.io cannot build yet. It needs the core-v1.0.0 pin (docs/release-rust.md)",
        )
    });

    // 4. The guard against an accidental publish.
    // The sys and core crates inherit `publish` from the workspace (`publish.workspace = true`),
    // so the guard is also the root manifest's line.
    let says_publish_false = |m: &str| {
        m.lines()
            .any(|l| l.trim().replace(' ', "") == "publish=false")
    };
    let publish_false = manifest
        .as_ref()
        .map(|m| says_publish_false(m))
        .unwrap_or(true)
        || read(root, "Cargo.toml")
            .map(|m| says_publish_false(&m))
            .unwrap_or(false);
    out.push(if publish_false {
        check(
            "rust-crate-publish",
            Status::Pending,
            "`publish = false` stays on the three crates until the core is released and the build script delivers it; removing it (rust/Cargo.toml and the workspace's `[workspace.package]`) is the maintainer's release step (docs/release-rust.md)",
        )
    } else {
        check(
            "rust-crate-publish",
            Status::Pass,
            "neither rust/Cargo.toml nor the workspace manifest says publish = false any more",
        )
    });
    out
}

/// The read-only split repos of the Go packages and the Laravel Rust provider, and the split that
/// feeds them (#69, docs/release-packages.md). Counted apart like the Rust crate: ADR 0012 says
/// none of it blocks v1. The Rust language package has no split repo (it publishes from the
/// monorepo), so it is not here. The provider's repo name is a suggestion the maintainer may drop.
fn check_packages(root: &Path, repo: &str, host: &dyn Host) -> Vec<Check> {
    let owner = repo.split('/').next().unwrap_or(repo);
    let mut out = Vec::new();
    let staged = root
        .join("governance/split-repos/split-packages.yml")
        .is_file();
    let script = root.join(".github/scripts/split-package.sh").is_file();
    let live = root.join(".github/workflows/split-packages.yml").is_file();
    out.push(if !staged || !script {
        check(
            "pkg-split-live",
            Status::Fail,
            "governance/split-repos/split-packages.yml or .github/scripts/split-package.sh is missing",
        )
    } else if live {
        check(
            "pkg-split-live",
            Status::Pass,
            ".github/workflows/split-packages.yml is in the tree (governance/check.py keeps it identical to the staged one)",
        )
    } else {
        check(
            "pkg-split-live",
            Status::Pending,
            "the split of go/, laravel-go/ and laravel-rust/ is staged under governance/split-repos/, not live: the maintainer copies it to .github/workflows/ once the repos exist and the token reaches them (governance/README.md, \"New packages\")",
        )
    });
    for (name, what) in [
        ("whisper-go", "the Go language package's split repo, name fixed by its module path"),
        ("whisper-laravel-go", "the Laravel Go provider's split repo, name fixed by its module path"),
        ("whisper-laravel-rust", "the Laravel Rust provider's split repo, a suggested name the maintainer may change or drop"),
    ] {
        let id = format!("pkg-repo-{name}");
        out.push(match host.gh_get(&format!("repos/{owner}/{name}")) {
            Ok(_) => check(&id, Status::Pass, format!("{owner}/{name} exists ({what})")),
            Err(e) => gh_status(
                &id,
                e,
                &format!("{owner}/{name} does not exist yet ({what}; maintainer, #69)"),
            ),
        });
    }
    out
}

pub fn run_checks(root: &Path, repo: &str, host: &dyn Host) -> Vec<Check> {
    let mut v = vec![
        tags_check("tags-local", "in this clone", host.local_tags()),
        tags_check("tags-remote", "on origin", host.remote_tags()),
        check_releases(repo, host),
        check_core_version(root),
        check_goldens(root),
        check_pin(root),
        check_spec_version(root),
        check_constraints(root),
        check_upstream(root),
        check_ruleset_file(root),
        check_release_report(root),
        check_herd(root),
        check_bench(root),
        check_ci(repo, host),
        check_ruleset_imported(root, repo, host),
        check_environment(repo, host),
    ];
    v.extend(check_org_repos(repo, host));
    v.push(check_split_secret(repo, host));
    v.extend(check_rust(root));
    v.extend(check_packages(root, repo, host));
    v
}

/// The report, and whether any check failed. The Rust crate's items (`rust-` ids) and the new
/// packages' (`pkg-` ids) are counted apart: none of them blocks v1 (ADR 0012), so a pending one
/// never holds the v1 verdict back.
pub fn render(cs: &[Check]) -> (String, bool) {
    let apart = |c: &&Check| c.id.starts_with("rust-") || c.id.starts_with("pkg-");
    let v1: Vec<&Check> = cs.iter().filter(|c| !apart(c)).collect();
    let rust: Vec<&Check> = cs.iter().filter(|c| c.id.starts_with("rust-")).collect();
    let pkgs: Vec<&Check> = cs.iter().filter(|c| c.id.starts_with("pkg-")).collect();
    let count = |set: &[&Check], s| set.iter().filter(|c| c.status == s).count();
    let mut out = String::new();
    for c in cs {
        let tag = match c.status {
            Status::Pass => "pass   ",
            Status::Pending => "pending",
            Status::Unknown => "unknown",
            Status::Fail => "FAIL   ",
        };
        out.push_str(&format!("{tag}  {}: {}\n", c.id, c.detail));
    }
    let (p, w, u, f) = (
        count(&v1, Status::Pass),
        count(&v1, Status::Pending),
        count(&v1, Status::Unknown),
        count(&v1, Status::Fail),
    );
    out.push_str(&format!("{p} pass, {w} pending, {u} unknown, {f} fail\n"));
    if f == 0 && w == 0 && u == 0 {
        out.push_str("READY: every check passed (the maintainer's decisions in docs/release-v1.md are not machine-checkable)\n");
    } else {
        out.push_str("NOT READY: see docs/release-v1.md for what each pending, unknown or failed item needs\n");
    }
    let mut apart_failed = 0;
    for (label, set, doc) in [
        ("Rust crate", &rust, "docs/release-rust.md"),
        ("New packages", &pkgs, "docs/release-packages.md"),
    ] {
        if set.is_empty() {
            continue;
        }
        let (rp, rw, ru, rf) = (
            count(set, Status::Pass),
            count(set, Status::Pending),
            count(set, Status::Unknown),
            count(set, Status::Fail),
        );
        apart_failed += rf;
        let verdict = if rf == 0 && rw == 0 && ru == 0 {
            "READY"
        } else {
            "NOT READY"
        };
        out.push_str(&format!(
            "{label}: {verdict} ({rp} pass, {rw} pending, {ru} unknown, {rf} fail; it does not block v1, ADR 0012; {doc} says what is left)\n"
        ));
    }
    (out, f + apart_failed > 0)
}

pub fn gh_args(path: &str) -> Vec<String> {
    ["api", "--method", "GET", path].map(String::from).to_vec()
}

pub fn parse_ls_remote(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| l.split('\t').nth(1))
        .filter_map(|r| r.strip_prefix("refs/tags/"))
        .filter(|t| !t.ends_with("^{}"))
        .map(String::from)
        .collect()
}

struct Real<'a> {
    root: &'a Path,
    repo: &'a str,
    offline: bool,
}

impl Real<'_> {
    /// `git -C root` would walk up to an enclosing repository; the clone must be `root` itself.
    fn clone_root_is_toplevel(&self) -> Result<(), String> {
        let top = self.run_git(&["rev-parse", "--show-toplevel"])?;
        let same = fs::canonicalize(top.trim()).ok() == fs::canonicalize(self.root).ok();
        if same {
            Ok(())
        } else {
            Err(format!(
                "{} is not the top of a git work tree (it is inside {})",
                self.root.display(),
                top.trim()
            ))
        }
    }

    fn git(&self, args: &[&str]) -> Result<String, String> {
        self.clone_root_is_toplevel()?;
        self.run_git(args)
    }

    fn run_git(&self, args: &[&str]) -> Result<String, String> {
        let o = Command::new("git")
            .arg("-C")
            .arg(self.root)
            .args(args)
            .output()
            .map_err(|e| e.to_string())?;
        if o.status.success() {
            Ok(String::from_utf8_lossy(&o.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
        }
    }
}

impl Host for Real<'_> {
    fn local_tags(&self) -> Result<Vec<String>, String> {
        Ok(self
            .git(&["tag", "-l"])?
            .lines()
            .map(String::from)
            .collect())
    }
    fn remote_tags(&self) -> Result<Vec<String>, String> {
        if self.offline {
            return Err("--offline".into());
        }
        // The repository `--repo` names, not whatever `origin` is (no clone is needed for this).
        let url = format!("https://github.com/{}.git", self.repo);
        Ok(parse_ls_remote(&self.run_git(&[
            "ls-remote",
            "--tags",
            &url,
        ])?))
    }
    fn origin_main(&self) -> Result<String, String> {
        Ok(self
            .git(&["rev-parse", "--verify", "origin/main"])?
            .trim()
            .to_string())
    }
    fn gh_get(&self, path: &str) -> Result<String, GhError> {
        if self.offline {
            return Err(GhError::Unavailable("--offline".into()));
        }
        let o = Command::new("gh")
            .args(gh_args(path))
            .output()
            .map_err(|e| GhError::Unavailable(format!("gh: {e}")))?;
        if o.status.success() {
            return Ok(String::from_utf8_lossy(&o.stdout).into_owned());
        }
        let err = String::from_utf8_lossy(&o.stderr);
        if err.contains("404") {
            Err(GhError::NotFound)
        } else {
            Err(GhError::Unavailable(
                err.trim().lines().next().unwrap_or("failed").to_string(),
            ))
        }
    }
}

pub fn run(root: Option<std::path::PathBuf>, repo: &str, offline: bool) -> Result<(), String> {
    if !valid_repo(repo) {
        return Err(format!("--repo `{repo}` is not <owner>/<name>"));
    }
    let root = match root {
        Some(r) => r,
        None => crate::root::find_root()?,
    };
    let (text, failed) = render(&run_checks(
        &root,
        repo,
        &Real {
            root: &root,
            repo,
            offline,
        },
    ));
    print!("{text}");
    if failed {
        Err("the tree is not in a state to release from (a fail above)".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::{BTreeMap, HashMap};

    const TARGETS: [&str; 3] = ["linux-x86_64-v3", "linux-arm64-v8.2", "macos-arm64"];

    struct Fake {
        local: Result<Vec<String>, String>,
        remote: Result<Vec<String>, String>,
        main: Result<String, String>,
        gh: HashMap<String, Result<String, GhError>>,
        calls: RefCell<Vec<String>>,
    }

    impl Fake {
        /// The state of the repo today: no tags, no releases, nothing created on GitHub, CI green.
        fn today() -> Fake {
            let mut gh = HashMap::new();
            gh.insert("repos/o/r/releases?per_page=1".into(), Ok("[]".into()));
            gh.insert("repos/o/r/rulesets".into(), Ok("[]".into()));
            gh.insert(
                "repos/o/r/commits/abc123/check-runs?per_page=100&page=1".into(),
                Ok(r#"{"total_count":2,"check_runs":[{"status":"completed","conclusion":"success"},{"status":"completed","conclusion":"skipped"}]}"#.into()),
            );
            Fake {
                local: Ok(vec![]),
                remote: Ok(vec![]),
                main: Ok("abc123".into()),
                gh,
                calls: RefCell::new(vec![]),
            }
        }
        fn with(mut self, path: &str, body: Result<&str, GhError>) -> Fake {
            self.gh.insert(path.into(), body.map(str::to_string));
            self
        }
    }

    impl Host for Fake {
        fn local_tags(&self) -> Result<Vec<String>, String> {
            self.local.clone()
        }
        fn remote_tags(&self) -> Result<Vec<String>, String> {
            self.remote.clone()
        }
        fn origin_main(&self) -> Result<String, String> {
            self.main.clone()
        }
        fn gh_get(&self, path: &str) -> Result<String, GhError> {
            self.calls.borrow_mut().push(path.to_string());
            match self.gh.get(path) {
                Some(Ok(b)) => Ok(b.clone()),
                Some(Err(GhError::NotFound)) | None => Err(GhError::NotFound),
                Some(Err(GhError::Unavailable(m))) => Err(GhError::Unavailable(m.clone())),
            }
        }
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    /// A tree as it is today: core 0.0.0, unsealed goldens, no pin file, spec 1.0.
    fn tree() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        put(
            r,
            "Cargo.toml",
            "[workspace.package]\nversion = \"0.0.0\"\n",
        );
        for t in TARGETS {
            put(
                r,
                &format!("spec/conformance/goldens/0.0.0/{t}/MANIFEST.json"),
                r#"{"core_version":"0.0.0","released":false}"#,
            );
        }
        put(r, "spec/wire-format.md", "# Wire format (spec 1.0)\n");
        put(
            r,
            "php/tests/conformance/manifest.json",
            r#"{"package":"php","spec_version":"1.0"}"#,
        );
        put(r, "php/composer.json", r#"{"name":"sussurrante/whisper"}"#);
        put(
            r,
            "laravel/composer.json",
            r#"{"name":"sussurrante/whisper-laravel","require":{"sussurrante/whisper":"^1.0"},
               "repositories":[{"type":"path","url":"../php","options":{"versions":{"sussurrante/whisper":"1.0.0"}}}]}"#,
        );
        put(
            r,
            "governance/rulesets/release-tags.json",
            r#"{"name":"Release tags: maintainer only","target":"tag","conditions":{"ref_name":{"include":
               ["refs/tags/core-v*","refs/tags/php-v*","refs/tags/laravel-v*","refs/tags/go/v*"]}}}"#,
        );
        put(
            r,
            "docs/upstream-drafts/README.md",
            "| Draft | Post to | Register row | Posting notes |\n|---|---|---|---|\n| [`a.md`](a.md) | x | \"engine drops the softmax\" | n |\n",
        );
        put(r, "docs/upstream-drafts/a.md", "draft");
        put(
            r,
            "docs/upstream.md",
            "| Gap | Upstream | W | R |\n|---|---|---|---|\n| engine drops the softmax | not yet reported (draft: a.md) | w | r |\n",
        );
        put(
            r,
            ".github/scripts/publish-release.sh",
            "files+=(\"$dist/conformance-report.json\")\n",
        );
        put(
            r,
            "docs/support-matrix.md",
            "| Laravel Herd | ✅ | ✅ | Unverified (not yet run on a Mac) |\n",
        );
        put(r, "rust/README.md", "# Whisper for Rust\n");
        put(r, "rust/Cargo.toml", &rust_manifest("MIT"));
        for sys_or_core in ["core/whisper-sys", "core/whisper-core"] {
            put(
                r,
                &format!("{sys_or_core}/Cargo.toml"),
                &format!(
                    "[package]\nname = \"x\"\nlicense = \"{RUST_LICENSE}\"\npublish.workspace = true\n"
                ),
            );
        }
        put(r, "core/whisper-sys/build.rs", "fn main() {}\n");
        put(
            r,
            "governance/split-repos/split-packages.yml",
            "name: Split packages\n",
        );
        put(
            r,
            ".github/scripts/split-package.sh",
            "#!/usr/bin/env bash\n",
        );
        put(
            r,
            "docs/release-rust.md",
            "## crates.io names\n\n- `sussurrante-whisper-sys`\n- `sussurrante-whisper-core`\n- `sussurrante-whisper`\n",
        );
        d
    }

    /// The public crate's manifest as it stands: complete metadata, `publish = false`.
    fn rust_manifest(license: &str) -> String {
        format!(
            "[package]\nname = \"sussurrante-whisper\"\nversion = \"0.0.0\"\nrust-version = \"1.89\"\n\
             license = \"{license}\"\npublish = false\ndescription = \"d\"\n\
             repository = \"https://github.com/sussurrante/whisper\"\nreadme = \"README.md\"\n\
             keywords = [\"whisper\"]\ncategories = [\"multimedia::audio\"]\n\n[dependencies]\nserde = \"1\"\n"
        )
    }

    fn get<'a>(cs: &'a [Check], id: &str) -> &'a Check {
        cs.iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("no check {id}: {cs:#?}"))
    }
    fn status(root: &Path, host: &Fake, id: &str) -> Status {
        get(&run_checks(root, "o/r", host), id).status
    }

    fn pin(version: &str, tag: &str) -> String {
        let t: BTreeMap<&str, Value> = TARGETS
            .iter()
            .map(|t| (*t, serde_json::json!({"shared":{}, "static":{}})))
            .collect();
        serde_json::json!({"schema":1,"core_version":version,"tag":tag,"repository":"o/r","targets":t})
            .to_string()
    }

    #[test]
    fn today_has_no_failure_and_nothing_is_ready() {
        let d = tree();
        let cs = run_checks(d.path(), "o/r", &Fake::today());
        let bad: Vec<_> = cs.iter().filter(|c| c.status == Status::Fail).collect();
        assert!(bad.is_empty(), "{bad:#?}");
        assert_eq!(get(&cs, "core-version").status, Status::Pending);
        assert_eq!(get(&cs, "pin-file").status, Status::Pending);
        assert_eq!(get(&cs, "ci-main").status, Status::Pass);
        assert_eq!(get(&cs, "tags-local").status, Status::Pass);
    }

    #[test]
    fn the_rust_crate_is_checked_apart_and_says_what_is_left() {
        let d = tree();
        let cs = run_checks(d.path(), "o/r", &Fake::today());
        assert_eq!(get(&cs, "rust-crate-metadata").status, Status::Pass);
        // Names to claim, the build script's delivery of the prebuilt core and `publish = false`
        // are not done: each says what, and none is a failure.
        for id in [
            "rust-crate-names",
            "rust-crate-delivery",
            "rust-crate-publish",
        ] {
            assert_eq!(get(&cs, id).status, Status::Pending, "{id}");
        }
        assert!(get(&cs, "rust-crate-delivery").detail.contains("build.rs"));
    }

    #[test]
    fn the_new_split_repos_are_checked_apart_and_pending_until_the_maintainer_creates_them() {
        let d = tree();
        let cs = run_checks(d.path(), "o/r", &Fake::today());
        for id in [
            "pkg-repo-whisper-go",
            "pkg-repo-whisper-laravel-go",
            "pkg-repo-whisper-laravel-rust",
            "pkg-split-live",
        ] {
            assert_eq!(get(&cs, id).status, Status::Pending, "{id}");
        }
        assert!(get(&cs, "pkg-repo-whisper-go")
            .detail
            .contains("o/whisper-go does not exist"));
        // Created: pass. The live workflow: pass once its file is in .github/workflows/.
        let f = Fake::today()
            .with("repos/o/whisper-go", Ok("{}"))
            .with("repos/o/whisper-laravel-go", Ok("{}"));
        put(
            d.path(),
            ".github/workflows/split-packages.yml",
            "name: Split packages\n",
        );
        let cs = run_checks(d.path(), "o/r", &f);
        assert_eq!(get(&cs, "pkg-repo-whisper-go").status, Status::Pass);
        assert_eq!(get(&cs, "pkg-repo-whisper-laravel-go").status, Status::Pass);
        assert_eq!(
            get(&cs, "pkg-repo-whisper-laravel-rust").status,
            Status::Pending
        );
        assert_eq!(get(&cs, "pkg-split-live").status, Status::Pass);
    }

    #[test]
    fn the_staged_split_and_its_script_must_exist() {
        let d = tree();
        std::fs::remove_file(d.path().join("governance/split-repos/split-packages.yml")).unwrap();
        let cs = run_checks(d.path(), "o/r", &Fake::today());
        assert_eq!(get(&cs, "pkg-split-live").status, Status::Fail);
        let d = tree();
        std::fs::remove_file(d.path().join(".github/scripts/split-package.sh")).unwrap();
        let cs = run_checks(d.path(), "o/r", &Fake::today());
        assert_eq!(get(&cs, "pkg-split-live").status, Status::Fail);
    }

    #[test]
    fn offline_the_new_repos_are_unknown_not_pending() {
        let d = tree();
        let f = Fake::today().with(
            "repos/o/whisper-go",
            Err(GhError::Unavailable("offline".into())),
        );
        let cs = run_checks(d.path(), "o/r", &f);
        assert_eq!(get(&cs, "pkg-repo-whisper-go").status, Status::Unknown);
    }

    #[test]
    fn the_rust_crates_metadata_must_be_complete_and_the_core_crates_carry_the_licence() {
        let d = tree();
        let metadata = |d: &tempfile::TempDir| {
            get(
                &run_checks(d.path(), "o/r", &Fake::today()),
                "rust-crate-metadata",
            )
            .status
        };
        assert_eq!(metadata(&d), Status::Pass);
        put(
            d.path(),
            "rust/Cargo.toml",
            &rust_manifest("MIT").replace("description = \"d\"\n", ""),
        );
        assert_eq!(metadata(&d), Status::Fail, "no description");
        put(d.path(), "rust/Cargo.toml", &rust_manifest("MIT"));
        put(
            d.path(),
            "core/whisper-sys/Cargo.toml",
            "[package]\nlicense.workspace = true\n",
        );
        assert_eq!(
            metadata(&d),
            Status::Fail,
            "sys carries the combined expression"
        );
        put(
            d.path(),
            "core/whisper-sys/Cargo.toml",
            &format!("[package]\nlicense = \"{RUST_LICENSE}\"\n"),
        );
        put(
            d.path(),
            "core/whisper-core/Cargo.toml",
            "[package]\nlicense = \"MIT\"\n",
        );
        assert_eq!(metadata(&d), Status::Fail, "so does core");
        put(
            d.path(),
            "core/whisper-core/Cargo.toml",
            &format!("[package]\nlicense = \"{RUST_LICENSE}\"\n"),
        );
        assert_eq!(metadata(&d), Status::Pass);
        std::fs::remove_file(d.path().join("rust/README.md")).unwrap();
        assert_eq!(
            metadata(&d),
            Status::Fail,
            "the readme the manifest names is missing"
        );
    }

    #[test]
    fn the_rust_crates_steps_pass_when_they_are_done() {
        let d = tree();
        put(
            d.path(),
            "core/whisper-sys/build.rs",
            "// the download route: SUSSURRANTE_WHISPER_MIRROR\n",
        );
        put(
            d.path(),
            "rust/Cargo.toml",
            &rust_manifest("MIT").replace("publish = false\n", ""),
        );
        // The route without the pin of a released core is not enough to publish.
        let cs = run_checks(d.path(), "o/r", &Fake::today());
        assert_eq!(get(&cs, "rust-crate-delivery").status, Status::Pending);
        assert!(get(&cs, "rust-crate-delivery")
            .detail
            .contains("core-pin.json"));
        put(d.path(), "core/whisper-sys/core-pin.json", "{}");
        let cs = run_checks(d.path(), "o/r", &Fake::today());
        assert_eq!(get(&cs, "rust-crate-delivery").status, Status::Pass);
        assert_eq!(get(&cs, "rust-crate-publish").status, Status::Pass);
        // The names are the maintainer's to claim: the tree cannot show it.
        assert_eq!(get(&cs, "rust-crate-names").status, Status::Pending);
    }

    #[test]
    fn publish_stays_pending_while_the_workspace_still_forbids_it_for_the_sys_and_core_crates() {
        let d = tree();
        put(
            d.path(),
            "Cargo.toml",
            "[workspace.package]\nversion = \"0.0.0\"\npublish = false\n",
        );
        put(
            d.path(),
            "rust/Cargo.toml",
            &rust_manifest("MIT").replace("publish = false\n", ""),
        );
        let cs = run_checks(d.path(), "o/r", &Fake::today());
        assert_eq!(get(&cs, "rust-crate-publish").status, Status::Pending);
    }

    #[test]
    fn the_rust_crate_never_holds_the_v1_verdict() {
        let check = |id: &str, status| Check {
            id: id.into(),
            status,
            detail: String::new(),
        };
        let cs = vec![
            check("a", Status::Pass),
            check("rust-crate-names", Status::Pending),
        ];
        let (text, failed) = render(&cs);
        assert!(!failed);
        assert!(text.contains("READY: every check passed"), "{text}");
        assert!(
            text.contains("1 pass, 0 pending, 0 unknown, 0 fail"),
            "{text}"
        );
        assert!(text.contains("Rust crate: NOT READY"), "{text}");
        assert!(text.contains("1 pending"), "{text}");
        // A violated invariant in the crate is still a failure.
        let cs = vec![
            check("a", Status::Pass),
            check("rust-crate-metadata", Status::Fail),
        ];
        assert!(render(&cs).1);
        // All of it passed: both say so.
        let cs = vec![
            check("a", Status::Pass),
            check("rust-crate-metadata", Status::Pass),
        ];
        let (text, _) = render(&cs);
        assert!(text.contains("Rust crate: READY"), "{text}");
    }

    #[test]
    fn the_new_packages_never_hold_the_v1_verdict_either() {
        let check = |id: &str, status| Check {
            id: id.into(),
            status,
            detail: String::new(),
        };
        let cs = vec![
            check("a", Status::Pass),
            check("pkg-repo-whisper-go", Status::Pending),
        ];
        let (text, failed) = render(&cs);
        assert!(!failed);
        assert!(text.contains("READY: every check passed"), "{text}");
        assert!(
            text.contains("1 pass, 0 pending, 0 unknown, 0 fail"),
            "{text}"
        );
        assert!(text.contains("New packages: NOT READY"), "{text}");
        assert!(!text.contains("Rust crate:"), "{text}");
        // A violated invariant there is still a failure; the Rust line is unchanged.
        let cs = vec![
            check("a", Status::Pass),
            check("pkg-split-live", Status::Fail),
        ];
        assert!(render(&cs).1);
        let cs = vec![
            check("a", Status::Pass),
            check("rust-crate-metadata", Status::Pass),
            check("pkg-repo-whisper-go", Status::Pass),
        ];
        let (text, _) = render(&cs);
        assert!(text.contains("Rust crate: READY"), "{text}");
        assert!(text.contains("New packages: READY"), "{text}");
    }

    #[test]
    fn any_release_tag_fails_locally_and_remotely() {
        let d = tree();
        for tag in [
            "core-v1.0.0",
            "php-v1.0.0",
            "laravel-v1.0.0",
            "go/v1.0.0",
            "v1.0.0",
        ] {
            let mut f = Fake::today();
            f.local = Ok(vec![tag.into()]);
            assert_eq!(status(d.path(), &f, "tags-local"), Status::Fail, "{tag}");
            let mut f = Fake::today();
            f.remote = Ok(vec![tag.into()]);
            assert_eq!(status(d.path(), &f, "tags-remote"), Status::Fail, "{tag}");
        }
        let mut f = Fake::today();
        f.local = Ok(vec!["some-other-tag".into()]);
        assert_eq!(status(d.path(), &f, "tags-local"), Status::Pass);
        let mut f = Fake::today();
        f.remote = Err("no network".into());
        assert_eq!(status(d.path(), &f, "tags-remote"), Status::Unknown);
    }

    #[test]
    fn an_existing_release_fails() {
        let d = tree();
        let f = Fake::today().with(
            "repos/o/r/releases?per_page=1",
            Ok(r#"[{"tag_name":"core-v1.0.0"}]"#),
        );
        assert_eq!(status(d.path(), &f, "releases"), Status::Fail);
    }

    #[test]
    fn core_version_and_its_goldens() {
        let d = tree();
        put(
            d.path(),
            "Cargo.toml",
            "[workspace.package]\nversion = \"1.0.0\"\n",
        );
        let f = Fake::today();
        assert_eq!(status(d.path(), &f, "core-version"), Status::Pass);
        // 1.0.0 has no goldens yet: CI blesses them.
        assert_eq!(status(d.path(), &f, "goldens"), Status::Pending);
        for t in TARGETS {
            put(
                d.path(),
                &format!("spec/conformance/goldens/1.0.0/{t}/MANIFEST.json"),
                r#"{"core_version":"1.0.0","released":false}"#,
            );
        }
        assert_eq!(status(d.path(), &f, "goldens"), Status::Pass);
        put(
            d.path(),
            "spec/conformance/goldens/1.0.0/macos-arm64/MANIFEST.json",
            r#"{"core_version":"1.0.0","released":true}"#,
        );
        assert_eq!(
            status(d.path(), &f, "goldens"),
            Status::Fail,
            "sealed with no tag"
        );
        fs::remove_dir_all(d.path().join("spec/conformance/goldens/1.0.0/macos-arm64")).unwrap();
        assert_eq!(
            status(d.path(), &f, "goldens"),
            Status::Fail,
            "a target is missing"
        );
        put(
            d.path(),
            "Cargo.toml",
            "[workspace.package]\nversion = \"1.2.0\"\n",
        );
        assert_eq!(status(d.path(), &f, "core-version"), Status::Fail);
    }

    #[test]
    fn pin_file_states() {
        let d = tree();
        put(
            d.path(),
            "Cargo.toml",
            "[workspace.package]\nversion = \"1.0.0\"\n",
        );
        let f = Fake::today();
        let p = "php/resources/core-pin.json";
        assert_eq!(status(d.path(), &f, "pin-file"), Status::Pending);
        put(d.path(), p, &pin("1.0.0", "core-v1.0.0"));
        assert_eq!(status(d.path(), &f, "pin-file"), Status::Pass);
        put(d.path(), p, &pin("1.0.0", "core-v1.0.0-dryrun"));
        assert_eq!(
            status(d.path(), &f, "pin-file"),
            Status::Fail,
            "dry-run pin"
        );
        put(d.path(), p, &pin("0.0.0", "core-v0.0.0"));
        assert_eq!(
            status(d.path(), &f, "pin-file"),
            Status::Fail,
            "another version"
        );
        put(d.path(), p, "not json");
        assert_eq!(status(d.path(), &f, "pin-file"), Status::Fail);
        put(
            d.path(),
            p,
            r#"{"schema":1,"core_version":"1.0.0","tag":"core-v1.0.0","repository":"o/r","targets":{}}"#,
        );
        assert_eq!(status(d.path(), &f, "pin-file"), Status::Fail, "no targets");
    }

    #[test]
    fn spec_version_must_agree() {
        let d = tree();
        let f = Fake::today();
        assert_eq!(status(d.path(), &f, "spec-version"), Status::Pass);
        put(
            d.path(),
            "php/tests/conformance/manifest.json",
            r#"{"spec_version":"1.1"}"#,
        );
        assert_eq!(status(d.path(), &f, "spec-version"), Status::Fail);
    }

    #[test]
    fn package_constraints_must_agree() {
        let d = tree();
        let f = Fake::today();
        assert_eq!(status(d.path(), &f, "package-constraints"), Status::Pass);
        put(
            d.path(),
            "php/composer.json",
            r#"{"name":"x","version":"1.0.0"}"#,
        );
        assert_eq!(
            status(d.path(), &f, "package-constraints"),
            Status::Fail,
            "version key"
        );
        put(d.path(), "php/composer.json", r#"{"name":"x"}"#);
        put(
            d.path(),
            "laravel/composer.json",
            r#"{"require":{"sussurrante/whisper":"^2.0"},"repositories":[]}"#,
        );
        assert_eq!(status(d.path(), &f, "package-constraints"), Status::Fail);
    }

    #[test]
    fn upstream_rows() {
        let d = tree();
        let f = Fake::today();
        assert_eq!(
            status(d.path(), &f, "upstream-rows"),
            Status::Pending,
            "not posted yet"
        );
        put(
            d.path(),
            "docs/upstream.md",
            "| engine drops the softmax | [#9](https://x/9) | w | r |\n",
        );
        assert_eq!(status(d.path(), &f, "upstream-rows"), Status::Pass);
        put(
            d.path(),
            "docs/upstream.md",
            "| something else | x | w | r |\n",
        );
        assert_eq!(
            status(d.path(), &f, "upstream-rows"),
            Status::Fail,
            "row missing"
        );
    }

    #[test]
    fn ruleset_file_names_the_four_families() {
        let d = tree();
        let f = Fake::today();
        assert_eq!(status(d.path(), &f, "ruleset-file"), Status::Pass);
        put(
            d.path(),
            "governance/rulesets/release-tags.json",
            r#"{"name":"n","target":"tag","conditions":{"ref_name":{"include":["refs/tags/core-v*"]}}}"#,
        );
        assert_eq!(status(d.path(), &f, "ruleset-file"), Status::Fail);
    }

    #[test]
    fn the_publish_set_must_carry_a_conformance_report() {
        let d = tree();
        let f = Fake::today();
        assert_eq!(status(d.path(), &f, "release-report"), Status::Pass);
        put(
            d.path(),
            ".github/scripts/publish-release.sh",
            "files+=(SHA256SUMS)\n",
        );
        assert_eq!(status(d.path(), &f, "release-report"), Status::Pending);
    }

    #[test]
    fn ci_on_main() {
        let d = tree();
        let path = "repos/o/r/commits/abc123/check-runs?per_page=100&page=1";
        let run = |body: &str| status(d.path(), &Fake::today().with(path, Ok(body)), "ci-main");
        let one = |s: &str, c: &str| {
            format!(r#"{{"total_count":1,"check_runs":[{{"status":"{s}","conclusion":{c}}}]}}"#)
        };
        assert_eq!(run(&one("completed", "\"failure\"")), Status::Fail);
        assert_eq!(run(&one("completed", "\"cancelled\"")), Status::Fail);
        assert_eq!(run(&one("in_progress", "null")), Status::Pending);
        assert_eq!(run(r#"{"total_count":0,"check_runs":[]}"#), Status::Pending);
        let f = Fake::today().with(path, Err(GhError::Unavailable("no gh".into())));
        assert_eq!(status(d.path(), &f, "ci-main"), Status::Unknown);
        let mut f = Fake::today();
        f.main = Err("no origin/main".into());
        assert_eq!(status(d.path(), &f, "ci-main"), Status::Unknown);
    }

    #[test]
    fn ci_and_secrets_are_read_across_pages() {
        let d = tree();
        let run = |ok: bool| {
            format!(
                r#"{{"status":"completed","conclusion":"{}"}}"#,
                if ok { "success" } else { "failure" }
            )
        };
        let page = |n: usize, last_ok: bool| {
            let mut v: Vec<String> = (0..n - 1).map(|_| run(true)).collect();
            v.push(run(last_ok));
            format!(r#"{{"total_count":117,"check_runs":[{}]}}"#, v.join(","))
        };
        let base = "repos/o/r/commits/abc123/check-runs?per_page=100&page=";
        // 117 runs, all green: two pages, and the check can pass.
        let f = Fake::today()
            .with(&format!("{base}1"), Ok(&page(100, true)))
            .with(&format!("{base}2"), Ok(&page(17, true)));
        assert_eq!(status(d.path(), &f, "ci-main"), Status::Pass);
        // A failure beyond the first hundred is seen.
        let f = Fake::today()
            .with(&format!("{base}1"), Ok(&page(100, true)))
            .with(&format!("{base}2"), Ok(&page(17, false)));
        assert_eq!(status(d.path(), &f, "ci-main"), Status::Fail);
        // The secret on the second page is found.
        let names: Vec<String> = (0..100).map(|i| format!(r#"{{"name":"S{i}"}}"#)).collect();
        let f = Fake::today()
            .with(
                "repos/o/r/actions/secrets?per_page=100&page=1",
                Ok(&format!(r#"{{"secrets":[{}]}}"#, names.join(","))),
            )
            .with(
                "repos/o/r/actions/secrets?per_page=100&page=2",
                Ok(r#"{"secrets":[{"name":"SPLIT_PUSH_TOKEN"}]}"#),
            );
        assert_eq!(
            status(d.path(), &f, "secret-split-push-token"),
            Status::Pass
        );
    }

    #[test]
    fn the_report_must_be_a_file_in_the_publish_list() {
        let d = tree();
        let f = Fake::today();
        let script = ".github/scripts/publish-release.sh";
        put(
            d.path(),
            script,
            "# a conformance-report is wanted here\necho conformance-report\nfiles+=(SHA256SUMS)\n",
        );
        assert_eq!(status(d.path(), &f, "release-report"), Status::Pending);
        put(
            d.path(),
            script,
            "files+=(\"$dist/SHA256SUMS\" \"$dist/conformance-report-$version.json\")\n",
        );
        assert_eq!(status(d.path(), &f, "release-report"), Status::Pass);
    }

    #[test]
    fn repo_names_are_validated() {
        for ok in ["sussurrante/whisper", "a.b/c_d-e"] {
            assert!(valid_repo(ok), "{ok}");
        }
        for bad in [
            "", "x", "a/b/c", "a/b c", "a/b;rm", "../x", "a/b?x=1", "-a/b",
        ] {
            assert!(!valid_repo(bad), "{bad}");
        }
    }

    #[test]
    fn github_side_prerequisites() {
        let d = tree();
        let f = Fake::today();
        assert_eq!(status(d.path(), &f, "ruleset-imported"), Status::Pending);
        assert_eq!(status(d.path(), &f, "environment-release"), Status::Pending);
        assert_eq!(status(d.path(), &f, "repo-.github"), Status::Pending);
        assert_eq!(status(d.path(), &f, "repo-whisper-php"), Status::Pending);
        assert_eq!(
            status(d.path(), &f, "secret-split-push-token"),
            Status::Pending
        );

        let f = Fake::today()
            .with(
                "repos/o/r/rulesets",
                Ok(r#"[{"name":"Release tags: maintainer only","target":"tag","enforcement":"active"}]"#),
            )
            .with(
                "repos/o/r/environments/release",
                Ok(r#"{"protection_rules":[{"type":"required_reviewers"}]}"#),
            )
            .with("repos/o/whisper-php", Ok("{}"))
            .with(
                "repos/o/r/actions/secrets?per_page=100&page=1",
                Ok(r#"{"secrets":[{"name":"SPLIT_PUSH_TOKEN"}]}"#),
            );
        assert_eq!(status(d.path(), &f, "ruleset-imported"), Status::Pass);
        assert_eq!(status(d.path(), &f, "environment-release"), Status::Pass);
        assert_eq!(status(d.path(), &f, "repo-whisper-php"), Status::Pass);
        assert_eq!(
            status(d.path(), &f, "secret-split-push-token"),
            Status::Pass
        );

        // An environment with no required reviewer would let `publish` run unattended.
        let f = Fake::today().with(
            "repos/o/r/environments/release",
            Ok(r#"{"protection_rules":[]}"#),
        );
        assert_eq!(status(d.path(), &f, "environment-release"), Status::Fail);
        // A disabled ruleset is not in force.
        let f = Fake::today().with(
            "repos/o/r/rulesets",
            Ok(r#"[{"name":"Release tags: maintainer only","target":"tag","enforcement":"disabled"}]"#),
        );
        assert_eq!(status(d.path(), &f, "ruleset-imported"), Status::Fail);
        let f = Fake::today().with(
            "repos/o/r/actions/secrets?per_page=100&page=1",
            Err(GhError::Unavailable("HTTP 403".into())),
        );
        assert_eq!(
            status(d.path(), &f, "secret-split-push-token"),
            Status::Unknown
        );
    }

    #[test]
    fn maintainer_measurements() {
        let d = tree();
        let f = Fake::today();
        assert_eq!(status(d.path(), &f, "herd-check"), Status::Pending);
        assert_eq!(status(d.path(), &f, "bench-figures"), Status::Pending);
        put(
            d.path(),
            "docs/support-matrix.md",
            "| Laravel Herd | ✅ | ✅ | Supported (run 2027-01-02) |\n",
        );
        put(
            d.path(),
            "bench/results/1.0.0/macos-arm64/2027-01-02.md",
            "x",
        );
        assert_eq!(status(d.path(), &f, "herd-check"), Status::Pass);
        assert_eq!(status(d.path(), &f, "bench-figures"), Status::Pass);
    }

    #[test]
    fn offline_makes_the_github_checks_unknown_not_failed() {
        let d = tree();
        let h = Offline(Fake::today());
        let cs = run_checks(d.path(), "o/r", &h);
        for id in [
            "tags-remote",
            "releases",
            "ci-main",
            "ruleset-imported",
            "environment-release",
        ] {
            assert_eq!(get(&cs, id).status, Status::Unknown, "{id}");
        }
        assert!(cs.iter().all(|c| c.status != Status::Fail));
    }

    fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
        fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            for e in fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    out.insert(
                        format!("{}/", p.strip_prefix(root).unwrap().display()),
                        vec![],
                    );
                    walk(&p, root, out);
                } else {
                    out.insert(
                        p.strip_prefix(root).unwrap().display().to_string(),
                        fs::read(&p).unwrap(),
                    );
                }
            }
        }
        let mut m = BTreeMap::new();
        walk(root, root, &mut m);
        m
    }

    #[test]
    fn it_changes_nothing_and_asks_github_with_get_only() {
        let d = tree();
        put(
            d.path(),
            "php/resources/core-pin.json",
            &pin("0.0.0", "core-v0.0.0"),
        );
        let before = snapshot(d.path());
        let f = Fake::today();
        let _ = run_checks(d.path(), "o/r", &f);
        assert_eq!(snapshot(d.path()), before, "the tree changed");
        let calls = f.calls.borrow();
        assert!(!calls.is_empty());
        assert!(calls.iter().all(|p| p.starts_with("repos/")), "{calls:?}");
        // The real host builds every call as an explicit GET, never with a body or -f/-F.
        assert_eq!(
            gh_args("repos/o/r/rulesets"),
            ["api", "--method", "GET", "repos/o/r/rulesets"]
        );
    }

    #[test]
    fn tag_lines_from_ls_remote() {
        let out =
            "aaa\trefs/tags/core-v1.0.0\nbbb\trefs/tags/core-v1.0.0^{}\nccc\trefs/tags/go/v1.0.0\n";
        assert_eq!(parse_ls_remote(out), ["core-v1.0.0", "go/v1.0.0"]);
    }

    #[test]
    fn the_summary_counts_and_the_verdict() {
        let cs = vec![
            Check {
                id: "a".into(),
                status: Status::Pass,
                detail: String::new(),
            },
            Check {
                id: "b".into(),
                status: Status::Pending,
                detail: String::new(),
            },
        ];
        let (text, failed) = render(&cs);
        assert!(!failed);
        assert!(
            text.contains("1 pass, 1 pending, 0 unknown, 0 fail"),
            "{text}"
        );
        assert!(text.contains("NOT READY"), "{text}");
        let all = vec![Check {
            id: "a".into(),
            status: Status::Pass,
            detail: String::new(),
        }];
        assert!(render(&all).0.contains("READY: every check passed"));
    }

    /// `--offline`: the same host with everything outside the clone unreachable.
    struct Offline(Fake);
    impl Host for Offline {
        fn local_tags(&self) -> Result<Vec<String>, String> {
            self.0.local_tags()
        }
        fn remote_tags(&self) -> Result<Vec<String>, String> {
            Err("offline".into())
        }
        fn origin_main(&self) -> Result<String, String> {
            self.0.origin_main()
        }
        fn gh_get(&self, _: &str) -> Result<String, GhError> {
            Err(GhError::Unavailable("offline".into()))
        }
    }
}
