//! Command tree and global options.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::commands::{ExtractLeanArgs, SolveArgs};

/// Log level for controlling output verbosity
#[cfg(feature = "logging")]
#[derive(Debug, Clone, Copy, Default, clap::ValueEnum)]
pub(crate) enum LogLevel {
    /// Only show errors
    Error,
    /// Show warnings and errors
    #[default]
    Warn,
    /// Show info, warnings, and errors
    Info,
    /// Show debug output and above
    Debug,
    /// Show all log output including trace
    Trace,
}

#[cfg(feature = "logging")]
impl From<LogLevel> for log::LevelFilter {
    fn from(level: LogLevel) -> Self {
        match level {
            LogLevel::Error => log::LevelFilter::Error,
            LogLevel::Warn => log::LevelFilter::Warn,
            LogLevel::Info => log::LevelFilter::Info,
            LogLevel::Debug => log::LevelFilter::Debug,
            LogLevel::Trace => log::LevelFilter::Trace,
        }
    }
}

#[derive(Parser)]
#[command(name = "revolta")]
#[command(about = "The Revolta kernel analysis engine.")]
#[command(version)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Commands,

    /// Log level for output verbosity
    #[cfg(feature = "logging")]
    #[arg(long, value_enum, default_value = "warn", global = true)]
    pub(crate) log_level: LogLevel,

    /// Directory for per-run log files
    #[arg(long, global = true, default_value = "revolta-logs")]
    pub(crate) log_dir: PathBuf,

    /// Don't write a per-run log file
    #[arg(long, global = true)]
    pub(crate) no_log_file: bool,
}

#[derive(Subcommand)]
pub(crate) enum Commands {
    /// Run a kernel through the interpreter its extension names (`.ptx` NVIDIA PTX, `.s` AMD
    /// gfx950 assembly, `.py` Trainium NKI) and, given a spec, check its outputs against it with
    /// the canonical solver.
    Solve(SolveArgs),

    /// Extract proof obligations after checking the kernel's event graph
    Extract {
        #[command(subcommand)]
        format: ExtractFormat,
    },
}

#[derive(Subcommand)]
pub(crate) enum ExtractFormat {
    /// Write Lean 4 proof obligations; fail on detected races, deadlocks or incomplete checks
    Lean(ExtractLeanArgs),
}
