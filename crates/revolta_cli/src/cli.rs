//! Command tree and global options.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::commands::{AnalyzeArgs, CompareArgs, ExtractLeanArgs, SolveArgs, VerifyArgs, VizArgs};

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
#[command(about = "The Revolta PTX analysis engine.")]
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
    /// Parse a PTX file and check for syntax errors
    Parse {
        /// PTX file to parse
        file: PathBuf,

        /// Also lower every kernel entry, printing `LOWERED <kernel>` or
        /// `UNSUPPORTED <kernel>: <error>` per entry (exit 1 if any does not lower)
        #[arg(long)]
        lower: bool,
    },

    /// Symbolically execute a kernel: detect races/deadlocks and print the
    /// symbolic output tensors
    Analyze(AnalyzeArgs),

    /// Check two kernels for semantic equivalence (each is also checked for
    /// data races/deadlocks). Arrays/params/globals are shared by both
    /// kernels unless a `--block2`/`--grid2` override is given.
    Compare(CompareArgs),

    /// Check one kernel against a math spec (and for races/deadlocks). SPEC is a `.spec` path, or
    /// inline spec source if no such file exists; every array with a spec output equation must be a
    /// declared output array of the kernel.
    Verify(VerifyArgs),

    /// Run a kernel through the interpreter its extension names (`.ptx` NVIDIA PTX, `.s` AMD
    /// gfx950 assembly, `.py` Trainium NKI) and, given a spec, check its outputs against it with
    /// the canonical solver.
    Solve(SolveArgs),

    /// Extract proof obligations after checking the kernel's available graph evidence
    Extract {
        #[command(subcommand)]
        format: ExtractFormat,
    },

    /// Build the event-graph viewer: one self-contained HTML page over a store of recorded runs
    /// (`just viz` records every revolta_pipeline test into one, then builds the page)
    Viz(VizArgs),
}

#[derive(Subcommand)]
pub(crate) enum ExtractFormat {
    /// Write Lean 4 proof obligations; fail on detected races, deadlocks or incomplete checks
    Lean(ExtractLeanArgs),
}
