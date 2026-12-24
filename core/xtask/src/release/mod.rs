//! `cargo xtask release`: the pieces of the Native core release pipeline that are code, so
//! that they can be tested on a laptop: what a tag means, the goldens rules (a patch
//! reproduces the previous goldens, a seal needs a release), the drift report, the archives,
//! the notices and the pin file. The workflow (`.github/workflows/release.yml`) only runs them.

mod archive;
pub use archive::{conformance_release, ConformanceRelease};
mod drift;
mod goldens;
mod notices;
mod plan;
mod readiness;

use clap::Subcommand;
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum ReleaseTask {
    /// Read a `core-v<version>[-dryrun]` tag: print `version=` and `dry_run=` lines (for
    /// `$GITHUB_OUTPUT`), and refuse a tag that doesn't name the workspace's version
    Plan {
        #[arg(long)]
        tag: String,
        /// The workspace `Cargo.toml` (default: the repo's)
        #[arg(long)]
        manifest: Option<PathBuf>,
    },
    /// A core patch must reproduce the previous sealed core's goldens byte for byte; a minor
    /// or major needs a signed-off drift report. Engine-free: it compares committed goldens
    CheckPatch {
        #[arg(long)]
        version: Option<String>,
        #[arg(long)]
        goldens_root: Option<PathBuf>,
        /// Where signed-off drift reports live (`<previous>-to-<new>.md`)
        #[arg(long)]
        drift_dir: Option<PathBuf>,
    },
    /// Sealing is a release step: a sealed goldens directory needs its `core-v<version>` tag,
    /// all targets sealed, and golden hashes matching the manifest
    CheckSeals {
        #[arg(long)]
        goldens_root: Option<PathBuf>,
        /// The git repository holding the tags (default: the repo root)
        #[arg(long)]
        git_dir: Option<PathBuf>,
        /// Don't require the tag: for the release workflow's scratch copy, which it seals before
        /// the tag's release exists (hashes and all-targets-sealed are still checked)
        #[arg(long)]
        allow_untagged: bool,
    },
    /// Pack a built core directory as its own never-published release for a test: the shared
    /// archive under `<out>/core-v<version>/` (the fake mirror's `--core-dir`) and the pin file
    /// `<out>/core-pin.json` (give it to the SDK as `SUSSURRANTE_WHISPER_TEST_PIN`). Prints
    /// `core_dir=` and `pin=` lines. It is scratch, never a release (hard rule 6)
    DevRelease {
        /// The directory with the built cdylib and CLI (default: target/debug)
        #[arg(long)]
        lib_dir: Option<PathBuf>,
        /// A built libwsp_engine.a for the static archive (default: a stand-in)
        #[arg(long)]
        object: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Copy the manifests the release workflow sealed into the goldens tree (they may differ
    /// from the committed ones in `released` only)
    ApplySeal {
        #[arg(long)]
        goldens_root: Option<PathBuf>,
        /// The workflow's `sealed-goldens` artifact: `<target>/MANIFEST.json`
        #[arg(long)]
        bundle: PathBuf,
    },
    /// The drift report between two core versions' goldens, as Markdown for the maintainer to
    /// sign off (a `Signed off:` line, saved as docs/drift/<previous>-to-<new>.md)
    Drift {
        #[arg(long)]
        goldens_root: Option<PathBuf>,
        #[arg(long)]
        previous: String,
        #[arg(long)]
        new: String,
        /// Write the report here instead of stdout
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Is the tree ready for the first v1 release? Read-only: pass / pending / unknown / fail per
    /// prerequisite (no tags, versions, pin file, spec version, CI on main, the maintainer's
    /// GitHub setup, ...). Never creates, writes or tags anything; exits 1 only on a `fail`
    /// (docs/release-v1.md)
    Readiness {
        /// The repository root (default: the one above the current directory)
        #[arg(long)]
        root: Option<PathBuf>,
        /// The GitHub repository whose state is read
        #[arg(long, default_value = "sussurrante/whisper")]
        repo: String,
        /// Do not look at GitHub or the remote: those checks say `unknown`
        #[arg(long)]
        offline: bool,
    },
    /// Make one of a target's two archives (ADR 0006), flat and reproducible; prints its
    /// `sha256sum` line
    Package {
        /// `shared` (cdylib, CLI, licence, notices) or `static` (the Rust object, licence, notices)
        #[arg(long)]
        kind: String,
        #[arg(long)]
        version: String,
        #[arg(long)]
        target: String,
        #[arg(long)]
        cli: Option<PathBuf>,
        #[arg(long)]
        cdylib: Option<PathBuf>,
        /// `libwsp_engine.a`, the partially linked object
        #[arg(long)]
        object: Option<PathBuf>,
        #[arg(long)]
        license: PathBuf,
        #[arg(long)]
        notices: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Generate the pin file (the version, and per target each archive's SHA-256 and the
    /// SHA-256 of the files the SDKs verify before every load) from the archives themselves
    PinFile {
        /// The directory holding the archives
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        version: String,
        #[arg(long)]
        tag: String,
        #[arg(long, default_value = "sussurrante/whisper")]
        repository: String,
        /// Comma-separated target ids; every one needs both archives
        #[arg(long, default_value = "linux-x86_64-v3,linux-arm64-v8.2,macos-arm64")]
        targets: String,
        /// Record each target's goldens digest from here (the sealed manifests)
        #[arg(long)]
        goldens_root: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        /// Fail unless `--out` already is exactly what the archives say
        #[arg(long)]
        check: bool,
    },
    /// Assemble THIRD_PARTY_NOTICES for one archive and check it says what ADR 0006 and #27 Q7
    /// require (whisper.cpp/ggml, libomp with the LLVM exception, libstdc++ on Linux, and the
    /// exact crates.io version of each Symphonia crate)
    Notices {
        /// `shared` or `static`
        #[arg(long)]
        kind: String,
        /// `linux` or `macos`
        #[arg(long)]
        platform: String,
        /// The hand-kept C/C++ entries (core/notices/native.md)
        #[arg(long)]
        native: PathBuf,
        /// cargo-about's output (shared only)
        #[arg(long)]
        rust: Option<PathBuf>,
        /// Cargo.lock, to check every Symphonia crate by exact version (shared only)
        #[arg(long)]
        lock: Option<PathBuf>,
        /// LICENSE.TXT of the pinned openmp source tarball
        #[arg(long)]
        libomp_license: PathBuf,
        /// LICENSE of the pinned engine source
        #[arg(long)]
        engine_license: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
}

fn repo_path(given: Option<PathBuf>, rel: &str) -> Result<PathBuf, String> {
    match given {
        Some(p) => Ok(p),
        None => Ok(crate::root::find_root()?.join(rel)),
    }
}

pub fn run(task: ReleaseTask) -> Result<(), String> {
    match task {
        ReleaseTask::Plan { tag, manifest } => plan::run(&tag, manifest),
        ReleaseTask::Readiness {
            root,
            repo,
            offline,
        } => readiness::run(root, &repo, offline),
        ReleaseTask::DevRelease {
            lib_dir,
            object,
            out,
        } => {
            let lib_dir = repo_path(lib_dir, "target/debug")?;
            let release = conformance_release(&lib_dir, &out, object.as_deref())?;
            println!("core_dir={}", release.core_dir.display());
            println!("pin={}", release.pin.display());
            Ok(())
        }
        ReleaseTask::ApplySeal {
            goldens_root,
            bundle,
        } => goldens::apply_seal(
            &repo_path(goldens_root, "spec/conformance/goldens")?,
            &bundle,
        ),
        ReleaseTask::Drift {
            goldens_root,
            previous,
            new,
            out,
        } => {
            let r = drift::report(
                &repo_path(goldens_root, "spec/conformance/goldens")?,
                &previous,
                &new,
            )?;
            match out {
                Some(p) => std::fs::write(&p, r).map_err(|e| format!("{}: {e}", p.display())),
                None => {
                    print!("{r}");
                    Ok(())
                }
            }
        }
        ReleaseTask::Package {
            kind,
            version,
            target,
            cli,
            cdylib,
            object,
            license,
            notices,
            out,
        } => archive::package(&archive::Package {
            kind,
            version,
            target,
            cli,
            cdylib,
            object,
            license,
            notices,
            out,
        }),
        ReleaseTask::PinFile {
            dir,
            version,
            tag,
            repository,
            targets,
            goldens_root,
            out,
            check,
        } => archive::pin_file(
            &archive::Pin {
                dir: &dir,
                version: &version,
                tag: &tag,
                repository: &repository,
                targets: targets
                    .split(',')
                    .filter(|t| !t.is_empty())
                    .map(String::from)
                    .collect(),
                goldens_root: goldens_root.as_deref(),
            },
            &out,
            check,
        ),
        ReleaseTask::Notices {
            kind,
            platform,
            native,
            rust,
            lock,
            libomp_license,
            engine_license,
            out,
        } => notices::run(&notices::Notices {
            kind,
            platform,
            native,
            rust,
            lock,
            libomp_license,
            engine_license,
            out,
        }),
        ReleaseTask::CheckSeals {
            goldens_root,
            git_dir,
            allow_untagged,
        } => goldens::check_seals(
            &repo_path(goldens_root, "spec/conformance/goldens")?,
            &repo_path(git_dir, ".")?,
            allow_untagged,
        ),
        ReleaseTask::CheckPatch {
            version,
            goldens_root,
            drift_dir,
        } => {
            let version = match version {
                Some(v) => v,
                None => plan::workspace_version(&repo_path(None, "Cargo.toml")?)?,
            };
            goldens::check_patch(
                &repo_path(goldens_root, "spec/conformance/goldens")?,
                &version,
                &repo_path(drift_dir, "docs/drift")?,
            )
        }
    }
}
