//! The parsed, not yet instantiated spec: declarations plus output equations,
//! with bodies parsed straight into `crate::spec::{SpecExpr,
//! IndexExpr}`.

use crate::spec::SpecExpr;
use revolta_common::span::Span;

/// A `dim NAME;` declaration: a named integer bound, resolved to a
/// concrete `u64` at instantiation time (e.g. `--dim K=4096`).
#[derive(Debug, Clone)]
pub struct DimDecl {
    pub name: String,
    pub span: Span,
}

/// A `param NAME;` declaration: a symbolic scalar, matched to a kernel's
/// symbolic float parameter of the same name (e.g. GEMM's `alpha`).
#[derive(Debug, Clone)]
pub struct ParamDecl {
    pub name: String,
    pub span: Span,
}

/// What reading an array outside its shape means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Padding {
    /// An out-of-shape read is a spec error.
    None,
    /// `array NAME[...] padded;`: an out-of-shape read is 0 (convolution borders).
    Zero,
}

/// What an array's elements are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elements {
    /// Symbolic inputs (or the outputs equations define).
    Symbolic,
    /// `array NAME[...] index;`: integers the caller gives at instantiation, read only
    /// inside subscripts (a gather's offsets, `data[p, index[i]]`).
    Indices,
}

/// An `array NAME[dim, ...] [padded | index];` declaration: an array's shape, given as
/// a list of named dims (resolved to a concrete `Shape` at instantiation).
#[derive(Debug, Clone)]
pub struct ArrayDecl {
    pub name: String,
    pub dims: Vec<String>,
    pub padding: Padding,
    pub elements: Elements,
    pub span: Span,
}

/// A `NAME[var, ...] = expr;` output equation; `vars` are the loop variables
/// over `NAME`'s shape, in order (arity checked by `unfold`'s
/// `SpecError::ShapeVarMismatch`).
#[derive(Debug, Clone)]
pub struct OutputDecl {
    pub array: String,
    pub vars: Vec<String>,
    pub body: SpecExpr,
    pub span: Span,
}

/// A parsed spec file, still over named dims;
/// [`crate::instantiate::instantiate`] turns it into the `(SpecEnv,
/// Vec<OutputSpec>)` pair `unfold` needs.
#[derive(Debug, Clone, Default)]
pub struct ParsedSpec {
    pub dims: Vec<DimDecl>,
    pub params: Vec<ParamDecl>,
    pub arrays: Vec<ArrayDecl>,
    pub outputs: Vec<OutputDecl>,
}
