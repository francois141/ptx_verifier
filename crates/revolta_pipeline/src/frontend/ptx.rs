//! NVIDIA PTX: `revolta_ptx_analysis`'s abstract interpreter, which records the event graph of
//! its candidate execution.

use revolta_common::logging::info;
use revolta_common::timing::timed;
use revolta_ptx_analysis::frontend::ascii::AsAscii;
use revolta_ptx_analysis::frontend::parse::Parser;
use revolta_ptx_analysis::{PtxAnalysisConfig, analyze};

use super::Frontend;
use crate::types::{FrontendError, KernelExecution, PtxFrontend};

impl Frontend for PtxFrontend {
    type Config = PtxAnalysisConfig;

    /// The default kernel is the module's first entry.
    fn execute(
        &self,
        source: &str,
        kernel: Option<&str>,
        config: PtxAnalysisConfig,
    ) -> Result<KernelExecution, FrontendError> {
        let ascii = source
            .as_bytes()
            .as_ascii_slice()
            .ok_or_else(|| FrontendError::Parse {
                title: "PTX source contains a non-ASCII character".into(),
                message: None,
                span: None,
            })?;

        let (module, parse) = timed(|| Parser::new(ascii).parse_module());
        let module = module.map_err(|e| FrontendError::Parse {
            title: e.error.title().into(),
            message: e.error.message(),
            span: e.span,
        })?;

        info!(
            "[analysis] kernel '{}': computing the candidate execution and extracting its event graph",
            kernel.unwrap_or("(first entry)")
        );

        let (analysis, execute) = timed(|| analyze(&module, kernel, config));
        let analysis = analysis.map_err(|e| FrontendError::Analysis(e.to_string()))?;

        let parts = analysis.into_parts();

        Ok(KernelExecution {
            outputs: parts.outputs.map_err(|why| why.to_string()),
            graph: parts.graph,
            parse,
            execute,
        })
    }
}
