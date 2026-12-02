//! AMD gfx950 assembly: `volta_amd_analysis` runs workgroup 0 of the kernel, then the graph
//! branch's checks run over the event graph it records (its LDS accesses, waits and barriers).

use std::time::Instant;

use volta_amd_analysis::frontend::parse::parse_kernel;
use volta_amd_analysis::{
    ArrayDef, ArrayKind, Element, OutputType, Terminal, WorkgroupLaunch, analyze,
};
use volta_common::logging::info;
use volta_graph_check::check_graph;
use volta_ptx_analysis::{AnalysisConfig, ParamValue};

use super::{Frontend, FrontendError, GraphEvidence, KernelRun, only_kernel};
use crate::stages::{FrontendTimes, timed};

/// Where the kernel argument buffer sits: below the first array a launch file lays out.
const KERNARG_ADDRESS: u64 = 0x1000;

pub struct AmdFrontend;

impl Frontend for AmdFrontend {
    /// The default kernel is the source's only `.amdhsa_kernel` descriptor.
    fn analyze(
        &self,
        source: &str,
        kernel: Option<&str>,
        launch: AnalysisConfig,
    ) -> Result<KernelRun, FrontendError> {
        let name = match kernel {
            Some(name) => name.to_string(),
            None => only_kernel(descriptors(source))?,
        };
        let (parsed, parse) = timed(|| parse_kernel(source, &name));
        let parsed = parsed.map_err(|message| FrontendError::Parse {
            title: "AMD assembly parse error".into(),
            message: Some(message),
            span: None,
        })?;

        let (workgroup, kernarg, arrays) = workgroup_launch(&launch)?;
        let (x, y, z) = workgroup.workgroup_size;
        info!(
            "[analysis] AMD kernel '{name}': running workgroup 0 ({x}x{y}x{z} work-items) and \
             extracting its event graph"
        );
        let start = Instant::now();
        let result = analyze(&parsed, &workgroup, &kernarg, &arrays)
            .map_err(|e| FrontendError::Analysis(e.to_string()))?;
        let execute = start.elapsed();
        info!(
            "[analysis] event graph extracted in {:.3}s: {} events, run {}",
            execute.as_secs_f64(),
            result.graph.events().len(),
            match &result.terminal {
                Terminal::Completed => "completed",
                Terminal::Aborted { .. } => "aborted",
            }
        );

        info!("[graph] running the graph checks");
        let start = Instant::now();
        let report = check_graph(&result.graph);
        let graph = start.elapsed();
        info!("[graph] checks done in {:.3}s", graph.as_secs_f64());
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
        let (outputs, lift) =
            timed(|| written.and_then(|outputs| outputs.lower().map_err(|why| why.to_string())));

        Ok(KernelRun {
            outputs,
            graph: GraphEvidence::Checked {
                graph: Box::new(result.graph),
                report: Box::new(report),
            },
            times: FrontendTimes {
                parse,
                execute,
                graph,
                lift,
            },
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

/// `launch` as `volta_amd_analysis` takes it. The parameters fill the argument buffer as clang
/// lays out kernel arguments: each at the next offset aligned to its size.
fn workgroup_launch(
    launch: &AnalysisConfig,
) -> Result<(WorkgroupLaunch, Vec<u8>, Vec<ArrayDef>), FrontendError> {
    if !launch.global_values.is_empty() {
        return Err(FrontendError::Launch(
            "AMD kernels take no module-scope globals".into(),
        ));
    }

    let dynamic_lds_bytes = u32::try_from(launch.dynamic_shared_bytes).map_err(|_| {
        FrontendError::Launch("the dynamic shared size does not fit 32 bits".into())
    })?;

    let arrays = launch
        .arrays
        .iter()
        .map(|array| word_array(array, contents_of(launch, &array.name)))
        .collect::<Result<_, _>>()?;

    let mut kernarg = Vec::new();
    for param in &launch.params {
        let bytes = argument(launch, param)?;
        kernarg.resize(kernarg.len().next_multiple_of(bytes.len()), 0);
        kernarg.extend(bytes);
    }

    let workgroup = WorkgroupLaunch {
        kernarg_address: KERNARG_ADDRESS,
        workgroup_size: launch.block_dim,
        workgroup_id: (0, 0, 0),
        grid_size: launch.grid_dim,
        dynamic_lds_bytes,
    };
    Ok((workgroup, kernarg, arrays))
}

fn contents_of<'a>(launch: &'a AnalysisConfig, name: &str) -> Option<&'a [u32]> {
    launch
        .array_contents
        .iter()
        .find(|(array, _)| array == name)
        .map(|(_, words)| words.as_slice())
}

fn word_array(
    array: &volta_ptx_analysis::ArrayDef,
    contents: Option<&[u32]>,
) -> Result<ArrayDef, FrontendError> {
    let kind = match array.kind {
        volta_ptx_analysis::ArrayKind::Input => match contents {
            Some(words) => ArrayKind::Integers(words.into()),
            None => ArrayKind::Input,
        },
        // A launch carries no element type, so every output word is read as an f32.
        volta_ptx_analysis::ArrayKind::Output => ArrayKind::Output(OutputType::F32),
        volta_ptx_analysis::ArrayKind::InputOutput | volta_ptx_analysis::ArrayKind::IndexInput => {
            return Err(FrontendError::Launch(format!(
                "AMD array `{}` must be `in` or `out`",
                array.name
            )));
        }
    };

    // A launch names no element type: the only 16-bit format the AMD model reads is bf16.
    let element = match array.elem_width {
        4 => Element::Word,
        2 => Element::Bf16,
        width => {
            return Err(FrontendError::Launch(format!(
                "AMD array `{}` has {width}-byte elements; AMD arrays hold 32-bit words or bf16",
                array.name
            )));
        }
    };

    Ok(ArrayDef {
        name: array.name.clone(),
        base: array.base,
        len: array.len,
        kind,
        element,
    })
}

/// The bytes of one kernel argument: a 64-bit array base, a 32-bit integer or an f32.
fn argument(launch: &AnalysisConfig, param: &ParamValue) -> Result<Vec<u8>, FrontendError> {
    match param {
        ParamValue::ArrayPtr(name) => launch
            .array(name)
            .map(|array| array.base.to_le_bytes().to_vec())
            .ok_or_else(|| FrontendError::Launch(format!("`ptr:{name}` names no array"))),

        ParamValue::Int(value) => i32::try_from(*value)
            .map(|value| value.to_le_bytes().to_vec())
            .map_err(|_| {
                FrontendError::Launch(format!("`int:{value}` does not fit a 32-bit argument"))
            }),

        ParamValue::Float(value) => {
            let single = *value as f32;
            if f64::from(single) == *value {
                Ok(single.to_le_bytes().to_vec())
            } else {
                Err(FrontendError::Launch(format!(
                    "`float:{value}` is not exactly an f32"
                )))
            }
        }

        ParamValue::SymFloat(name) => Err(FrontendError::Launch(format!(
            "`sym:{name}` has no bytes: AMD kernel arguments are concrete"
        ))),

        ParamValue::Struct(_) => Err(FrontendError::Launch(
            "AMD kernels take no struct parameters".into(),
        )),
    }
}
