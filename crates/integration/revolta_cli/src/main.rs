//! Revolta CLI: `solve <file>` (any ISA's kernel, optionally checked against a spec) and
//! `extract lean <file>` (graph checks followed by Lean proof obligations).

mod cli;
mod commands;
mod config;
mod output;
mod spec;

use std::process::ExitCode;

use clap::Parser;
use revolta_common::run_log;

use cli::{Cli, Commands, ExtractFormat};
use commands::{cmd_extract_lean, cmd_solve};

fn main() -> ExitCode {
    let cli = Cli::parse();

    let command_name = match &cli.command {
        Commands::Solve(_) => "solve",
        Commands::Extract { .. } => "extract lean",
    };
    let mut log = run_log::RunLog::open(&cli.log_dir, command_name, cli.no_log_file);

    #[cfg(feature = "logging")]
    env_logger::Builder::new()
        .filter_level(cli.log_level.into())
        .format_timestamp(None)
        .format_target(false)
        .target(env_logger::Target::Pipe(log.tee(std::io::stderr())))
        .init();

    let code = match cli.command {
        Commands::Solve(args) => cmd_solve(args, &mut log),
        Commands::Extract {
            format: ExtractFormat::Lean(args),
        } => cmd_extract_lean(args, &mut log),
    };

    if let Some(path) = log.path() {
        eprintln!("log: {}", path.display());
    }
    code
}
