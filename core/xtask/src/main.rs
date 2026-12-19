//! `cargo xtask`: the single entry point for everyday repo tasks.
//!
//! Every subcommand is a stub for now; later tickets fill them in.

use clap::{Parser, Subcommand, ValueEnum};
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
