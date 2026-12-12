//! AMD gfx950 assembly: `revolta_amd_analysis` runs workgroup 0 of the kernel and records its
//! event graph (its LDS accesses, waits and barriers).

use revolta_amd_analysis::frontend::parse::parse_kernel;
use revolta_amd_analysis::{AmdAnalysisConfig, Terminal, analyze};
use revolta_common::logging::info;
use revolta_common::timing::timed;

use super::{Frontend, kernel_name};
use crate::types::{AmdFrontend, FrontendError, KernelExecution};

impl Frontend for AmdFrontend {
    type Config = AmdAnalysisConfig;

    /// The default kernel is the source's only `.amdhsa_kernel` descriptor.
    fn execute(
        &self,
        source: &str,
        kernel: Option<&str>,
        config: AmdAnalysisConfig,
    ) -> Result<KernelExecution, FrontendError> {
        let name = kernel_name(kernel, || descriptors(source))?;

        let (parsed, parse) = timed(|| parse_kernel(source, &name));
        let parsed = parsed.map_err(|message| FrontendError::Parse {
            title: "AMD assembly parse error".into(),
            message: Some(message),
            span: None,
        })?;

        let (x, y, z) = config.launch.workgroup_size;

        info!(
            "[analysis] AMD kernel '{name}': running workgroup 0 ({x}x{y}x{z} work-items) and \
             extracting its event graph"
        );

        let (result, execute) =
            timed(|| analyze(&parsed, &config.launch, &config.kernarg, &config.arrays));
        let result = result.map_err(|e| FrontendError::Analysis(e.to_string()))?;

        let written = result
            .symbolic_outputs
            .ok_or_else(|| match &result.terminal {
                Terminal::Aborted { wave, pc, error } => {
                    let opcode = parsed
                        .instructions
                        .get(pc.0 as usize)
                        .map_or("?", |instruction| instruction.opcode.as_str());

                    format!(
                        "wave {} aborted at instruction {} ({opcode}): {error}",
                        wave.0, pc.0
                    )
                }
                Terminal::Completed => "the run completed without outputs".into(),
            });

        Ok(KernelExecution {
            outputs: written,
            graph: result.graph,
            parse,
            execute,
        })
    }
}

/// The kernels `source`'s `.amdhsa_kernel` descriptors name.
fn descriptors(source: &str) -> Vec<String> {
    source
        .lines()
        .filter_map(|line| {
            let (directive, name) = line.trim().split_once(char::is_whitespace)?;
            (directive == ".amdhsa_kernel").then(|| name.trim().to_string())
        })
        .collect()
}
