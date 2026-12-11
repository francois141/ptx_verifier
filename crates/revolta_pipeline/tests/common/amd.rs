//! AMD test helpers require a verified graph before returning outputs for snapshots, specs or
//! Lean export. Snapshot files contain one `array[index] = expr` line; `REVOLTA_BLESS=1` rewrites
//! them.

use std::fmt::Write as _;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use revolta_amd_analysis::frontend::parse::parse_kernel;
use revolta_amd_analysis::{
    AnalysisError, AnalysisResult, ArrayDef, ArrayKind, Element, OutputType, Terminal,
    WorkgroupLaunch, analyze,
};
use revolta_expr::SymbolicOutputs;
use revolta_graph_check::{GraphConclusion, GraphReport, check_graph};

/// The source text of the AMD test kernel `tests/amd/<name>.s`.
#[allow(unused_macros)]
macro_rules! amd_fixture {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/amd/",
            $name,
            ".s"
        ))
    };
}
#[allow(unused_imports)]
pub(crate) use amd_fixture;

/// One AMD kernel through the analysis stage and the graph branch.
pub struct AmdChecked {
    pub analysis: AnalysisResult,
    pub report: GraphReport,
}

impl AmdChecked {
    /// The run's outputs, which a test may compare only once the graph check concluded
    /// `Verified` (so the run completed), the rule every PTX kernel's outputs meet too.
    pub fn verified_outputs(self) -> SymbolicOutputs {
        let conclusion = self.report.conclusion();
        assert_eq!(
            conclusion,
            GraphConclusion::Verified,
            "the graph check did not verify the kernel"
        );
        self.analysis
            .symbolic_outputs
            .expect("a verified run completed, so its outputs read back")
            .lower()
            .unwrap()
    }
}

/// Run `kernel` of `source` (the fixture `file`) on a workgroup of `workitems` work-items along
/// X, with `kernarg` as its argument buffer, then check its graph; panics if the run cannot
/// start.
pub fn check_amd(
    file: &str,
    source: &str,
    kernel: &str,
    workitems: u32,
    kernarg: &[u8],
    arrays: &[ArrayDef],
) -> AmdChecked {
    let launch = WorkgroupLaunch {
        kernarg_address: KERNARG_ADDRESS,
        workgroup_size: (workitems, 1, 1),
        workgroup_id: (0, 0, 0),
        grid_size: (1, 1, 1),
        dynamic_lds_bytes: 0,
    };
    check_amd_launch(file, source, kernel, &launch, kernarg, arrays)
}

/// `check_amd` for the workgroup `launch` selects.
pub fn check_amd_launch(
    file: &str,
    source: &str,
    kernel: &str,
    launch: &WorkgroupLaunch,
    kernarg: &[u8],
    arrays: &[ArrayDef],
) -> AmdChecked {
    let parsed = parse_kernel(source, kernel).unwrap_or_else(|e| panic!("{file}: {e}"));
    let analysis = analyze(&parsed, launch, kernarg, arrays)
        .unwrap_or_else(|e| panic!("{file}: analysis cannot start: {e}"));
    let report = check_graph(&analysis.graph);
    AmdChecked { analysis, report }
}

const KERNARG_ADDRESS: u64 = 0x1000;
pub const WORKITEMS: u32 = 64;

/// An array of one word per work-item of `check_run`'s wave.
pub fn array(name: &str, base: u64, kind: ArrayKind) -> ArrayDef {
    array_of(name, base, u64::from(WORKITEMS), kind)
}

/// An array of `len` words.
pub fn array_of(name: &str, base: u64, len: u64, kind: ArrayKind) -> ArrayDef {
    ArrayDef {
        name: name.into(),
        base,
        len,
        kind,
        element: Element::Word,
    }
}

/// Run the kernel `tests/amd/<name>.s` is named after (its file stem) on one wave, with `arrays` in global memory
/// and their bases as the kernel's pointer arguments, in order. Once its graph verifies, compare
/// its outputs with `<name>.out`.
pub fn check_run(name: &str, arrays: &[ArrayDef]) {
    check_run_on(name, WORKITEMS, arrays);
}

/// `check_run` on a workgroup of `workitems` work-items along X.
pub fn check_run_on(name: &str, workitems: u32, arrays: &[ArrayDef]) {
    check_run_kernel(name, kernel_of(name), workitems, &kernarg(arrays), arrays);
}

/// The symbolic outputs `check_run` compares, of fixture `name`'s kernel on one wave, once its
/// graph verifies.
pub fn outputs(name: &str, arrays: &[ArrayDef]) -> Result<SymbolicOutputs, String> {
    run_outputs(name, kernel_of(name), WORKITEMS, &kernarg(arrays), arrays)
}

/// The kernel a fixture is named after: the last component of `success/copy`.
fn kernel_of(fixture: &str) -> &str {
    fixture.rsplit('/').next().unwrap_or(fixture)
}

fn kernarg(arrays: &[ArrayDef]) -> Vec<u8> {
    arrays.iter().flat_map(|a| a.base.to_le_bytes()).collect()
}

/// Run kernel `kernel` of `tests/amd/<fixture>.s` on a workgroup of `workitems` work-items
/// along X, with `kernarg` as its argument buffer. Once its graph verifies, compare its outputs
/// with `<fixture>.out`.
pub fn check_run_kernel(
    fixture: &str,
    kernel: &str,
    workitems: u32,
    kernarg: &[u8],
    arrays: &[ArrayDef],
) {
    let result = run(fixture, kernel, workitems, kernarg, arrays);
    report(fixture, result.is_ok());
    if let Err(error) = result {
        panic!("{fixture}: {error}");
    }
}

/// Require a fixture kernel to fail in the specified way, using one wave and array pointers.
pub fn check_rejected_kernel(
    fixture: &str,
    kernel: &str,
    arrays: &[ArrayDef],
    expected: impl FnOnce(&Result<AnalysisResult, AnalysisError>) -> bool,
) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/amd")
        .join(format!("{fixture}.s"));
    let source = std::fs::read_to_string(path).unwrap();
    let parsed = parse_kernel(&source, kernel).unwrap();
    let kernarg: Vec<u8> = arrays.iter().flat_map(|a| a.base.to_le_bytes()).collect();
    let launch = WorkgroupLaunch {
        kernarg_address: KERNARG_ADDRESS,
        workgroup_size: (WORKITEMS, 1, 1),
        workgroup_id: (0, 0, 0),
        grid_size: (1, 1, 1),
        dynamic_lds_bytes: 0,
    };
    let result = analyze(&parsed, &launch, &kernarg, arrays);
    let passed = expected(&result);
    report(&format!("{kernel} (rejected)"), passed);
    assert!(passed, "{kernel}: unexpected outcome: {result:?}");
}

/// Written to stderr directly, past the test harness's output capture.
fn report(name: &str, passed: bool) {
    let (verdict, color) = if passed {
        ("PASS", "32")
    } else {
        ("FAIL", "31")
    };
    let mut stderr = std::io::stderr();
    let line = if stderr.is_terminal() {
        format!("\x1b[{color}m{verdict}\x1b[0m {name}\n")
    } else {
        format!("{verdict} {name}\n")
    };
    stderr.write_all(line.as_bytes()).unwrap();
}

/// `tests/amd/<name>`, without an extension.
pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/amd")
        .join(name)
}

fn run(
    name: &str,
    kernel: &str,
    workitems: u32,
    kernarg: &[u8],
    arrays: &[ArrayDef],
) -> Result<(), String> {
    let outputs = run_outputs(name, kernel, workitems, kernarg, arrays)?;
    let mut actual = String::new();
    for (array, elements) in &outputs.outputs {
        for &(index, value) in elements {
            let expr = outputs.arena.display_expr(value);
            writeln!(actual, "{array}[{index}] = {expr}").unwrap();
        }
    }
    expect_file(&fixture(name).with_extension("out"), &actual)
}

fn run_outputs(
    name: &str,
    kernel: &str,
    workitems: u32,
    kernarg: &[u8],
    arrays: &[ArrayDef],
) -> Result<SymbolicOutputs, String> {
    let source =
        std::fs::read_to_string(fixture(name).with_extension("s")).map_err(|e| e.to_string())?;
    let kernel = parse_kernel(&source, kernel).map_err(|e| e.to_string())?;

    let launch = WorkgroupLaunch {
        kernarg_address: KERNARG_ADDRESS,
        workgroup_size: (workitems, 1, 1),
        workgroup_id: (0, 0, 0),
        grid_size: (1, 1, 1),
        dynamic_lds_bytes: 0,
    };
    let result = analyze(&kernel, &launch, kernarg, arrays).map_err(|e| e.to_string())?;

    if let Terminal::Aborted { wave, pc, error } = &result.terminal {
        return Err(format!(
            "wave {} aborted at instruction {} ({}): {error}",
            wave.0, pc.0, kernel.instructions[pc.0 as usize].opcode
        ));
    }
    // Reject unverified runs before their outputs can be compared or blessed.
    let conclusion = check_graph(&result.graph).conclusion();
    if conclusion != GraphConclusion::Verified {
        return Err(format!(
            "the graph check did not verify the kernel: {conclusion:?}"
        ));
    }
    result
        .symbolic_outputs
        .map(|outputs| outputs.lower().unwrap())
        .ok_or("no symbolic outputs".into())
}

/// Compare `actual` with the file at `path`, or rewrite the file under `REVOLTA_BLESS=1`.
fn expect_file(path: &Path, actual: &str) -> Result<(), String> {
    if std::env::var_os("REVOLTA_BLESS").is_some_and(|v| v == "1") {
        return std::fs::write(path, actual).map_err(|e| format!("write {}: {e}", path.display()));
    }

    let expected = std::fs::read_to_string(path).map_err(|e| {
        format!(
            "read {}: {e} (rerun with REVOLTA_BLESS=1 to create it)",
            path.display()
        )
    })?;

    if actual != expected {
        return Err(format!(
            "outputs differ from {} (rerun with REVOLTA_BLESS=1 to accept)",
            path.display()
        ));
    }
    Ok(())
}

pub const GEMM_A_BASE: u64 = 0x10000;
pub const GEMM_B_BASE: u64 = 0x20000;
pub const GEMM_C_BASE: u64 = 0x30000;

/// A, B and C at the test addresses, sized for an M x K by K x N matrix product.
pub fn gemm_arrays([m, n, k]: [u64; 3]) -> [ArrayDef; 3] {
    [
        ("A", GEMM_A_BASE, m * k, ArrayKind::Input),
        ("B", GEMM_B_BASE, k * n, ArrayKind::Input),
        ("C", GEMM_C_BASE, m * n, ArrayKind::Output(OutputType::F32)),
    ]
    .map(|(name, base, len, kind)| ArrayDef {
        name: name.into(),
        base,
        len,
        kind,
        element: Element::Word,
    })
}
