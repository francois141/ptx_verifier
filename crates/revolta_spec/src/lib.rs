//! Specs: parses `.spec` source (`dim`/`array` declarations plus
//! `NAME[vars] = expr;` equations) via [`parse::parse_spec`],
//! [`instantiate::instantiate`] resolves dims into the mathematical form (`spec`),
//! and [`spec::unfold`] expands it into `revolta_expr` expressions;
//! [`extract_expressions_from_spec`] runs all three.

use std::collections::HashMap;
use std::fmt;

use revolta_expr::FullOutputs;

pub mod ast;
pub mod instantiate;
pub mod lex;
pub mod parse;
pub mod spec;

pub use ast::{ArrayDecl, DimDecl, Elements, OutputDecl, Padding, ParamDecl, ParsedSpec};
pub use instantiate::{InstantiateErrorKind, instantiate, instantiate_with_indices};
pub use parse::{ParseError, ParseErrorKind, parse_spec};
pub use spec::{
    Comparison, Condition, IndexExpr, OutputSpec, ReduceOp, Shape, SpecEnv, SpecError, SpecExpr,
    footprint, unfold,
};

/// Why a spec's source could not be turned into expressions, by stage.
#[derive(Debug)]
pub enum ExtractError {
    Parse(ParseError),
    Instantiate(InstantiateErrorKind),
    Unfold(SpecError),
}

impl fmt::Display for ExtractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "parse error: {}", e.error),
            Self::Instantiate(e) => write!(f, "{e}"),
            Self::Unfold(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ExtractError {}

/// Every output element of the spec `source` as a Revolta expression, with each dim set from
/// `dims` (dim name -> value).
pub fn extract_expressions_from_spec(
    source: &str,
    dims: &HashMap<String, u64>,
) -> Result<FullOutputs, ExtractError> {
    extract_expressions_from_spec_with_indices(source, dims, &HashMap::new())
}

/// `extract_expressions_from_spec`, with each index array's integers, row-major, from
/// `indices` (array name -> integers).
pub fn extract_expressions_from_spec_with_indices(
    source: &str,
    dims: &HashMap<String, u64>,
    indices: &HashMap<String, Vec<i64>>,
) -> Result<FullOutputs, ExtractError> {
    let parsed = parse_spec(source).map_err(ExtractError::Parse)?;
    let (env, specs) =
        instantiate_with_indices(&parsed, dims, indices).map_err(ExtractError::Instantiate)?;
    unfold(&specs, &env, 0).map_err(ExtractError::Unfold)
}
