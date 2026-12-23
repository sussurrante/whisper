//! `cargo xtask`: the single entry point for everyday repo tasks.
//!
//! `registry` and `spec` do real work; the other subcommands are stubs until
//! their tickets land.

mod bench;
mod binary_check;
mod conformance;
mod fetch;
#[path = "../../whisper-sys/partial_link.rs"]
mod partial_link;
mod registry;
mod release;
mod root;
mod spec;
mod static_object;

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "xtask",
    about = "Everyday tasks for the sussurrante/whisper monorepo"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build the Native core (shared and static archives)
    Core {
        #[command(subcommand)]
        task: CoreTask,
    },
    /// Run the conformance cases against one package (`core`: the reference driver)
    Conformance {
        #[command(subcommand)]
        task: ConformanceTask,
    },
    /// Check the specification's schemas against their examples
    Spec {
        #[command(subcommand)]
        task: SpecTask,
    },
    /// Serve the fake mirror used by model-management and install cases (`--help` lists its flags)
    #[command(disable_help_flag = true)]
    Mirror {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// The Native core release pipeline's tooling (the workflow only runs it)
    Release {
        #[command(subcommand)]
        task: release::ReleaseTask,
    },
    /// The benchmark (#48): one local command; its output is INDICATIVE unless `--publish`
    /// (the maintainer, named idle hardware, the whole plan). See bench/README.md
    Bench {
        /// The hardware's name, as it will be published
        #[arg(long)]
        machine: Option<String>,
        /// Write bench/results/<core version>/<target>/<date>.{jsonl,md}: needs --machine, the whole plan, at least 5 repeats, an idle machine, never CI
        #[arg(long)]
        publish: bool,
        /// Repeats per cell (default: the plan's 5)
        #[arg(long)]
        repeats: Option<u32>,
        /// Only this plan model (repeatable)
        #[arg(long = "model")]
        models: Vec<String>,
        /// Only this plan fixture (repeatable)
        #[arg(long = "fixture")]
        fixtures: Vec<String>,
        /// Only this adapter: library, ffi, process, whisper-cli (repeatable)
        #[arg(long = "adapter")]
        adapters: Vec<String>,
        /// Skip the queue-throughput shapes
        #[arg(long)]
        no_queue: bool,
        /// A smoke run: tiny, en_clean, 2 repeats, no queue
        #[arg(long)]
        quick: bool,
        /// Write the run here instead of target/bench/<timestamp>
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Keep copies of `registry.json` identical to `spec/registry.json`
    Registry {
        #[command(subcommand)]
        task: RegistryTask,
    },
}

#[derive(Subcommand)]
enum RegistryTask {
    /// Fail if any copy of `registry.json` differs from the source of truth
    Check {
        /// Repo root (default: found from the current directory)
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Overwrite each existing copy with `spec/registry.json`
    Sync {
        /// Repo root (default: found from the current directory)
        #[arg(long)]
        root: Option<PathBuf>,
    },
}

type RegistryOp = fn(&std::path::Path) -> Result<(), String>;

fn run_registry(task: RegistryTask) -> ExitCode {
    let (root, op): (Option<PathBuf>, RegistryOp) = match task {
        RegistryTask::Check { root } => (root, registry::check),
        RegistryTask::Sync { root } => (root, registry::sync),
    };
    let result = match root {
        Some(r) => Ok(r),
        None => root::find_root(),
    }
    .and_then(|r| op(&r));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask registry: {e}");
            ExitCode::FAILURE
        }
    }
}

#[derive(Subcommand)]
enum ConformanceTask {
    /// Run the core reference driver, then judge its output against the committed goldens
    Core {
        /// Regenerate this core version's goldens for this target (the only way a golden is written)
        #[arg(long, conflicts_with_all = ["seal", "check"])]
        bless: bool,
        /// Regenerate in memory and compare byte for byte with the committed goldens, writing nothing (works on a sealed version)
        #[arg(long)]
        check: bool,
        /// Mark this core version's goldens released: they become immutable
        #[arg(long, conflicts_with = "check")]
        seal: bool,
    },
    /// Fail if a core version sealed on the base commit has any golden or manifest changed since
    Sealed {
        /// The commit to compare with (default: the merge-base with origin/main)
        #[arg(long)]
        base: Option<String>,
    },
    /// Write the generated fixtures under spec/conformance/fixtures, or verify them
    Fixtures {
        /// Only verify the committed files; write nothing
        #[arg(long)]
        check: bool,
    },
    /// The PHP Whisper SDK's conformance driver over the FFI adapter (`PHP` names a binary with
    /// ext-ffi) or, with `--adapter process`, over the process adapter (any `PHP`)
    Php {
        /// The adapter the driver runs every transcription with
        #[arg(long, value_parser = ["ffi", "process"], default_value = "ffi")]
        adapter: String,
        /// Use the cdylib in this directory (the shared archive, unpacked) instead of building one;
        /// the goldens are those of the core its `sussurrante-whisper info` reports
        #[arg(long)]
        core_dir: Option<PathBuf>,
    },
    /// The shipped CLI binary itself, through the process adapter's file-only surface
    Cli {
        /// The `sussurrante-whisper` binary (from the shared archive)
        #[arg(long)]
        cli: PathBuf,
    },
    /// The Laravel provider (no driver; its smoke test is separate)
    Laravel,
    /// The Rust crate's conformance driver, through the crate's public API (the library adapter)
    Rust,
    /// The Go module's conformance driver, through the module's public API (the FFI adapter, purego)
    Go,
}

fn run_spec(task: SpecTask) -> ExitCode {
    match task {
        SpecTask::Check => {
            let problems = match root::find_root() {
                Ok(root) => spec::check(&root),
                Err(e) => vec![e],
            };
            for p in &problems {
                eprintln!("xtask spec: {p}");
            }
            if problems.is_empty() {
                println!("xtask spec: ok");
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

#[derive(Subcommand)]
enum SpecTask {
    /// Every schema accepts its valid examples and rejects its invalid ones
    Check,
}

#[derive(Subcommand)]
enum CoreTask {
    /// Build the Native core for the host target
    Build,
    /// Enforce the glibc floor on Linux release binaries by symbol versions (ADR 0005)
    CheckLinuxBinary {
        /// Highest `GLIBC_` version a binary may need
        #[arg(long, default_value = "2.28")]
        glibc_floor: String,
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Check the partially linked object `whisper-sys` builds (ADR 0006): only the shim's C
    /// symbols global, no GOMP_* or C++ runtime symbol left to the final link
    CheckStaticObject {
        /// `wsp_inputs.txt` from whisper-sys's build output directory
        #[arg(long)]
        inputs: PathBuf,
        /// `libwsp_engine.a`
        archive: PathBuf,
    },
    /// Link the same inputs again, the shipped way or a deliberately wrong one (`no-localize`,
    /// `no-libomp`, `no-runtime`), and check the result; exits 1 when the check finds a problem
    RelinkStaticObject {
        #[arg(long)]
        inputs: PathBuf,
        #[arg(long, default_value = "shipped")]
        variant: String,
        /// Scratch directory for the new object
        #[arg(long)]
        out: PathBuf,
    },
    /// Fetch and verify the engine source, the `base` model and the fixture into the cache
    Fetch {
        /// Only verify what is already in the cache; download nothing
        #[arg(long)]
        check: bool,
        /// Also fetch this registry model (repeatable); `base` is always fetched
        #[arg(long = "model")]
        models: Vec<String>,
    },
}

fn finish(what: &str, result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask {what}: {e}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let what = match Cli::parse().command {
        Command::Registry { task } => return run_registry(task),
        Command::Release { task } => return finish("release", release::run(task)),
        Command::Bench {
            machine,
            publish,
            repeats,
            models,
            fixtures,
            adapters,
            no_queue,
            quick,
            out,
        } => {
            return finish(
                "bench",
                root::find_root().and_then(|r| {
                    bench::run_bench(
                        &r,
                        bench::Options {
                            machine,
                            publish,
                            repeats,
                            models,
                            fixtures,
                            adapters,
                            no_queue,
                            quick,
                            out,
                        },
                    )
                }),
            )
        }
        Command::Spec { task } => return run_spec(task),
        Command::Core {
            task: CoreTask::Fetch { check, models },
        } => {
            let result = root::find_root().and_then(|r| fetch::run(&r, check, &models));
            return match result {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("xtask core fetch: {e}");
                    ExitCode::FAILURE
                }
            };
        }
        Command::Core {
            task: CoreTask::CheckLinuxBinary { glibc_floor, files },
        } => {
            return finish(
                "core check-linux-binary",
                binary_check::run(&files, &glibc_floor),
            )
        }
        Command::Core {
            task: CoreTask::CheckStaticObject { inputs, archive },
        } => {
            return finish(
                "core check-static-object",
                static_object::check(&inputs, &archive),
            )
        }
        Command::Core {
            task:
                CoreTask::RelinkStaticObject {
                    inputs,
                    variant,
                    out,
                },
        } => {
            return finish(
                "core relink-static-object",
                static_object::relink(&inputs, &variant, &out),
            )
        }
        Command::Core {
            task: CoreTask::Build,
        } => "core build".to_string(),
        Command::Conformance { task } => match task {
            ConformanceTask::Core { bless, check, seal } => {
                return finish("conformance core", conformance::core(bless, check, seal))
            }
            ConformanceTask::Sealed { base } => {
                return finish("conformance sealed", conformance::sealed(base))
            }
            ConformanceTask::Fixtures { check } => {
                return finish("conformance fixtures", conformance::fixtures(check))
            }
            ConformanceTask::Php { core_dir, adapter } => {
                return finish("conformance php", conformance::php(core_dir, &adapter))
            }
            ConformanceTask::Cli { cli } => {
                return finish("conformance cli", conformance::cli(&cli))
            }
            ConformanceTask::Laravel => "conformance laravel".to_string(),
            ConformanceTask::Rust => return finish("conformance rust", conformance::rust()),
            ConformanceTask::Go => return finish("conformance go", conformance::go()),
        },
        Command::Mirror { args } => {
            return match ::conformance::mirror::cli::run(&args) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("xtask mirror: {e}");
                    ExitCode::from(2)
                }
            }
        }
    };
    eprintln!("xtask {what}: not implemented yet");
    ExitCode::FAILURE
}
