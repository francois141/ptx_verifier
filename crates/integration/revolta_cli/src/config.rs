//! The launch file shared by `solve` and `extract lean`.

use std::path::PathBuf;

use clap::Args;
use revolta_common::launch::LaunchFile;

/// Launch configuration shared by `solve` and `extract lean` (flattened into each, so they
/// cannot drift apart).
#[derive(Args)]
pub(crate) struct LaunchArgs {
    /// JSON launch file: the kernel to run, the spec to check it against and the ISA's launch
    /// (block, grid, arrays and params for PTX and AMD, the call's shapes for NKI; see
    /// `revolta_common::launch` and each analysis crate's `launch` docs). An NKI kernel
    /// stating its shapes in `assert`s needs none.
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
}

pub(crate) fn parse_u64_value(s: &str) -> Result<u64, String> {
    if let Some(hex) = s.strip_prefix("0x") {
        u64::from_str_radix(hex, 16).map_err(|e| e.to_string())
    } else {
        s.parse()
            .map_err(|e: std::num::ParseIntError| e.to_string())
    }
}

/// The launch `--config` describes, else an empty one; only a launch file names a kernel or a
/// spec, whose path is resolved here against the launch file's directory.
pub(crate) fn launch_config(launch: &LaunchArgs) -> Result<LaunchFile, String> {
    let Some(path) = &launch.config else {
        return Ok(LaunchFile::default());
    };

    let text =
        std::fs::read_to_string(path).map_err(|e| format!("read {}: {}", path.display(), e))?;
    let mut file =
        LaunchFile::from_json(&text).map_err(|e| format!("{}: {}", path.display(), e))?;

    if let (Some(spec), Some(dir)) = (&mut file.spec, path.parent()) {
        spec.path = dir.join(&spec.path);
    }

    Ok(file)
}
