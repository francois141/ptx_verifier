//! NVIDIA PTX: `revolta_ptx_analysis`'s abstract interpreter, then the graph branch's checks over
//! the event graph it records.

use revolta_ptx_analysis::AnalysisConfig;
use revolta_ptx_analysis::frontend::ascii::AsAscii;
use revolta_ptx_analysis::frontend::parse::Parser;

use super::{Frontend, FrontendError, GraphEvidence, KernelRun, Solvers};
use crate::kernel::verify_kernel;
use crate::stages::{FrontendTimes, timed};

pub struct PtxFrontend;

impl Frontend for PtxFrontend {
    /// The default kernel is the module's first entry.
    fn analyze(
        &self,
        source: &str,
        kernel: Option<&str>,
        launch: AnalysisConfig,
        solvers: Solvers,
    ) -> Result<KernelRun, FrontendError> {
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

        let verified = verify_kernel(&module, kernel, launch)
            .map_err(|e| FrontendError::Analysis(e.to_string()))?;
        let parts = verified.analysis.into_parts();

        Ok(KernelRun::new(
            parts.outputs.map_err(|why| why.to_string()),
            GraphEvidence::Checked {
                graph: Box::new(parts.graph),
                report: Box::new(verified.graph),
            },
            FrontendTimes {
                parse,
                execute: verified.execute_time,
                graph: verified.graph_time,
                lift: Default::default(),
            },
            solvers,
        ))
    }
}
