//! The JSON launch file (`revolta solve --config FILE`): the keys every ISA shares
//! (`description`, `kernel`, `spec`, `dims`), split off by `LaunchFile`, and the field types
//! the ISAs' own configs' `from_launch` share: dims, addresses, arrays laid out in
//! memory, parameters. Each analysis crate's `launch` module documents its own keys.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// Where the first array without a `base` starts, and the alignment of every such array.
pub const ARRAY_ALIGN: u64 = 0x10000;

/// A launch file: what every ISA shares, and the ISA's own keys left for its config.
#[derive(Debug, Clone, Default)]
pub struct LaunchFile {
    pub description: Option<String>,
    pub kernel: Option<String>,
    pub spec: Option<SpecFile>,
    pub config: Map<String, Value>,
}

/// A spec the kernel's outputs are checked against, at the values of its dims.
#[derive(Debug, Clone)]
pub struct SpecFile {
    /// As the launch file wrote it: relative to the launch file's directory.
    pub path: PathBuf,
    pub dims: BTreeMap<String, u64>,
}

impl LaunchFile {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let value = serde_json::from_str(text).map_err(|e| e.to_string())?;

        Self::from_value(value)
    }

    pub fn from_value(value: Value) -> Result<Self, String> {
        let Value::Object(mut config) = value else {
            return Err("a launch is a JSON object".into());
        };

        let description = take(&mut config, "description")?;
        let kernel = take(&mut config, "kernel")?;
        let spec: Option<PathBuf> = take(&mut config, "spec")?;
        let dims: Option<BTreeMap<String, u64>> = take(&mut config, "dims")?;

        let spec = match (spec, dims) {
            (Some(path), dims) => Some(SpecFile {
                path,
                dims: dims.unwrap_or_default(),
            }),
            (None, Some(dims)) if !dims.is_empty() => return Err("`dims` needs a `spec`".into()),
            (None, _) => None,
        };

        Ok(LaunchFile {
            description,
            kernel,
            spec,
            config,
        })
    }
}

fn take<T: DeserializeOwned>(
    config: &mut Map<String, Value>,
    key: &str,
) -> Result<Option<T>, String> {
    config
        .remove(key)
        .map(|value| serde_json::from_value(value).map_err(|e| format!("`{key}`: {e}")))
        .transpose()
}

/// `config` as an ISA's own keys, every key it does not take an error.
pub fn parse_config<T: DeserializeOwned>(config: &Map<String, Value>) -> Result<T, String> {
    serde_json::from_value(Value::Object(config.clone())).map_err(|e| e.to_string())
}

/// A number, or one to three: `block`, `grid` and `cta`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Dims {
    One(u32),
    Many(Vec<u32>),
}

impl Dims {
    /// A size: its missing dimensions are 1.
    pub fn resolve(self, field: &str) -> Result<(u32, u32, u32), String> {
        self.resolve_with(field, 1)
    }

    /// A coordinate: its missing dimensions are 0.
    pub fn resolve_from_zero(self, field: &str) -> Result<(u32, u32, u32), String> {
        self.resolve_with(field, 0)
    }

    fn resolve_with(self, field: &str, missing: u32) -> Result<(u32, u32, u32), String> {
        let dims = match self {
            Dims::One(x) => vec![x],
            Dims::Many(dims) => dims,
        };

        match dims[..] {
            [x] => Ok((x, missing, missing)),
            [x, y] => Ok((x, y, missing)),
            [x, y, z] => Ok((x, y, z)),
            _ => Err(format!(
                "`{field}` takes one to three numbers, got {}",
                dims.len()
            )),
        }
    }
}

/// A byte address: a number, or a `"0x..."` string.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Address {
    Number(u64),
    Text(String),
}

impl Address {
    pub fn resolve(self) -> Result<u64, String> {
        match self {
            Address::Number(address) => Ok(address),
            Address::Text(text) => text
                .strip_prefix("0x")
                .and_then(|hex| u64::from_str_radix(hex, 16).ok())
                .ok_or_else(|| format!("`base` '{text}' is not a 0x-prefixed hex number")),
        }
    }
}

/// A global-memory array as a launch file writes it: its element size a `dtype` or an
/// `elem_width` in bytes, its length a `shape` or a `len`, placed by `lay_out`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Array {
    pub name: String,
    pub kind: ArrayKind,
    pub dtype: Option<String>,
    pub elem_width: Option<u64>,
    pub shape: Option<Vec<u64>>,
    pub len: Option<u64>,
    pub base: Option<Address>,
    /// Concrete elements of an `in` or `index` array, each an integer in `[-2^31, 2^32)`.
    pub contents: Option<Vec<i64>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArrayKind {
    In,
    Out,
    Inout,
    Index,
}

/// An array placed in memory, its `contents` 32-bit words.
#[derive(Debug, Clone)]
pub struct PlacedArray {
    pub name: String,
    pub kind: ArrayKind,
    pub dtype: Option<String>,
    pub elem_width: u64,
    pub len: u64,
    pub base: u64,
    pub contents: Option<Vec<u32>>,
}

/// An array without a `base` starts at the first `ARRAY_ALIGN` boundary past every array
/// before it.
pub fn lay_out(arrays: Vec<Array>) -> Result<Vec<PlacedArray>, String> {
    let mut placed = Vec::new();
    let mut next_base = ARRAY_ALIGN;

    for array in arrays {
        let name = array.name.clone();

        let array = place(array, next_base).map_err(|e| format!("array '{name}': {e}"))?;

        let end = array.base.saturating_add(array.elem_width * array.len);
        next_base = next_base.max(align_up(end));

        placed.push(array);
    }

    Ok(placed)
}

fn align_up(address: u64) -> u64 {
    address.div_ceil(ARRAY_ALIGN).saturating_mul(ARRAY_ALIGN)
}

fn place(array: Array, default_base: u64) -> Result<PlacedArray, String> {
    let elem_width = match (&array.dtype, array.elem_width) {
        (Some(dtype), None) => {
            dtype_width(dtype).ok_or_else(|| format!("unknown dtype '{dtype}'"))?
        }
        (None, Some(width)) => width,
        _ => return Err("give exactly one of `dtype` and `elem_width`".into()),
    };

    let len = match (array.shape, array.len) {
        (Some(shape), None) => element_count(&shape)?,
        (None, Some(len)) => len,
        _ => return Err("give exactly one of `shape` and `len`".into()),
    };

    let base = match array.base {
        Some(base) => base.resolve()?,
        None => default_base,
    };

    let contents = array
        .contents
        .map(|contents| words(array.kind, &contents))
        .transpose()?;

    Ok(PlacedArray {
        name: array.name,
        kind: array.kind,
        dtype: array.dtype,
        elem_width,
        len,
        base,
        contents,
    })
}

/// `contents` as 32-bit words, an integer in `[-2^31, 2^32)` giving its two's complement.
fn words(kind: ArrayKind, contents: &[i64]) -> Result<Vec<u32>, String> {
    if !matches!(kind, ArrayKind::In | ArrayKind::Index) {
        return Err("only an `in` or `index` array has `contents`".into());
    }

    contents
        .iter()
        .map(|&value| match value {
            -0x8000_0000..0 => Ok(value as i32 as u32),
            0..=0xffff_ffff => Ok(value as u32),
            _ => Err(format!("{value} is not a 32-bit word")),
        })
        .collect()
}

fn element_count(shape: &[u64]) -> Result<u64, String> {
    let mut count: u64 = 1;

    for &dim in shape {
        count = count
            .checked_mul(dim)
            .ok_or("`shape` has more elements than fit in u64")?;
    }

    Ok(count)
}

/// Bytes per element of a PTX (`f32`, `b16`), Triton (`fp32`) or fp8 (`e4m3`) type name.
pub fn dtype_width(dtype: &str) -> Option<u64> {
    match dtype {
        "b8" | "s8" | "u8" | "i8" | "e4m3" | "e5m2" | "fp8" => Some(1),
        "b16" | "s16" | "u16" | "i16" | "f16" | "fp16" | "bf16" => Some(2),
        "b32" | "s32" | "u32" | "i32" | "f32" | "fp32" | "tf32" => Some(4),
        "b64" | "s64" | "u64" | "i64" | "f64" | "fp64" => Some(8),
        _ => None,
    }
}

/// A kernel parameter as a launch file writes it: exactly one of `int`, `float`, `sym`,
/// `ptr` and `struct`, with an optional `name` for the reader.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Param {
    pub name: Option<String>,
    int: Option<i64>,
    float: Option<f64>,
    sym: Option<String>,
    ptr: Option<String>,
    #[serde(rename = "struct")]
    fields: Option<Value>,
}

#[derive(Debug, Clone)]
pub enum ParamValue {
    Int(i64),
    Float(f64),
    /// A symbolic float input, by name.
    Sym(String),
    /// An array's base address, by name.
    Ptr(String),
    /// A by-value struct's fields, as written: only PTX reads them.
    Struct(Value),
}

impl Param {
    pub fn resolve(self) -> Result<ParamValue, String> {
        match (self.int, self.float, self.sym, self.ptr, self.fields) {
            (Some(value), None, None, None, None) => Ok(ParamValue::Int(value)),
            (None, Some(value), None, None, None) => Ok(ParamValue::Float(value)),
            (None, None, Some(name), None, None) => Ok(ParamValue::Sym(name)),
            (None, None, None, Some(array), None) => Ok(ParamValue::Ptr(array)),
            (None, None, None, None, Some(fields)) => Ok(ParamValue::Struct(fields)),
            _ => Err("give exactly one of `int`, `float`, `sym`, `ptr` and `struct`".into()),
        }
    }
}

/// Every parameter's value, in declaration order; an error names the parameter's position.
pub fn resolve_params(params: Vec<Param>) -> Result<Vec<ParamValue>, String> {
    params
        .into_iter()
        .enumerate()
        .map(|(position, param)| {
            param
                .resolve()
                .map_err(|e| format!("parameter {position}: {e}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_the_shared_keys_from_the_isa_config() {
        let launch = LaunchFile::from_json(
            r#"{"description": "d", "kernel": "k", "spec": "k.spec", "dims": {"N": 4},
                "block": 32, "arrays": []}"#,
        )
        .unwrap();

        assert_eq!(launch.kernel.as_deref(), Some("k"));
        let spec = launch.spec.unwrap();
        assert_eq!(
            (spec.path.to_str(), spec.dims.get("N")),
            (Some("k.spec"), Some(&4))
        );

        let keys: Vec<&String> = launch.config.keys().collect();
        assert_eq!(keys, ["arrays", "block"]);

        let error = LaunchFile::from_json(r#"{"dims": {"N": 4}}"#).unwrap_err();
        assert!(error.contains("`dims` needs a `spec`"), "{error}");
    }

    #[test]
    fn lays_out_arrays_on_64_kib_boundaries() {
        let arrays: Vec<Array> = serde_json::from_str(
            r#"[{"name": "x", "kind": "in", "dtype": "f32", "shape": [4, 4]},
                {"name": "big", "kind": "in", "elem_width": 2, "len": 40000},
                {"name": "idx", "kind": "index", "dtype": "i32", "len": 2, "contents": [-1, 7]},
                {"name": "out", "kind": "out", "dtype": "f32", "len": 16, "base": "0x100000"}]"#,
        )
        .unwrap();

        let placed = lay_out(arrays).unwrap();
        let layout: Vec<_> = placed
            .iter()
            .map(|a| (a.name.as_str(), a.base, a.elem_width, a.len))
            .collect();

        assert_eq!(
            layout,
            [
                ("x", 0x10000, 4, 16),
                ("big", 0x20000, 2, 40000),
                ("idx", 0x40000, 4, 2),
                ("out", 0x100000, 4, 16)
            ]
        );
        assert_eq!(placed[2].contents.as_deref(), Some(&[0xffff_ffff, 7][..]));

        let reject = |text: &str| lay_out(serde_json::from_str(text).unwrap()).unwrap_err();

        assert!(
            reject(r#"[{"name": "a", "kind": "in", "dtype": "f32", "elem_width": 4, "len": 1}]"#)
                .contains("array 'a': give exactly one of `dtype` and `elem_width`")
        );
        assert!(
            reject(r#"[{"name": "a", "kind": "in", "dtype": "f33", "len": 1}]"#)
                .contains("unknown dtype 'f33'")
        );
        assert!(
            reject(r#"[{"name": "a", "kind": "out", "dtype": "f32", "len": 1, "contents": [1]}]"#)
                .contains("only an `in` or `index` array has `contents`")
        );
    }

    #[test]
    fn resolves_params_and_dims() {
        let params: Vec<Param> = serde_json::from_str(
            r#"[{"ptr": "x"}, {"name": "n", "int": 16}, {"float": 0.5}, {"sym": "alpha"},
                {"struct": [{"offset": 0, "ptr": "x"}]}]"#,
        )
        .unwrap();

        assert!(matches!(
            resolve_params(params).unwrap()[..],
            [
                ParamValue::Ptr(_),
                ParamValue::Int(16),
                ParamValue::Float(_),
                ParamValue::Sym(_),
                ParamValue::Struct(_),
            ]
        ));

        let ambiguous: Vec<Param> = serde_json::from_str(r#"[{"int": 1, "float": 1.0}]"#).unwrap();
        assert!(
            resolve_params(ambiguous)
                .unwrap_err()
                .contains("parameter 0: give exactly one of")
        );

        assert_eq!(Dims::Many(vec![4, 2]).resolve("grid").unwrap(), (4, 2, 1));
        assert_eq!(
            Dims::Many(vec![3, 1]).resolve_from_zero("cta").unwrap(),
            (3, 1, 0)
        );
        assert!(
            Dims::Many(vec![1, 2, 3, 4])
                .resolve("block")
                .unwrap_err()
                .contains("`block` takes one to three numbers")
        );
    }
}
