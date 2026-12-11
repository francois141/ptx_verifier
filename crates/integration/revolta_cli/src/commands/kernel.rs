//! Kernel execution shared by the solve and Lean extraction commands.

use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use clap::Args;
use revolta_common::file_cache::FileCache;
use revolta_common::report::{Report, report_error};
use revolta_common::run_log;
use revolta_equivalence::EquivCheckOptions;
use revolta_equivalence::check::EquivCheckReport;
use revolta_equivalence::equiv::DEFAULT_RECYCLE_TERMS;
use revolta_expr::symbolic_simplified::rewrite::Rewrites;
use revolta_pipeline::{
    DEFAULT_LEAN_NAMESPACE, FrontendError, FrontendTimes, GraphEvidence, Isa, LeanSolution,
    Solution, Solver, Solvers, SpecCheckTimes, claim, domain,
};
use revolta_ptx_analysis::LaunchFile;

use crate::config::{LaunchArgs, launch_config};
use crate::output::{
    exit_code, print_decision, print_graph_conclusion, print_graph_report, print_outputs,
    print_spec_check, write_exprs,
};
use crate::spec::{SpecSource, dim_values, load_spec};

#[derive(Args)]
struct KernelArgs {
    /// Kernel file: `.ptx`, `.s` (AMD gfx950 assembly) or `.py` (Trainium NKI)
    file: PathBuf,

    /// Kernel name (defaults to the file's first PTX entry, or its only AMD or NKI kernel)
    #[arg(short, long)]
    kernel: Option<String>,

    #[command(flatten)]
    launch: LaunchArgs,

    /// Spec to check the outputs against: a .spec path, or inline spec source if no such file
    /// exists (or the launch file's "spec"). Without one, the kernel is only run (and, for PTX,
    /// race checked).
    #[arg(long)]
    spec: Option<String>,

    /// Concrete value for a spec `dim`: "NAME=VALUE". Repeatable.
    #[arg(long = "dim", value_name = "NAME=VALUE", requires = "spec")]
    dims: Vec<String>,

    /// Print up to N elements of each output array
    #[arg(long, default_value_t = 8)]
    print_outputs: u64,

    /// Write the output expressions to this file in the `.vexpr` text format
    #[arg(long, value_name = "FILE")]
    emit_exprs: Option<PathBuf>,
}

#[derive(Args)]
pub(crate) struct SolveArgs {
    #[command(flatten)]
    input: KernelArgs,

    /// Check at most this many elements per output array (0 = all)
    #[arg(long, default_value_t = 0)]
    sample: u64,

    /// Confirm every verdict with the f64 numeric oracle
    #[arg(long)]
    verify_numeric: bool,

    /// Recycle the VC intern tables past this many interned terms (0 = never)
    #[arg(long, default_value_t = DEFAULT_RECYCLE_TERMS)]
    recycle_terms: usize,

    /// Run the solve phase N times (fresh session each; later iterations must agree)
    #[arg(long, default_value_t = NonZeroUsize::MIN)]
    iterations: NonZeroUsize,

    /// Compare the outputs as extracted, without the activation rewrites
    #[arg(long)]
    no_rewrites: bool,
}

#[derive(Args)]
pub(crate) struct ExtractLeanArgs {
    #[command(flatten)]
    input: KernelArgs,

    /// Claim each element within this absolute tolerance, a rational such as 1/1000
    /// (default: claim equality)
    #[arg(long, value_name = "Q")]
    tolerance: Option<String>,

    /// Claim only the inputs within this bound in absolute value, a rational such as 88
    /// (default: every real input)
    #[arg(long, value_name = "Q")]
    input_bound: Option<String>,

    /// Lean module to write (default: FILE's stem, `.lean`, in the current directory)
    #[arg(short, long, alias = "lean-out", value_name = "FILE")]
    output: Option<PathBuf>,
}

enum KernelAction {
    Solve(EquivCheckOptions),
    ExtractLean {
        tolerance: Option<String>,
        input_bound: Option<String>,
        output: Option<PathBuf>,
    },
}

pub(crate) fn cmd_solve(args: SolveArgs, log: &mut run_log::RunLog) -> ExitCode {
    let options = EquivCheckOptions {
        sample: args.sample,
        verify_numeric: args.verify_numeric,
        recycle_terms: args.recycle_terms,
        iterations: args.iterations,
        rewrites: if args.no_rewrites {
            Rewrites::Disabled
        } else {
            Rewrites::Activations
        },
    };
    cmd_run(args.input, KernelAction::Solve(options), log)
}

pub(crate) fn cmd_extract_lean(args: ExtractLeanArgs, log: &mut run_log::RunLog) -> ExitCode {
    cmd_run(
        args.input,
        KernelAction::ExtractLean {
            tolerance: args.tolerance,
            input_bound: args.input_bound,
            output: args.output,
        },
        log,
    )
}

fn cmd_run(args: KernelArgs, action: KernelAction, log: &mut run_log::RunLog) -> ExitCode {
    let command = match &action {
        KernelAction::Solve(_) => "solve",
        KernelAction::ExtractLean { .. } => "extract lean",
    };
    let file = &args.file;
    let Some(isa) = Isa::of_path(file) else {
        eprintln!(
            "error: {} is not a kernel file Revolta reads (.ptx, .s or .py)",
            file.display()
        );
        return ExitCode::FAILURE;
    };
    let LaunchFile {
        kernel: launch_kernel,
        spec: launch_spec,
        config,
    } = match launch_config(&args.launch) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("error: {}", e);
            return ExitCode::FAILURE;
        }
    };
    let kernel = args.kernel.as_deref().or(launch_kernel.as_deref());
    let spec = match (&args.spec, &launch_spec) {
        (Some(_), Some(file)) => {
            eprintln!(
                "error: two specs: --spec and the launch file's \"spec\" ({}); give one",
                file.path.display()
            );
            return ExitCode::FAILURE;
        }
        (Some(arg), None) => dim_values(&args.dims)
            .and_then(|dims| load_spec(SpecSource::Argument(arg), &dims))
            .map(Some),
        (None, Some(file)) => {
            let dims = file.dims.clone().into_iter().collect();
            load_spec(SpecSource::File(&file.path), &dims).map(Some)
        }
        (None, None) => Ok(None),
    };
    let spec = match spec {
        Ok(spec) => spec,
        Err(code) => return code,
    };
    if spec.is_none() && matches!(&action, KernelAction::ExtractLean { .. }) {
        eprintln!("error: extract lean needs a spec: --spec, or the launch file's \"spec\"");
        return ExitCode::FAILURE;
    }
    let mut files = FileCache::new();
    let source = match files.read(file) {
        Ok(contents) => contents.to_string(),
        Err(e) => {
            eprintln!("error: failed to read {}: {}", file.display(), e);
            return ExitCode::FAILURE;
        }
    };

    println!("{}: {} kernel", file.display(), isa.name());
    let start = Instant::now();
    let solvers = match &action {
        KernelAction::Solve(_) => Solvers::Canonical,
        KernelAction::ExtractLean { .. } => Solvers::CanonicalAndLean,
    };
    let mut run = match isa.frontend().analyze(&source, kernel, config, solvers) {
        Ok(run) => run,
        Err(FrontendError::Parse {
            title,
            message,
            span: Some(span),
        }) => {
            let _ = report_error(
                &mut std::io::stderr(),
                &files,
                Report {
                    path: Some(file),
                    span: Some(span),
                    title: &title,
                    message: message.as_deref(),
                },
            );
            return ExitCode::FAILURE;
        }
        Err(e) => {
            eprintln!("error: {}", e);
            log.record(&format!("{command} {}: FAILED: {}", file.display(), e));
            return ExitCode::FAILURE;
        }
    };
    let exec_secs = start.elapsed().as_secs_f64();
    println!("  time: {:.3}s", exec_secs);
    print_outputs(&run.outputs, args.print_outputs);
    match &run.graph {
        GraphEvidence::Checked { graph, report } => {
            print_graph_report("kernel", graph, report, &source)
        }
        GraphEvidence::NotRecorded => println!(
            "kernel: race freedom not checked: the {} interpreter records no memory events",
            isa.name()
        ),
    }

    // Build the whole module only after the shared extraction guard accepts the run.
    // In particular, a rejected kernel must not create or overwrite an output file.
    let extracted = if let KernelAction::ExtractLean {
        tolerance,
        input_bound,
        ..
    } = &action
    {
        let stated = claim(tolerance.as_deref()).and_then(|claim| {
            let solver = Solver::Lean {
                claim,
                domain: domain(input_bound.as_deref())?,
                namespace: DEFAULT_LEAN_NAMESPACE.to_string(),
                prover: None,
            };
            let spec = spec.as_ref().expect("extraction requires a spec");
            match run.solve(spec, &solver).map_err(|e| e.to_string())? {
                Solution::Lean(LeanSolution::Stated(challenge)) => Ok(challenge),
                solution => Err(run.decide(&solution).evidence.join("; ")),
            }
        });
        match stated {
            Ok(challenge) => Some(challenge),
            Err(e) => {
                eprintln!("error: Lean extraction failed: {e}");
                log.record(&format!("{command} {}: FAILED: {e}", file.display()));
                return ExitCode::FAILURE;
            }
        }
    } else {
        None
    };
    if let (Some(path), Ok(exprs)) = (&args.emit_exprs, &run.outputs) {
        if let Err(e) = write_exprs(path, exprs) {
            eprintln!("error: failed to write {}: {}", path.display(), e);
            return ExitCode::FAILURE;
        }
        println!("Wrote output expressions to {}", path.display());
    }
    if let (Some(challenge), KernelAction::ExtractLean { output, .. }) = (extracted, &action) {
        let path = output.clone().unwrap_or_else(|| {
            PathBuf::from(file.file_stem().unwrap_or_default()).with_extension("lean")
        });
        if let Err(e) = std::fs::write(&path, &challenge.module) {
            eprintln!("error: failed to write {}: {}", path.display(), e);
            return ExitCode::FAILURE;
        }
        println!(
            "Wrote {} Lean proof obligation(s) to {} (proofs still required)",
            challenge.statements,
            path.display()
        );
        log.record(&format!(
            "{command} {}: wrote {}",
            file.display(),
            path.display()
        ));
        return ExitCode::SUCCESS;
    }

    let Some(spec) = spec else {
        return match &run.graph {
            GraphEvidence::Checked { report, .. } => {
                let (verdict, name) = print_graph_conclusion(report);
                log.record(&format!("solve {}: {}", file.display(), name));
                exit_code(verdict)
            }
            GraphEvidence::NotRecorded if run.outputs.is_ok() => {
                println!("OUTPUTS EXTRACTED (no spec given, nothing checked)");
                log.record(&format!("solve {}: outputs extracted", file.display()));
                ExitCode::SUCCESS
            }
            GraphEvidence::NotRecorded => {
                log.record(&format!("solve {}: no outputs", file.display()));
                ExitCode::FAILURE
            }
        };
    };

    let vc_start = Instant::now();
    let KernelAction::Solve(options) = action else {
        unreachable!("Lean extraction returned above")
    };
    let solver = Solver::Canonical(options);
    let solution = match run.solve(&spec, &solver) {
        Ok(solution) => solution,
        Err(e) => {
            eprintln!("error: {}", e);
            return ExitCode::FAILURE;
        }
    };
    let vc_secs = vc_start.elapsed().as_secs_f64();
    if let Solution::Canonical {
        verdict,
        report,
        times,
    } = &solution
    {
        print_spec_check("solve", verdict, report.as_ref(), exec_secs, vc_secs, log);
        if let Some(report) = report {
            print_stages(&run.times, times, report);
        }
    }
    let decision = run.decide(&solution);
    log.record(&format!(
        "solve {}: {}",
        file.display(),
        decision.verdict.name()
    ));
    print_decision(&decision)
}

/// Each stage's seconds, in pipeline order: `time:` is the frontend's four plus their glue, and
/// `VC check:` the solver's five plus its index-set check, sampling and freeing.
fn print_stages(frontend: &FrontendTimes, solver: &SpecCheckTimes, report: &EquivCheckReport) {
    let stages = [
        ("parse", frontend.parse),
        ("execute", frontend.execute),
        ("graph", frontend.graph),
        ("lift", frontend.lift),
        ("unfold", solver.unfold),
        ("rewrite", solver.rewrite),
        ("pair", report.pair_time),
        ("group", report.group_time),
        ("decide", report.check_time()),
    ];
    let line: Vec<String> = stages
        .iter()
        .map(|(name, time)| format!("{name} {:.3}s", time.as_secs_f64()))
        .collect();
    println!("stages: {}", line.join("  "));
}
