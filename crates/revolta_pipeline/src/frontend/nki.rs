//! AWS Trainium NKI: `revolta_trainium_analysis` lowers the `@nki.jit` kernel and executes it
//! for the call its config describes (by default the parameter shapes its own `assert
//! param.shape == (...)`s state), recording the event graph of its instructions under the
//! config's ordering policy.

use revolta_common::timing::timed;
use revolta_trainium_analysis::frontend::error::ParseError;
use revolta_trainium_analysis::frontend::parse::jit_functions;
use revolta_trainium_analysis::{
    Execution, TrainiumAnalysisConfig, evaluate, lower_kernel, record_graph,
};

use super::{Frontend, kernel_name};
use crate::types::{FrontendError, KernelExecution, NkiFrontend};

impl Frontend for NkiFrontend {
    type Config = TrainiumAnalysisConfig;

    /// The default kernel is the source's only `@nki.jit` function.
    fn execute(
        &self,
        source: &str,
        kernel: Option<&str>,
        config: TrainiumAnalysisConfig,
    ) -> Result<KernelExecution, FrontendError> {
        let name = kernel_name(kernel, || jit_functions(source))?;

        let parse_error = |e: ParseError| FrontendError::Parse {
            title: "NKI parse error".into(),
            message: Some(e.to_string()),
            span: None,
        };

        let (parsed, parse) = timed(|| config.parse(source, &name));
        let parsed = parsed.map_err(parse_error)?;

        let (executed, execute) = timed(|| -> Result<_, FrontendError> {
            let lowered = lower_kernel(&parsed)
                .map_err(|e| FrontendError::Analysis(format!("lowering failed: {e}")))?;

            let outputs = evaluate(&lowered);
            let graph = record_graph(&lowered, config.policy, &Execution::of(&outputs));

            Ok((outputs, graph))
        });
        let (outputs, graph) = executed?;

        Ok(KernelExecution {
            outputs: outputs.map_err(|e| e.to_string()),
            graph,
            parse,
            execute,
        })
    }
}
