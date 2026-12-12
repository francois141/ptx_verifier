//! `AmdAnalysisConfig::from_launch`: the AMD keys of a JSON launch file (`revolta solve --config
//! FILE`), after `revolta_common::launch::LaunchFile` took the keys every ISA shares
//! (`description`, `kernel`, `spec`, `dims`).
//!
//! ```json
//! {
//!   "block": 64,
//!   "grid": [2, 1, 1],
//!   "dynamic_shared_bytes": 0,
//!   "arrays": [
//!     {"name": "a",   "kind": "in",  "dtype": "f32",  "shape": [64]},
//!     {"name": "idx", "kind": "in",  "dtype": "i32",  "shape": [2], "contents": [0, 1]},
//!     {"name": "out", "kind": "out", "dtype": "bf16", "shape": [64]}
//!   ],
//!   "params": [{"ptr": "a"}, {"ptr": "idx"}, {"ptr": "out"}, {"name": "n", "int": 64}]
//! }
//! ```
//!
//! Only `block`, the workgroup, is required; workgroup (0, 0, 0) of `grid` is analyzed. An
//! array is `in` or `out`, its elements 32-bit words (an `in` array's `contents` concrete
//! ones) or bf16 pairs by its `dtype`'s width, laid out as `revolta_common::launch` says;
//! every output word is read as an f32. The parameters fill the argument buffer at `0x1000`
//! as clang lays out kernel arguments, each at the next offset aligned to its size: a 64-bit
//! array base (`ptr`), a 32-bit integer (`int`) or an f32 (`float`).

use revolta_common::launch::{self, ArrayKind as LaunchKind, Dims, ParamValue, PlacedArray};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::analysis::AmdAnalysisConfig;
use crate::eval::{ArrayDef, ArrayKind, Element, OutputType, WorkgroupLaunch};

/// Where the kernel argument buffer sits: below the first array a launch file lays out.
const KERNARG_ADDRESS: u64 = 0x1000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLaunch {
    block: Dims,
    grid: Option<Dims>,
    #[serde(default)]
    dynamic_shared_bytes: u64,
    #[serde(default)]
    arrays: Vec<launch::Array>,
    #[serde(default)]
    params: Vec<launch::Param>,
}

impl AmdAnalysisConfig {
    /// The config of a launch file's AMD keys (see the module docs for the format).
    pub fn from_launch(launch: &Map<String, Value>) -> Result<Self, String> {
        let raw: RawLaunch = launch::parse_config(launch)?;

        let workgroup_size = raw.block.resolve("block")?;
        let grid_size = raw
            .grid
            .map_or(Ok((1, 1, 1)), |grid| grid.resolve("grid"))?;
        let dynamic_lds_bytes = u32::try_from(raw.dynamic_shared_bytes)
            .map_err(|_| "`dynamic_shared_bytes` does not fit 32 bits".to_string())?;

        let arrays: Vec<ArrayDef> = launch::lay_out(raw.arrays)?
            .into_iter()
            .map(array)
            .collect::<Result<_, _>>()?;

        let mut kernarg = Vec::new();
        for (position, value) in launch::resolve_params(raw.params)?.into_iter().enumerate() {
            let bytes =
                argument(&arrays, value).map_err(|e| format!("parameter {position}: {e}"))?;
            kernarg.resize(kernarg.len().next_multiple_of(bytes.len()), 0);
            kernarg.extend(bytes);
        }

        let launch = WorkgroupLaunch {
            kernarg_address: KERNARG_ADDRESS,
            workgroup_size,
            workgroup_id: (0, 0, 0),
            grid_size,
            dynamic_lds_bytes,
        };

        Ok(AmdAnalysisConfig {
            launch,
            kernarg,
            arrays,
        })
    }
}

fn array(array: PlacedArray) -> Result<ArrayDef, String> {
    let kind = match (array.kind, array.contents) {
        (LaunchKind::In, Some(words)) => ArrayKind::Integers(words.into()),
        (LaunchKind::In, None) => ArrayKind::Input,
        (LaunchKind::Out, _) => ArrayKind::Output(OutputType::F32),
        (LaunchKind::Inout | LaunchKind::Index, _) => {
            return Err(format!("array '{}' must be `in` or `out`", array.name));
        }
    };

    let element = match array.elem_width {
        4 => Element::Word,
        2 => Element::Bf16,
        width => {
            return Err(format!(
                "array '{}' has {width}-byte elements; AMD arrays hold 32-bit words or bf16",
                array.name
            ));
        }
    };

    Ok(ArrayDef {
        name: array.name,
        base: array.base,
        len: array.len,
        kind,
        element,
    })
}

/// The bytes of one kernel argument: a 64-bit array base, a 32-bit integer or an f32.
fn argument(arrays: &[ArrayDef], value: ParamValue) -> Result<Vec<u8>, String> {
    match value {
        ParamValue::Ptr(name) => arrays
            .iter()
            .find(|array| array.name == name)
            .map(|array| array.base.to_le_bytes().to_vec())
            .ok_or_else(|| format!("`ptr` '{name}' names no array")),
        ParamValue::Int(value) => i32::try_from(value)
            .map(|value| value.to_le_bytes().to_vec())
            .map_err(|_| format!("`int` {value} does not fit a 32-bit argument")),
        ParamValue::Float(value) => {
            let single = value as f32;

            if f64::from(single) == value {
                Ok(single.to_le_bytes().to_vec())
            } else {
                Err(format!("`float` {value} is not exactly an f32"))
            }
        }
        ParamValue::Sym(name) => Err(format!(
            "`sym` '{name}' has no bytes: AMD kernel arguments are concrete"
        )),
        ParamValue::Struct(_) => Err("AMD kernels take no `struct` parameters".into()),
    }
}

#[cfg(test)]
mod tests {
    use revolta_common::launch::LaunchFile;

    use super::*;

    fn config(text: &str) -> Result<AmdAnalysisConfig, String> {
        AmdAnalysisConfig::from_launch(&LaunchFile::from_json(text)?.config)
    }

    #[test]
    fn reads_the_documented_example() {
        let config = config(
            r#"{"kernel": "k", "block": 64, "grid": [2],
                "arrays": [
                    {"name": "a", "kind": "in", "dtype": "f32", "shape": [64]},
                    {"name": "idx", "kind": "in", "dtype": "i32", "shape": [2], "contents": [0, 1]},
                    {"name": "out", "kind": "out", "dtype": "bf16", "shape": [64]}
                ],
                "params": [{"ptr": "a"}, {"int": 64}, {"ptr": "out"}, {"float": 0.5}]}"#,
        )
        .unwrap();

        assert_eq!(config.launch.workgroup_size, (64, 1, 1));
        assert_eq!(config.launch.grid_size, (2, 1, 1));
        assert!(matches!(config.arrays[1].kind, ArrayKind::Integers(_)));
        assert_eq!(config.arrays[2].element, Element::Bf16);

        let mut expected = 0x10000u64.to_le_bytes().to_vec();
        expected.extend(64i32.to_le_bytes());
        expected.extend([0; 4]);
        expected.extend(0x30000u64.to_le_bytes());
        expected.extend(0.5f32.to_le_bytes());
        assert_eq!(config.kernarg, expected);

        let error = |text: &str| super::tests::config(text).unwrap_err();

        assert!(error(r#"{"block": 64, "globals": {"G": 1}}"#).contains("unknown field `globals`"));
        assert!(
            error(r#"{"block": 64, "arrays": [{"name": "a", "kind": "inout", "dtype": "f32", "len": 1}]}"#)
                .contains("array 'a' must be `in` or `out`")
        );
        assert!(
            error(r#"{"block": 64, "params": [{"sym": "alpha"}]}"#)
                .contains("parameter 0: `sym` 'alpha' has no bytes")
        );
    }
}
