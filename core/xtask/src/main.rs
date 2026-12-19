//! `cargo xtask`: the single entry point for everyday repo tasks.
//!
//! Every subcommand is a stub for now; later tickets fill them in.

mod registry;

use clap::{Parser, Subcommand, ValueEnum};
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
    /// Run the conformance cases against one language package
    Conformance {
        /// The package under test
        #[arg(value_enum)]
        package: Package,
    },
    /// Serve the fake mirror used by model-management and install cases
    Mirror,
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
        None => registry::find_root(),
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

/// A language package, or the Laravel provider.
#[derive(Clone, Copy, ValueEnum)]
enum Package {
    Php,
    Laravel,
    Rust,
    Go,
}

#[derive(Subcommand)]
enum CoreTask {
    /// Build the Native core for the host target
    Build,
}

fn main() -> ExitCode {
    let what = match Cli::parse().command {
        Command::Registry { task } => return run_registry(task),
        Command::Core {
            task: CoreTask::Build,
        } => "core build".to_string(),
        Command::Conformance { package } => format!(
            "conformance {}",
            package
                .to_possible_value()
                .expect("no skipped variants")
                .get_name()
        ),
        Command::Mirror => "mirror".to_string(),
    };
    eprintln!("xtask {what}: not implemented yet");
    ExitCode::FAILURE
}
