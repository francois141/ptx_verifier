//! `TrainiumAnalysisConfig`: the call `@nki.jit` specializes a kernel to and the ordering policy its
//! event graph is recorded under, read from the NKI keys of a JSON launch file (`revolta solve
//! --config FILE`) after `revolta_common::launch::LaunchFile` took the keys every ISA shares.
//!
//! ```json
//! {
//!   "kernel": "attn_fwd",
//!   "shapes": {"q": [128, 128], "k": [128, 128], "v": [128, 128]},
//!   "dtypes": {"q": "bfloat16"},
//!   "constants": {"pool_size": 2, "shape2D": [3, 4], "causal": true},
//!   "contents": {"idx": [0, 2, 1]},
//!   "tile_sizes": {"pmax": 64},
//!   "nc_version": 3
//! }
//! ```
//!
//! Every key is optional: without `shapes`, the kernel's own `assert param.shape == (...)`
//! statements give its parameters' shapes, so a self-describing kernel needs no launch at all.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::eval::OrderingPolicy;
use crate::frontend::ast::Kernel;
use crate::frontend::error::ParseError;
use crate::frontend::parse::{
    Constant, KernelCall, NcVersion, TileSizes, asserted_shapes, parse_kernel_for_call,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainiumAnalysisConfig {
    /// Each tensor parameter's shape; none takes the kernel's asserted shapes.
    pub shapes: Vec<(String, Vec<u64>)>,
    /// `nki.language` dtype names of the parameters the kernel compares or sizes a dtype of.
    pub dtypes: Vec<(String, String)>,
    /// The parameters that are not tensors.
    pub constants: Vec<(String, Argument)>,
    /// Tensor parameters whose elements the call fixes, row-major.
    pub contents: Vec<(String, Vec<u64>)>,
    pub tile_sizes: TileSizes,
    pub nc_version: NcVersion,
    pub policy: OrderingPolicy,
}

/// A kernel argument that is not a tensor, as a launch file writes it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Argument {
    Bool(bool),
    Int(i64),
    Ints(Vec<i64>),
}

impl Argument {
    fn constant(&self) -> Constant<'_> {
        match self {
            Argument::Bool(value) => Constant::Bool(*value),
            Argument::Int(value) => Constant::Int(*value),
            Argument::Ints(values) => Constant::Ints(values),
        }
    }
}

impl Default for TrainiumAnalysisConfig {
    fn default() -> Self {
        Self {
            shapes: Vec::new(),
            dtypes: Vec::new(),
            constants: Vec::new(),
            contents: Vec::new(),
            tile_sizes: TileSizes::HARDWARE,
            nc_version: NcVersion::default(),
            policy: OrderingPolicy::BASELINE,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLaunch {
    #[serde(default)]
    shapes: BTreeMap<String, Vec<u64>>,
    #[serde(default)]
    dtypes: BTreeMap<String, String>,
    #[serde(default)]
    constants: BTreeMap<String, Argument>,
    #[serde(default)]
    contents: BTreeMap<String, Vec<u64>>,
    #[serde(default)]
    tile_sizes: BTreeMap<String, u64>,
    nc_version: Option<u32>,
}

impl TrainiumAnalysisConfig {
    /// The config of a launch file's NKI keys (see the module docs for the format), its graph
    /// recorded under `OrderingPolicy::BASELINE`.
    pub fn from_launch(launch: &Map<String, Value>) -> Result<Self, String> {
        let raw: RawLaunch =
            serde_json::from_value(Value::Object(launch.clone())).map_err(|e| e.to_string())?;

        let mut tile_sizes = TileSizes::HARDWARE;
        for (member, value) in raw.tile_sizes {
            let size = match member.as_str() {
                "pmax" => &mut tile_sizes.pmax,
                "gemm_stationary_fmax" => &mut tile_sizes.gemm_stationary_fmax,
                "gemm_moving_fmax" => &mut tile_sizes.gemm_moving_fmax,
                "sbuf_fmax_bytes" => &mut tile_sizes.sbuf_fmax_bytes,
                _ => return Err(format!("unknown tile size `{member}`")),
            };
            *size = value;
        }

        let nc_version = match raw.nc_version {
            None => NcVersion::default(),
            Some(2) => NcVersion::Gen2,
            Some(3) => NcVersion::Gen3,
            Some(4) => NcVersion::Gen4,
            Some(other) => return Err(format!("`nc_version` is 2, 3 or 4, not {other}")),
        };

        Ok(Self {
            shapes: raw.shapes.into_iter().collect(),
            dtypes: raw.dtypes.into_iter().collect(),
            constants: raw.constants.into_iter().collect(),
            contents: raw.contents.into_iter().collect(),
            tile_sizes,
            nc_version,
            policy: OrderingPolicy::BASELINE,
        })
    }

    /// Kernel `name` of `source`, parsed for this config's call.
    pub fn parse(&self, source: &str, name: &str) -> Result<Kernel, ParseError> {
        let asserted;
        let shapes = if self.shapes.is_empty() {
            asserted = asserted_shapes(source, name)?;
            &asserted
        } else {
            &self.shapes
        };

        let shapes: Vec<(&str, &[u64])> = shapes
            .iter()
            .map(|(param, extents)| (param.as_str(), extents.as_slice()))
            .collect();
        let dtypes: Vec<(&str, &str)> = self
            .dtypes
            .iter()
            .map(|(param, dtype)| (param.as_str(), dtype.as_str()))
            .collect();
        let constants: Vec<(&str, Constant)> = self
            .constants
            .iter()
            .map(|(param, argument)| (param.as_str(), argument.constant()))
            .collect();
        let contents: Vec<(&str, &[u64])> = self
            .contents
            .iter()
            .map(|(param, elements)| (param.as_str(), elements.as_slice()))
            .collect();

        let call = KernelCall {
            shapes: &shapes,
            dtypes: &dtypes,
            constants: &constants,
            contents: &contents,
            tile_sizes: self.tile_sizes,
            nc_version: self.nc_version,
        };

        parse_kernel_for_call(source, &[], name, &call)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_documented_example() {
        let launch: Value = serde_json::from_str(
            r#"{"shapes": {"q": [128, 128]}, "dtypes": {"q": "bfloat16"},
                "constants": {"pool_size": 2, "shape2D": [3, 4], "causal": true},
                "contents": {"idx": [0, 2, 1]}, "tile_sizes": {"pmax": 64}, "nc_version": 4}"#,
        )
        .unwrap();
        let Value::Object(launch) = launch else {
            unreachable!()
        };

        let config = TrainiumAnalysisConfig::from_launch(&launch).unwrap();

        assert_eq!(config.shapes, [("q".to_string(), vec![128, 128])]);
        assert_eq!(
            config.constants,
            [
                ("causal".to_string(), Argument::Bool(true)),
                ("pool_size".to_string(), Argument::Int(2)),
                ("shape2D".to_string(), Argument::Ints(vec![3, 4])),
            ]
        );
        assert_eq!(config.tile_sizes.pmax, 64);
        assert_eq!(config.nc_version, NcVersion::Gen4);

        let error = |text: &str| {
            let Value::Object(launch) = serde_json::from_str(text).unwrap() else {
                unreachable!()
            };
            TrainiumAnalysisConfig::from_launch(&launch).unwrap_err()
        };

        assert!(error(r#"{"block": 1}"#).contains("unknown field `block`"));
        assert!(error(r#"{"tile_sizes": {"fmax": 1}}"#).contains("unknown tile size `fmax`"));
        assert!(error(r#"{"nc_version": 5}"#).contains("`nc_version` is 2, 3 or 4, not 5"));
    }
}
