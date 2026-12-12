//! `PtxAnalysisConfig::from_launch`: the PTX keys of a JSON launch file (`revolta solve
//! --config FILE`), after `revolta_common::launch::LaunchFile` took the keys every ISA shares
//! (`description`, `kernel`, `spec`, `dims`).
//!
//! ```json
//! {
//!   "description": "out = x + y over 16 fp32 elements",
//!   "kernel": "add_kernel",
//!   "block": 128,
//!   "grid": [4, 1, 1],
//!   "cta": [3, 0, 0],
//!   "cluster": [1, 1, 1],
//!   "dynamic_shared_bytes": 0,
//!   "arrays": [
//!     {"name": "x",   "kind": "in",  "dtype": "f32", "shape": [16]},
//!     {"name": "out", "kind": "out", "dtype": "f32", "shape": [16], "base": "0x20000"}
//!   ],
//!   "params": [
//!     {"ptr": "x"},
//!     {"ptr": "out"},
//!     {"name": "n_elements", "int": 16},
//!     {"name": "args", "struct": [
//!       {"name": "x", "offset": 0, "ptr": "x"},
//!       {"name": "n", "offset": 8, "u32": 16}
//!     ]}
//!   ],
//!   "globals": {"NUM_ITERS": 4},
//!   "spec": "add.spec",
//!   "dims": {"N": 16}
//! }
//! ```

use std::collections::BTreeMap;

use revolta_common::launch::{self, ArrayKind as LaunchKind, Dims, ParamValue as LaunchParam};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::config::{
    ArrayDef, ArrayKind, FieldValue, IntWidth, ParamValue, PtxAnalysisConfig, StructField,
    TensorMapMode, TensorMapValue,
};
use crate::frontend::ast::ScalarType;
use crate::ir::tensor_map::{
    Im2colBox, TensorElemType, TensorFillMode, TensorInterleaveLayout, TensorSwizzleAtomicity,
    TensorSwizzleMode,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLaunch {
    block: Dims,
    grid: Option<Dims>,
    cta: Option<Dims>,
    cluster: Option<Dims>,
    #[serde(default)]
    dynamic_shared_bytes: u64,
    max_instructions: Option<u64>,
    #[serde(default)]
    arrays: Vec<launch::Array>,
    #[serde(default)]
    params: Vec<launch::Param>,
    #[serde(default)]
    globals: BTreeMap<String, i64>,
}

impl PtxAnalysisConfig {
    /// The validated config of a launch file's PTX keys (see the module docs for the format).
    pub fn from_launch(launch: &Map<String, Value>) -> Result<Self, String> {
        let raw: RawLaunch = launch::parse_config(launch)?;

        let mut config = PtxAnalysisConfig::new(raw.block.resolve("block")?);

        if let Some(grid) = raw.grid {
            config.grid_dim = grid.resolve("grid")?;
        }
        if let Some(cta) = raw.cta {
            let (x, y, z) = cta.resolve_from_zero("cta")?;
            let (gx, gy, gz) = config.grid_dim;
            if x >= gx || y >= gy || z >= gz {
                return Err(format!(
                    "`cta` [{x}, {y}, {z}] lies outside the grid [{gx}, {gy}, {gz}]"
                ));
            }
            config.cta = (x, y, z);
        }
        if let Some(cluster) = raw.cluster {
            let (x, y, z) = cluster.resolve("cluster")?;
            if (x, y, z) != (1, 1, 1) {
                return Err(format!(
                    "`cluster` [{x}, {y}, {z}] has several CTAs; Revolta models one CTA per cluster"
                ));
            }
        }

        config.dynamic_shared_bytes = raw.dynamic_shared_bytes;

        if let Some(max) = raw.max_instructions {
            config.max_instructions = max;
        }

        for array in launch::lay_out(raw.arrays)? {
            let launch::PlacedArray {
                name,
                kind,
                dtype,
                elem_width,
                len,
                base,
                contents,
            } = array;

            if let Some(words) = contents {
                config.array_contents.push((name.clone(), words));
            }
            if let Some(ty) = dtype.as_deref().and_then(float_dtype) {
                config.float_arrays.push((name.clone(), ty));
            }

            config.arrays.push(ArrayDef {
                name,
                base,
                elem_width,
                len,
                kind: array_kind(kind),
            });
        }

        for (position, value) in launch::resolve_params(raw.params)?.into_iter().enumerate() {
            let param = param(value).map_err(|e| format!("parameter {position}: {e}"))?;

            config.params.push(param);
        }

        config.global_values = raw.globals.into_iter().collect();

        config.validate()?;

        Ok(config)
    }
}

fn array_kind(kind: LaunchKind) -> ArrayKind {
    match kind {
        LaunchKind::In => ArrayKind::Input,
        LaunchKind::Out => ArrayKind::Output,
        LaunchKind::Inout => ArrayKind::InputOutput,
        LaunchKind::Index => ArrayKind::IndexInput,
    }
}

/// The float type a `dtype` names, if any.
fn float_dtype(dtype: &str) -> Option<ScalarType> {
    match dtype {
        "f16" | "fp16" => Some(ScalarType::F16),
        "bf16" => Some(ScalarType::Bf16),
        "f32" | "fp32" => Some(ScalarType::F32),
        "f64" | "fp64" => Some(ScalarType::F64),
        _ => None,
    }
}

fn param(value: LaunchParam) -> Result<ParamValue, String> {
    match value {
        LaunchParam::Int(value) => Ok(ParamValue::Int(value)),
        LaunchParam::Float(value) => Ok(ParamValue::Float(value)),
        LaunchParam::Sym(name) => Ok(ParamValue::SymFloat(name)),
        LaunchParam::Ptr(array) => Ok(ParamValue::ArrayPtr(array)),
        LaunchParam::Struct(fields) => {
            let fields: Vec<RawField> =
                serde_json::from_value(fields).map_err(|e| format!("`struct`: {e}"))?;

            let fields = fields
                .into_iter()
                .map(RawField::resolve)
                .collect::<Result<_, _>>()?;

            Ok(ParamValue::Struct(fields))
        }
    }
}

/// A struct field, `{"offset": N, "<type>": value}`: read by hand, since its value's key is its type.
#[derive(Deserialize)]
#[serde(transparent)]
struct RawField(serde_json::Map<String, Value>);

impl RawField {
    fn resolve(self) -> Result<StructField, String> {
        let mut entries = self.0;
        entries.remove("name");

        let offset = entries
            .remove("offset")
            .and_then(|offset| offset.as_u64())
            .ok_or("a struct field needs an `offset` in bytes")?;

        let mut rest = entries.into_iter();
        let (Some((key, value)), None) = (rest.next(), rest.next()) else {
            return Err(format!(
                "the struct field at byte {offset} needs exactly one of `ptr` or an integer type \
                 (`u32`, `i64`, ...) beside its `offset` and `name`"
            ));
        };

        let value = match key.as_str() {
            "ptr" => array_ptr_field(value),
            "tensor_map" => tensor_map_field(value),
            int_type => int_field(int_type, value),
        };

        let value = value.map_err(|e| format!("the struct field at byte {offset}: {e}"))?;

        Ok(StructField { offset, value })
    }
}

fn array_ptr_field(value: Value) -> Result<FieldValue, String> {
    match value {
        Value::String(array) => Ok(FieldValue::ArrayPtr(array)),
        _ => Err("`ptr` names no array".into()),
    }
}

fn tensor_map_field(value: Value) -> Result<FieldValue, String> {
    let map: RawTensorMap =
        serde_json::from_value(value).map_err(|e| format!("tensor map: {e}"))?;

    let map = map.resolve().map_err(|e| format!("tensor map: {e}"))?;

    Ok(FieldValue::TensorMap(Box::new(map)))
}

fn int_field(int_type: &str, value: Value) -> Result<FieldValue, String> {
    let width =
        int_width(int_type).ok_or_else(|| format!("unknown struct field key `{int_type}`"))?;

    // A u64 above i64::MAX is kept as its bits.
    let bits = value
        .as_i64()
        .or_else(|| value.as_u64().map(|unsigned| unsigned as i64))
        .ok_or_else(|| format!("`{int_type}` is no integer"))?;

    Ok(FieldValue::Int { value: bits, width })
}

/// The width of a PTX (`u32`, `b16`, `s8`) or Triton (`i64`) integer type name.
fn int_width(dtype: &str) -> Option<IntWidth> {
    match dtype {
        "b8" | "s8" | "u8" | "i8" => Some(IntWidth::W1),
        "b16" | "s16" | "u16" | "i16" => Some(IntWidth::W2),
        "b32" | "s32" | "u32" | "i32" => Some(IntWidth::W4),
        "b64" | "s64" | "u64" | "i64" => Some(IntWidth::W8),
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTensorMap {
    array: String,
    dtype: String,
    dims: Vec<u64>,
    strides: Vec<u64>,
    #[serde(rename = "box")]
    box_dims: Option<Vec<u32>>,
    im2col: Option<RawIm2col>,
    element_strides: Option<Vec<u32>>,
    swizzle: Option<String>,
    swizzle_atomicity: Option<String>,
    interleave: Option<String>,
    fill: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawIm2col {
    lower_corner: Vec<i32>,
    upper_corner: Vec<i32>,
    channels_per_pixel: u32,
    pixels_per_column: u32,
}

const SWIZZLE_MODES: &[(&str, TensorSwizzleMode)] = &[
    ("none", TensorSwizzleMode::None),
    ("32B", TensorSwizzleMode::Swizzle32B),
    ("64B", TensorSwizzleMode::Swizzle64B),
    ("128B", TensorSwizzleMode::Swizzle128B),
    ("96B", TensorSwizzleMode::Swizzle96B),
];

const SWIZZLE_ATOMICITIES: &[(&str, TensorSwizzleAtomicity)] = &[
    ("16B", TensorSwizzleAtomicity::Atomicity16B),
    ("32B", TensorSwizzleAtomicity::Atomicity32B),
    (
        "32B_flip_8B",
        TensorSwizzleAtomicity::Atomicity32BWith8BFlip,
    ),
    ("64B", TensorSwizzleAtomicity::Atomicity64B),
];

const INTERLEAVE_LAYOUTS: &[(&str, TensorInterleaveLayout)] = &[
    ("none", TensorInterleaveLayout::None),
    ("16B", TensorInterleaveLayout::Interleave16B),
    ("32B", TensorInterleaveLayout::Interleave32B),
];

const FILL_MODES: &[(&str, TensorFillMode)] = &[
    ("zero", TensorFillMode::Zero),
    ("nan", TensorFillMode::OobNan),
];

impl RawTensorMap {
    fn resolve(self) -> Result<TensorMapValue, String> {
        let elemtype = tensor_elem_type(&self.dtype)?;

        let swizzle = choose("swizzle", self.swizzle, SWIZZLE_MODES)?;

        let swizzle_atomicity = choose(
            "swizzle_atomicity",
            self.swizzle_atomicity,
            SWIZZLE_ATOMICITIES,
        )?;

        let interleave = choose("interleave", self.interleave, INTERLEAVE_LAYOUTS)?;

        let fill = choose("fill", self.fill, FILL_MODES)?;

        let element_strides = self
            .element_strides
            .unwrap_or_else(|| vec![1; self.dims.len()]);

        let mode = match (self.box_dims, self.im2col) {
            (Some(box_dims), None) => TensorMapMode::Tiled { box_dims },
            (None, Some(im2col)) => TensorMapMode::Im2col(Im2colBox {
                lower_corner: im2col.lower_corner,
                upper_corner: im2col.upper_corner,
                channels_per_pixel: im2col.channels_per_pixel,
                pixels_per_column: im2col.pixels_per_column,
            }),
            _ => return Err("give exactly one of `box` and `im2col`".into()),
        };

        Ok(TensorMapValue {
            array: self.array,
            elemtype,
            dims: self.dims,
            strides: self.strides,
            mode,
            element_strides,
            interleave,
            swizzle,
            swizzle_atomicity,
            fill,
        })
    }
}

/// The value `choices` gives the name `given`; an absent name picks the first choice.
fn choose<T: Copy>(field: &str, given: Option<String>, choices: &[(&str, T)]) -> Result<T, String> {
    let Some(given) = given else {
        return Ok(choices[0].1);
    };

    for &(name, value) in choices {
        if name == given {
            return Ok(value);
        }
    }

    let names: Vec<&str> = choices.iter().map(|(name, _)| *name).collect();

    Err(format!(
        "`{field}` is one of {}, not `{given}`",
        names.join(", ")
    ))
}

fn tensor_elem_type(dtype: &str) -> Result<TensorElemType, String> {
    match dtype {
        "u8" => Ok(TensorElemType::U8),
        "u16" => Ok(TensorElemType::U16),
        "u32" => Ok(TensorElemType::U32),
        "s32" | "i32" => Ok(TensorElemType::S32),
        "u64" => Ok(TensorElemType::U64),
        "s64" | "i64" => Ok(TensorElemType::S64),
        "f16" => Ok(TensorElemType::F16),
        "f32" => Ok(TensorElemType::F32),
        "f32_ftz" => Ok(TensorElemType::F32Ftz),
        "f64" => Ok(TensorElemType::F64),
        "bf16" => Ok(TensorElemType::Bf16),
        "tf32" => Ok(TensorElemType::Tf32),
        _ => Err(format!("unknown tensor-map dtype `{dtype}`")),
    }
}

#[cfg(test)]
mod tests {
    use revolta_common::launch::LaunchFile;

    use super::*;

    /// The PTX config of the launch file `text`.
    fn config(text: &str) -> Result<PtxAnalysisConfig, String> {
        PtxAnalysisConfig::from_launch(&LaunchFile::from_json(text)?.config)
    }

    #[test]
    fn reads_the_documented_example() {
        let config = config(
            r#"{
                "description": "out = x + y",
                "kernel": "add_kernel",
                "block": 128,
                "grid": [4],
                "arrays": [
                    {"name": "x", "kind": "in", "dtype": "f32", "shape": [4, 4]},
                    {"name": "big", "kind": "in", "elem_width": 2, "len": 40000},
                    {"name": "out", "kind": "out", "dtype": "f32", "len": 16, "base": "0x100000"}
                ],
                "params": [{"ptr": "x"}, {"name": "n", "int": 16}, {"float": 0.5}, {"sym": "alpha"}],
                "globals": {"G": 3}
            }"#,
        )
        .unwrap();

        assert_eq!(
            (config.block_dim, config.grid_dim),
            ((128, 1, 1), (4, 1, 1))
        );

        let layout: Vec<_> = config
            .arrays
            .iter()
            .map(|a| (a.name.as_str(), a.base, a.elem_width, a.len))
            .collect();

        assert_eq!(
            layout,
            [
                ("x", 0x10000, 4, 16),
                ("big", 0x20000, 2, 40000),
                ("out", 0x100000, 4, 16)
            ]
        );

        assert!(matches!(
            config.params[..],
            [
                ParamValue::ArrayPtr(_),
                ParamValue::Int(16),
                ParamValue::Float(_),
                ParamValue::SymFloat(_),
            ]
        ));

        assert_eq!(config.global_values, [("G".to_string(), 3)]);
        assert_eq!(config.float_arrays.len(), 2);
    }

    #[test]
    fn reads_a_struct_parameter() {
        let config = config(
            r#"{"block": 1, "arrays": [{"name": "a", "kind": "in", "dtype": "f32", "len": 4}],
                "params": [{"name": "g", "struct": [
                    {"name": "a.ptr", "offset": 0, "ptr": "a"},
                    {"offset": 8, "u64": 18446744073709551615},
                    {"offset": 16, "i32": -4}
                ]}]}"#,
        )
        .unwrap();

        let ParamValue::Struct(fields) = &config.params[0] else {
            panic!("not a struct: {:?}", config.params[0]);
        };

        assert!(matches!(&fields[0].value, FieldValue::ArrayPtr(a) if a == "a"));

        assert!(matches!(
            fields[1].value,
            FieldValue::Int {
                value: -1,
                width: IntWidth::W8
            }
        ));

        assert!(matches!(
            fields[2].value,
            FieldValue::Int {
                value: -4,
                width: IntWidth::W4
            }
        ));

        let error = |text: &str| super::tests::config(text).unwrap_err();

        assert!(
            error(r#"{"block": 1, "params": [{"struct": [{"offset": 0, "u33": 1}]}]}"#)
                .contains("unknown struct field key `u33`")
        );

        assert!(
            error(r#"{"block": 1, "params": [{"struct": [{"offset": 0, "u8": 1, "u16": 1}]}]}"#)
                .contains("needs exactly one of `ptr` or an integer type")
        );

        assert!(
            error(r#"{"block": 1, "params": [{"struct": [{"offset": 0, "u8": 256}]}]}"#)
                .contains("does not fit in 1 bytes")
        );
    }

    #[test]
    fn reads_a_tensor_map_field() {
        let config = config(
            r#"{"block": 1, "arrays": [{"name": "a", "kind": "in", "dtype": "bf16", "len": 4096}],
                "params": [{"struct": [{"offset": 64, "tensor_map": {
                    "array": "a", "dtype": "bf16", "dims": [64, 64], "strides": [128],
                    "box": [64, 8], "swizzle": "128B"}}]}]}"#,
        )
        .unwrap();

        let ParamValue::Struct(fields) = &config.params[0] else {
            panic!("not a struct");
        };

        let FieldValue::TensorMap(map) = &fields[0].value else {
            panic!("not a tensor map: {:?}", fields[0].value);
        };

        assert_eq!(
            (map.elemtype, map.swizzle),
            (TensorElemType::Bf16, TensorSwizzleMode::Swizzle128B)
        );

        assert_eq!(map.element_strides, [1, 1]);

        assert_eq!(map.fill, TensorFillMode::Zero);

        let error = super::tests::config(
            r#"{"block": 1, "params": [{"struct": [{"offset": 0, "tensor_map": {
                "array": "a", "dtype": "bf16", "dims": [8], "strides": [], "box": [8],
                "swizzle": "256B"}}]}]}"#,
        )
        .unwrap_err();

        assert!(
            error.contains("`swizzle` is one of none, 32B, 64B, 128B, 96B, not `256B`"),
            "{error}"
        );
    }

    #[test]
    fn reads_an_im2col_tensor_map_field() {
        let map = |shape: &str| {
            format!(
                r#"{{"block": 1, "arrays": [{{"name": "a", "kind": "in", "dtype": "f32", "len": 512}}],
                    "params": [{{"struct": [{{"offset": 0, "tensor_map": {{
                        "array": "a", "dtype": "f32", "dims": [32, 4, 4, 1],
                        "strides": [128, 512, 2048], {shape}}}}}]}}]}}"#
            )
        };
        let im2col = r#""im2col": {"lower_corner": [-1, 0], "upper_corner": [-1, -2],
                        "channels_per_pixel": 32, "pixels_per_column": 16}"#;

        let config = config(&map(im2col)).unwrap();

        let ParamValue::Struct(fields) = &config.params[0] else {
            panic!("not a struct");
        };

        let FieldValue::TensorMap(tensor_map) = &fields[0].value else {
            panic!("not a tensor map: {:?}", fields[0].value);
        };

        assert_eq!(
            tensor_map.mode,
            TensorMapMode::Im2col(Im2colBox {
                lower_corner: vec![-1, 0],
                upper_corner: vec![-1, -2],
                channels_per_pixel: 32,
                pixels_per_column: 16,
            })
        );

        let error = |shape: &str| super::tests::config(&map(shape)).unwrap_err();

        let both = format!(r#""box": [32, 16], {im2col}"#);
        assert!(error(&both).contains("give exactly one of `box` and `im2col`"));

        assert!(error(r#""swizzle": "none""#).contains("give exactly one of `box` and `im2col`"));

        let far_corner = im2col.replace("[-1, -2]", "[-1, -200]");
        assert!(error(&far_corner).contains("corner offsets in -128..=127 for 4 dims, not -200"));
    }

    #[test]
    fn rejects_ambiguous_or_misspelled_entries() {
        let error = |text: &str| config(text).unwrap_err();

        assert!(error(r#"{"block": 32, "grids": 2}"#).contains("unknown field `grids`"));
        assert!(error(r#"{"block": 32, "cluster": [2, 1, 1]}"#).contains("one CTA per cluster"));
        assert!(config(r#"{"block": 32, "cluster": [1, 1, 1]}"#).is_ok());
        let analyzed = config(r#"{"block": 32, "grid": [4, 2], "cta": [3, 1]}"#);
        assert_eq!(analyzed.unwrap().cta, (3, 1, 0));
        assert!(error(r#"{"block": 32, "grid": 4, "cta": 4}"#).contains("outside the grid"));

        assert!(
            error(r#"{"block": 32, "params": [{"int": 1, "float": 1.0}]}"#)
                .contains("parameter 0: give exactly one of")
        );

        assert!(error(
            r#"{"block": 32, "arrays": [{"name": "a", "kind": "in", "dtype": "f32", "elem_width": 4, "len": 1}]}"#
        )
        .contains("array 'a': give exactly one of `dtype` and `elem_width`"));

        assert!(error(r#"{"block": [1, 2, 3, 4]}"#).contains("`block` takes one to three numbers"));
    }

    #[test]
    fn validates_the_resulting_config() {
        let overlapping = r#"{"block": 32, "arrays": [
            {"name": "a", "kind": "in", "dtype": "f32", "len": 64, "base": 65536},
            {"name": "b", "kind": "out", "dtype": "f32", "len": 64, "base": 65600}
        ]}"#;

        assert!(config(overlapping).is_err());
    }
}
