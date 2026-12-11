//! Mathematical specs: an output array as a formula over other arrays, unfolded into
//! [`FullOutputs`] with the same [`ExprArena`] constructors the interpreter uses, so a
//! kernel checks against a spec like against a second kernel. Bounds/indices are concrete.

use std::collections::{HashMap, HashSet};
use std::fmt;

use revolta_expr::FullOutputs;
use revolta_expr::lower::LowerError;
use revolta_expr::symbolic_full::{ExprArena, ExprId, NanError, StringId, Type, Width};

/// The type of a spec's bitwise operations: every opaque word operation is on 32-bit words.
const WORD: Type = Type::Bits(Width(32));

/// A row-major shape flattening a multi-dimensional index into the flat element index of
/// `InputElement` and `FullOutputs::outputs` - the convention a kernel's own address
/// arithmetic produces, so a spec's reads/writes line up with the interpreter's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape(Vec<u64>);

impl Shape {
    pub fn new(dims: impl Into<Vec<u64>>) -> Self {
        Shape(dims.into())
    }

    pub fn dims(&self) -> &[u64] {
        &self.0
    }

    pub fn rank(&self) -> usize {
        self.0.len()
    }

    /// Total element count (product of dims; 1 for a rank-0 shape).
    pub fn size(&self) -> u64 {
        self.0.iter().product()
    }

    /// Flatten a multi-dim index (same rank as the shape, each component
    /// already checked in bounds) to a flat row-major element index.
    fn flatten(&self, indices: &[u64]) -> u64 {
        debug_assert_eq!(indices.len(), self.0.len());
        self.0
            .iter()
            .zip(indices)
            .fold(0u64, |flat, (&d, &i)| flat * d + i)
    }

    /// Every multi-dim index in ascending flat order (so `unfold`'s
    /// per-array element list comes out sorted by index, matching
    /// `FullOutputs::outputs`'s contract).
    fn indices(&self) -> impl Iterator<Item = Vec<u64>> + '_ {
        (0..self.size()).map(move |mut flat| {
            let mut idx = vec![0u64; self.0.len()];
            for (slot, &d) in idx.iter_mut().zip(&self.0).rev() {
                *slot = flat % d;
                flat /= d;
            }
            idx
        })
    }
}

/// The operator combining a reduction's terms; an enum (not a bool) so the empty-range
/// identity (`sum` = 0, `max` = -infinity) and future additions stay exhaustively matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReduceOp {
    Sum,
    Max,
}

/// The comparison of a `where` condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparison {
    Greater,
    GreaterEq,
    Less,
    LessEq,
    Equal,
    NotEqual,
}

/// `lhs op rhs`, a `where`'s condition: a truth value, never itself a value, so a spec
/// cannot add or multiply one.
#[derive(Debug, Clone)]
pub struct Condition {
    pub op: Comparison,
    pub lhs: SpecExpr,
    pub rhs: SpecExpr,
}

/// An index expression: the small integer sublanguage allowed in array index position.
/// Deliberately not full `SpecExpr` - an index must resolve to one concrete `u64` per
/// element, as a kernel's own addresses must, so the arrays it reads are index arrays,
/// whose integers the caller gives.
#[derive(Debug, Clone, PartialEq)]
pub enum IndexExpr {
    Int(u64),
    Var(String),
    /// An element of an index array, e.g. `index[i]` in `data[p, index[i]]`.
    Read {
        array: String,
        indices: Vec<IndexExpr>,
    },
    Add(Box<IndexExpr>, Box<IndexExpr>),
    Sub(Box<IndexExpr>, Box<IndexExpr>),
    Mul(Box<IndexExpr>, Box<IndexExpr>),
}

impl IndexExpr {
    pub fn int(v: u64) -> Self {
        IndexExpr::Int(v)
    }

    pub fn var(name: impl Into<String>) -> Self {
        IndexExpr::Var(name.into())
    }
}

impl std::ops::Add for IndexExpr {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        IndexExpr::Add(Box::new(self), Box::new(other))
    }
}

impl std::ops::Sub for IndexExpr {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        IndexExpr::Sub(Box::new(self), Box::new(other))
    }
}

impl std::ops::Mul for IndexExpr {
    type Output = Self;
    fn mul(self, other: Self) -> Self {
        IndexExpr::Mul(Box::new(self), Box::new(other))
    }
}

/// A symbolic math expression: constants, array reads, arithmetic, and `Reduce` (unrolled
/// over a concrete range at unfold time). Evaluating one under a `SpecEnv` and bound
/// variables yields an `ExprId` of the same kind the interpreter produces.
#[derive(Debug, Clone)]
pub enum SpecExpr {
    Int(i64),
    Real(f64),
    /// A bound variable: an output index (from `OutputSpec::vars`) or a
    /// `Reduce`'s loop variable.
    Var(String),
    /// `array[indices]`, flattened row-major per `SpecEnv::arrays`.
    Index {
        array: String,
        indices: Vec<IndexExpr>,
    },
    Add(Box<SpecExpr>, Box<SpecExpr>),
    Sub(Box<SpecExpr>, Box<SpecExpr>),
    Mul(Box<SpecExpr>, Box<SpecExpr>),
    Div(Box<SpecExpr>, Box<SpecExpr>),
    Neg(Box<SpecExpr>),
    Min(Box<SpecExpr>, Box<SpecExpr>),
    Max(Box<SpecExpr>, Box<SpecExpr>),
    Exp(Box<SpecExpr>),
    Log(Box<SpecExpr>),
    Sqrt(Box<SpecExpr>),
    Abs(Box<SpecExpr>),
    Sign(Box<SpecExpr>),
    Erf(Box<SpecExpr>),
    /// The opaque bitwise operations on 32-bit words, as a kernel's `.b32` instructions compute
    /// them: `and`, `or`, `xor`, `shl` and `shr` (logical) of a word and a word or shift amount.
    BitAnd(Box<SpecExpr>, Box<SpecExpr>),
    BitOr(Box<SpecExpr>, Box<SpecExpr>),
    BitXor(Box<SpecExpr>, Box<SpecExpr>),
    Shl(Box<SpecExpr>, Box<SpecExpr>),
    Shr(Box<SpecExpr>, Box<SpecExpr>),
    /// The complement of a 32-bit word, as `not.b32` computes it, opaque.
    BitNot(Box<SpecExpr>),
    /// The number of set bits of a 32-bit word, opaque.
    Popc(Box<SpecExpr>),
    /// `op_{var=start}^{end-1} body`, unrolled into `end - start` terms combined by `op`
    /// (empty-range identity: `0` for `Sum`, `-infinity` for `Max`, as in `ExprArena::max`
    /// chains). The ends are index expressions over dims and enclosing variables.
    Reduce {
        op: ReduceOp,
        var: String,
        start: IndexExpr,
        end: IndexExpr,
        body: Box<SpecExpr>,
    },
    /// `then` where `condition` holds, else `otherwise`, as a kernel's `selp` of a `setp`.
    Where {
        condition: Box<Condition>,
        then: Box<SpecExpr>,
        otherwise: Box<SpecExpr>,
    },
    /// An output element the kernel does not write: only as the whole value of an element,
    /// chosen by a `where` on index values, which leaves the element out of the footprint.
    Unwritten,
    /// `body` with `name` standing for `value`, which is built once however often `body`
    /// reads it. A let-bound name is a value, never a subscript.
    Let {
        name: String,
        value: Box<SpecExpr>,
        body: Box<SpecExpr>,
    },
}

impl SpecExpr {
    pub fn int(v: i64) -> Self {
        SpecExpr::Int(v)
    }

    pub fn real(v: f64) -> Self {
        SpecExpr::Real(v)
    }

    pub fn var(name: impl Into<String>) -> Self {
        SpecExpr::Var(name.into())
    }

    pub fn index(array: impl Into<String>, indices: impl Into<Vec<IndexExpr>>) -> Self {
        SpecExpr::Index {
            array: array.into(),
            indices: indices.into(),
        }
    }

    pub fn min(self, other: Self) -> Self {
        SpecExpr::Min(Box::new(self), Box::new(other))
    }

    pub fn max(self, other: Self) -> Self {
        SpecExpr::Max(Box::new(self), Box::new(other))
    }

    pub fn exp(self) -> Self {
        SpecExpr::Exp(Box::new(self))
    }

    pub fn log(self) -> Self {
        SpecExpr::Log(Box::new(self))
    }

    pub fn sqrt(self) -> Self {
        SpecExpr::Sqrt(Box::new(self))
    }

    pub fn abs(self) -> Self {
        SpecExpr::Abs(Box::new(self))
    }

    pub fn sign(self) -> Self {
        SpecExpr::Sign(Box::new(self))
    }

    pub fn erf(self) -> Self {
        SpecExpr::Erf(Box::new(self))
    }

    pub fn select(condition: Condition, then: Self, otherwise: Self) -> Self {
        SpecExpr::Where {
            condition: Box::new(condition),
            then: Box::new(then),
            otherwise: Box::new(otherwise),
        }
    }

    pub fn bit_not(self) -> Self {
        SpecExpr::BitNot(Box::new(self))
    }

    pub fn popc(self) -> Self {
        SpecExpr::Popc(Box::new(self))
    }

    pub fn reduce(
        op: ReduceOp,
        var: impl Into<String>,
        start: IndexExpr,
        end: IndexExpr,
        body: Self,
    ) -> Self {
        SpecExpr::Reduce {
            op,
            var: var.into(),
            start,
            end,
            body: Box::new(body),
        }
    }

    /// `sum(var in 0..end, body)`.
    pub fn sum(var: impl Into<String>, end: IndexExpr, body: Self) -> Self {
        Self::reduce(ReduceOp::Sum, var, IndexExpr::Int(0), end, body)
    }

    /// `max(var in 0..end, body)`.
    pub fn max_reduce(var: impl Into<String>, end: IndexExpr, body: Self) -> Self {
        Self::reduce(ReduceOp::Max, var, IndexExpr::Int(0), end, body)
    }
}

impl std::ops::Add for SpecExpr {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        SpecExpr::Add(Box::new(self), Box::new(other))
    }
}

impl std::ops::Sub for SpecExpr {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        SpecExpr::Sub(Box::new(self), Box::new(other))
    }
}

impl std::ops::Mul for SpecExpr {
    type Output = Self;
    fn mul(self, other: Self) -> Self {
        SpecExpr::Mul(Box::new(self), Box::new(other))
    }
}

impl std::ops::Div for SpecExpr {
    type Output = Self;
    fn div(self, other: Self) -> Self {
        SpecExpr::Div(Box::new(self), Box::new(other))
    }
}

impl std::ops::Neg for SpecExpr {
    type Output = Self;
    fn neg(self) -> Self {
        SpecExpr::Neg(Box::new(self))
    }
}

/// One output array's definition: for every index in `shape` (row-major),
/// bind `vars[d]` to that dimension's concrete value and evaluate `body`.
/// `vars` must have the same length as `shape`.
#[derive(Debug, Clone)]
pub struct OutputSpec {
    pub array: String,
    pub shape: Shape,
    pub vars: Vec<String>,
    pub body: SpecExpr,
}

/// The concrete context a spec unfolds under: named loop bounds (e.g. `K` in matmul), the
/// shapes of every array a `SpecExpr::Index` reads, the scalar parameters (symbolic, matched
/// to a kernel's `SymFloat` params by name), and the arrays whose out-of-shape reads are 0.
#[derive(Debug, Clone, Default)]
pub struct SpecEnv {
    pub dims: HashMap<String, u64>,
    pub arrays: HashMap<String, Shape>,
    pub params: HashSet<String>,
    pub zero_padded: HashSet<String>,
    /// Each index array's integers, row-major over its shape in `arrays`.
    pub indices: HashMap<String, Vec<i64>>,
}

/// Errors from unfolding a spec: all boundary violations in the spec
/// itself (an unbound variable, an unknown array/dim, a rank or bounds
/// mismatch) or in a float literal (see `NanError`).
#[derive(Debug)]
pub enum SpecError {
    UnboundVar(String),
    /// `unwritten` read inside an expression rather than as an element's whole value.
    UnwrittenInExpression {
        array: String,
        index: u64,
    },
    UnknownArray(String),
    ShapeVarMismatch {
        array: String,
        expected: usize,
        found: usize,
    },
    IndexRankMismatch {
        array: String,
        expected: usize,
        found: usize,
    },
    IndexOutOfBounds {
        array: String,
        index: Vec<i64>,
        shape: Vec<u64>,
    },
    /// A non-empty reduction range of `var` starting below 0.
    NegativeRangeStart {
        var: String,
        start: i64,
    },
    /// A subscript reading an array that is not an index array.
    NotAnIndexArray(String),
    /// An index array read as a value rather than inside a subscript.
    IndexArrayAsValue(String),
    /// A let-bound name read inside a subscript.
    LetInSubscript(String),
    Nan(NanError),
    /// The unfolded spec does not lower to the simplified language.
    Lower(LowerError),
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnboundVar(name) => write!(f, "unbound variable '{}'", name),
            Self::UnwrittenInExpression { array, index } => write!(
                f,
                "'unwritten' inside an expression of {array}[{index}] (it must be the element's value)"
            ),
            Self::NegativeRangeStart { var, start } => {
                write!(f, "the range of '{var}' starts at {start}, below 0")
            }
            Self::UnknownArray(name) => write!(f, "unknown array '{}'", name),
            Self::NotAnIndexArray(name) => write!(
                f,
                "array '{name}' is read in a subscript, but only an index array's integers can be"
            ),
            Self::IndexArrayAsValue(name) => {
                write!(f, "index array '{name}' is read outside a subscript")
            }
            Self::LetInSubscript(name) => {
                write!(
                    f,
                    "let-bound '{name}' is a value, but it is read in a subscript"
                )
            }
            Self::ShapeVarMismatch {
                array,
                expected,
                found,
            } => write!(
                f,
                "output '{}': {} shape dims but {} bound variables",
                array, expected, found
            ),
            Self::IndexRankMismatch {
                array,
                expected,
                found,
            } => write!(
                f,
                "array '{}': indexed with {} indices but shape has rank {}",
                array, found, expected
            ),
            Self::IndexOutOfBounds {
                array,
                index,
                shape,
            } => write!(
                f,
                "array '{}': index {:?} out of bounds for shape {:?}",
                array, index, shape
            ),
            Self::Nan(_) => write!(f, "spec contains a NaN float literal"),
            Self::Lower(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for SpecError {}

impl From<LowerError> for SpecError {
    fn from(e: LowerError) -> Self {
        Self::Lower(e)
    }
}

impl From<NanError> for SpecError {
    fn from(e: NanError) -> Self {
        Self::Nan(e)
    }
}

/// Unfold every `OutputSpec` into one `FullOutputs` over one shared arena (repeated reads
/// share `InputElement` identity). `sample` keeps each array's first `sample` indices (0 =
/// all), bounding construction too; sample the kernel's output identically so indices pair.
pub fn unfold(specs: &[OutputSpec], env: &SpecEnv, sample: u64) -> Result<FullOutputs, SpecError> {
    let mut arena = ExprArena::new();
    let mut array_ids: HashMap<String, StringId> = HashMap::new();
    let mut memo: ReduceMemo = HashMap::new();
    let mut outputs = Vec::with_capacity(specs.len());
    for spec in specs {
        if spec.vars.len() != spec.shape.rank() {
            return Err(SpecError::ShapeVarMismatch {
                array: spec.array.clone(),
                expected: spec.shape.rank(),
                found: spec.vars.len(),
            });
        }
        let limit = match sample {
            0 => spec.shape.size(),
            n => spec.shape.size().min(n),
        } as usize;
        let mut elems = Vec::with_capacity(limit);
        for idx in spec.shape.indices().take(limit) {
            let bindings: Bindings = spec
                .vars
                .iter()
                .cloned()
                .zip(idx.iter().map(|&i| Bound::Index(i)))
                .collect();
            let flat = spec.shape.flatten(&idx);
            let value = eval(
                &spec.body,
                env,
                &bindings,
                &mut arena,
                &mut array_ids,
                &mut memo,
            )?;
            if !arena.is_undefined(value) {
                elems.push((flat, value));
            }
        }
        outputs.push((spec.array.clone(), elems));
    }
    let dependence = arena.undefined_dependence();
    for (array, elems) in &outputs {
        if let Some(&(flat, _)) = elems.iter().find(|&&(_, value)| dependence[value]) {
            return Err(SpecError::UnwrittenInExpression {
                array: array.clone(),
                index: flat,
            });
        }
    }
    Ok(FullOutputs { arena, outputs })
}

/// The flat indices each output writes: every element of its shape but those whose value is
/// `unwritten`, as the `where`s on index values decide without building any value.
pub fn footprint(
    specs: &[OutputSpec],
    env: &SpecEnv,
) -> Result<Vec<(String, Vec<u64>)>, SpecError> {
    let mut out = Vec::with_capacity(specs.len());
    for spec in specs {
        let mut written = Vec::new();
        for idx in spec.shape.indices() {
            let bindings: Bindings = spec
                .vars
                .iter()
                .cloned()
                .zip(idx.iter().map(|&i| Bound::Index(i)))
                .collect();
            if writes(&spec.body, env, &bindings)? {
                written.push(spec.shape.flatten(&idx));
            }
        }
        out.push((spec.array.clone(), written));
    }
    Ok(out)
}

/// Whether `expr` is a written value here: not `unwritten`, nor a `where` on index values that
/// takes an `unwritten` branch.
fn writes(expr: &SpecExpr, env: &SpecEnv, bindings: &Bindings) -> Result<bool, SpecError> {
    match expr {
        SpecExpr::Unwritten => Ok(false),
        SpecExpr::Where {
            condition,
            then,
            otherwise,
        } => match (
            index_value(&condition.lhs, env, bindings),
            index_value(&condition.rhs, env, bindings),
        ) {
            (Some(a), Some(b)) => {
                let holds = match condition.op {
                    Comparison::Greater => a > b,
                    Comparison::GreaterEq => a >= b,
                    Comparison::Less => a < b,
                    Comparison::LessEq => a <= b,
                    Comparison::Equal => a == b,
                    Comparison::NotEqual => a != b,
                };
                writes(if holds { then } else { otherwise }, env, bindings)
            }
            _ => Ok(true),
        },
        _ => Ok(true),
    }
}

/// `expr`'s integer value when it is built from index variables, dims and integers alone.
fn index_value(expr: &SpecExpr, env: &SpecEnv, bindings: &Bindings) -> Option<i64> {
    match expr {
        SpecExpr::Int(v) => Some(*v),
        SpecExpr::Var(name) => resolve_var(name, env, bindings).ok().map(|v| v as i64),
        SpecExpr::Add(a, b) => {
            Some(index_value(a, env, bindings)? + index_value(b, env, bindings)?)
        }
        SpecExpr::Sub(a, b) => {
            Some(index_value(a, env, bindings)? - index_value(b, env, bindings)?)
        }
        SpecExpr::Mul(a, b) => {
            Some(index_value(a, env, bindings)? * index_value(b, env, bindings)?)
        }
        _ => None,
    }
}

/// Resolve a bare name in expression/index position: a bound variable (output index or
/// loop variable) takes precedence, falling back to a `dim`'s concrete value so e.g.
/// `sum(...) / N` can reference a declared `dim` directly.
fn resolve_var(name: &str, env: &SpecEnv, bindings: &Bindings) -> Result<u64, SpecError> {
    match bindings.get(name) {
        Some(Bound::Index(v)) => Ok(*v),
        Some(Bound::Value(_)) => Err(SpecError::LetInSubscript(name.to_string())),
        None => env
            .dims
            .get(name)
            .copied()
            .ok_or_else(|| SpecError::UnboundVar(name.to_string())),
    }
}

/// Signed, so a zero-padded array's out-of-shape taps (e.g. `4 * h + kh - 2` near the
/// border) can go negative; the read site decides whether that is an error.
fn eval_index(expr: &IndexExpr, env: &SpecEnv, bindings: &Bindings) -> Result<i64, SpecError> {
    match expr {
        IndexExpr::Int(v) => Ok(*v as i64),
        IndexExpr::Var(name) => resolve_var(name, env, bindings).map(|v| v as i64),
        IndexExpr::Read { array, indices } => {
            let Some(values) = env.indices.get(array) else {
                return Err(match env.arrays.contains_key(array) {
                    true => SpecError::NotAnIndexArray(array.clone()),
                    false => SpecError::UnknownArray(array.clone()),
                });
            };
            let flat = in_bounds(array, indices, env, bindings)?;
            Ok(values[flat as usize])
        }
        IndexExpr::Add(a, b) => Ok(eval_index(a, env, bindings)? + eval_index(b, env, bindings)?),
        IndexExpr::Sub(a, b) => Ok(eval_index(a, env, bindings)? - eval_index(b, env, bindings)?),
        IndexExpr::Mul(a, b) => Ok(eval_index(a, env, bindings)? * eval_index(b, env, bindings)?),
    }
}

/// The row-major offset of `array[indices]`, which must lie within its shape.
fn in_bounds(
    array: &str,
    indices: &[IndexExpr],
    env: &SpecEnv,
    bindings: &Bindings,
) -> Result<u64, SpecError> {
    let shape = env
        .arrays
        .get(array)
        .ok_or_else(|| SpecError::UnknownArray(array.to_string()))?;
    if indices.len() != shape.rank() {
        return Err(SpecError::IndexRankMismatch {
            array: array.to_string(),
            expected: shape.rank(),
            found: indices.len(),
        });
    }
    let idx: Vec<i64> = indices
        .iter()
        .map(|e| eval_index(e, env, bindings))
        .collect::<Result<_, _>>()?;
    if idx
        .iter()
        .zip(shape.dims())
        .any(|(&i, &d)| i < 0 || i as u64 >= d)
    {
        return Err(SpecError::IndexOutOfBounds {
            array: array.to_string(),
            index: idx,
            shape: shape.dims().to_vec(),
        });
    }
    let idx: Vec<u64> = idx.into_iter().map(|i| i as u64).collect();
    Ok(shape.flatten(&idx))
}

fn array_string_id(
    array: &str,
    arena: &mut ExprArena,
    array_ids: &mut HashMap<String, StringId>,
) -> StringId {
    *array_ids
        .entry(array.to_string())
        .or_insert_with(|| arena.intern_string(array.to_string()))
}

/// `Reduce` cache keyed on the site (`SpecExpr` address, stable while `specs` is borrowed)
/// plus the bindings of the body's free variables other than its loop variable, so e.g. a
/// softmax row's max is built once per row, not once per element.
type ReduceMemo = HashMap<(usize, Vec<(String, Bound)>), ExprId>;

/// What a name in scope stands for: an output index or loop variable, or a `let`'s value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Bound {
    Index(u64),
    Value(ExprId),
}

type Bindings = HashMap<String, Bound>;

/// The variable names `expr` reads (for `Reduce`'s memo key): a nested
/// `Reduce`'s own loop variable is excluded from its body's contribution
/// (standard capture), but anything else propagates up.
fn free_vars(expr: &SpecExpr, out: &mut std::collections::HashSet<String>) {
    match expr {
        SpecExpr::Int(_) | SpecExpr::Real(_) | SpecExpr::Unwritten => {}
        SpecExpr::Var(name) => {
            out.insert(name.clone());
        }
        SpecExpr::Index { indices, .. } => {
            for idx in indices {
                index_free_vars(idx, out);
            }
        }
        SpecExpr::Add(a, b)
        | SpecExpr::Sub(a, b)
        | SpecExpr::Mul(a, b)
        | SpecExpr::Div(a, b)
        | SpecExpr::Min(a, b)
        | SpecExpr::Max(a, b)
        | SpecExpr::BitAnd(a, b)
        | SpecExpr::BitOr(a, b)
        | SpecExpr::BitXor(a, b)
        | SpecExpr::Shl(a, b)
        | SpecExpr::Shr(a, b) => {
            free_vars(a, out);
            free_vars(b, out);
        }
        SpecExpr::Neg(a)
        | SpecExpr::Exp(a)
        | SpecExpr::Log(a)
        | SpecExpr::Sqrt(a)
        | SpecExpr::Abs(a)
        | SpecExpr::Sign(a)
        | SpecExpr::Erf(a)
        | SpecExpr::BitNot(a)
        | SpecExpr::Popc(a) => {
            free_vars(a, out);
        }
        SpecExpr::Reduce {
            var,
            start,
            end,
            body,
            ..
        } => {
            let mut inner = std::collections::HashSet::new();
            free_vars(body, &mut inner);
            inner.remove(var);
            out.extend(inner);
            index_free_vars(start, out);
            index_free_vars(end, out);
        }
        SpecExpr::Where {
            condition,
            then,
            otherwise,
        } => {
            free_vars(&condition.lhs, out);
            free_vars(&condition.rhs, out);
            free_vars(then, out);
            free_vars(otherwise, out);
        }
        SpecExpr::Let { name, value, body } => {
            free_vars(value, out);
            let mut inner = std::collections::HashSet::new();
            free_vars(body, &mut inner);
            inner.remove(name);
            out.extend(inner);
        }
    }
}

fn index_free_vars(expr: &IndexExpr, out: &mut std::collections::HashSet<String>) {
    match expr {
        IndexExpr::Int(_) => {}
        IndexExpr::Var(name) => {
            out.insert(name.clone());
        }
        IndexExpr::Add(a, b) | IndexExpr::Sub(a, b) | IndexExpr::Mul(a, b) => {
            index_free_vars(a, out);
            index_free_vars(b, out);
        }
        IndexExpr::Read { indices, .. } => {
            for index in indices {
                index_free_vars(index, out);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_reduce(
    site: &SpecExpr,
    op: ReduceOp,
    var: &str,
    [start, end]: [&IndexExpr; 2],
    body: &SpecExpr,
    env: &SpecEnv,
    bindings: &Bindings,
    arena: &mut ExprArena,
    array_ids: &mut HashMap<String, StringId>,
    memo: &mut ReduceMemo,
) -> Result<ExprId, SpecError> {
    let mut relevant = std::collections::HashSet::new();
    free_vars(site, &mut relevant);
    let mut key_vars: Vec<(String, Bound)> = relevant
        .into_iter()
        .filter_map(|name| bindings.get(&name).map(|&v| (name, v)))
        .collect();
    key_vars.sort();
    let key = (site as *const SpecExpr as usize, key_vars);
    if let Some(&cached) = memo.get(&key) {
        return Ok(cached);
    }

    let [low, high] = [
        eval_index(start, env, bindings)?,
        eval_index(end, env, bindings)?,
    ];
    if low < 0 && high > low {
        return Err(SpecError::NegativeRangeStart {
            var: var.to_string(),
            start: low,
        });
    }
    let range = low.max(0) as u64..high.max(0) as u64;
    let mut inner = bindings.clone();
    let result = match op {
        ReduceOp::Sum => {
            let mut acc = arena.int(0);
            for i in range {
                inner.insert(var.to_string(), Bound::Index(i));
                let term = eval(body, env, &inner, arena, array_ids, memo)?;
                acc = arena.add(Type::Real, acc, term);
            }
            acc
        }
        ReduceOp::Max => {
            // Empty range -> -infinity, the same running-max identity
            // `ExprArena::max` already uses for its chains.
            let mut acc = arena.float_from_f64(f64::NEG_INFINITY)?;
            for i in range {
                inner.insert(var.to_string(), Bound::Index(i));
                let term = eval(body, env, &inner, arena, array_ids, memo)?;
                acc = arena.max(Type::Real, acc, term);
            }
            acc
        }
    };
    memo.insert(key, result);
    Ok(result)
}

fn eval(
    expr: &SpecExpr,
    env: &SpecEnv,
    bindings: &Bindings,
    arena: &mut ExprArena,
    array_ids: &mut HashMap<String, StringId>,
    memo: &mut ReduceMemo,
) -> Result<ExprId, SpecError> {
    match expr {
        SpecExpr::Int(v) => Ok(arena.int(*v)),
        SpecExpr::Unwritten => Ok(arena.undefined()),
        SpecExpr::Real(v) => Ok(arena.float_from_f64(*v)?),
        SpecExpr::Var(name) if let Some(&Bound::Value(value)) = bindings.get(name) => Ok(value),
        SpecExpr::Var(name) if env.params.contains(name) && !bindings.contains_key(name) => {
            Ok(arena.param_symbol(name))
        }
        SpecExpr::Var(name) => {
            let v = resolve_var(name, env, bindings)?;
            Ok(arena.int(v as i64))
        }
        SpecExpr::Index { array, indices } => {
            if env.indices.contains_key(array) {
                return Err(SpecError::IndexArrayAsValue(array.clone()));
            }
            match in_bounds(array, indices, env, bindings) {
                Ok(flat) => {
                    let sid = array_string_id(array, arena, array_ids);
                    Ok(arena.input_element(sid, flat))
                }
                Err(SpecError::IndexOutOfBounds { array: read, .. })
                    if read == *array && env.zero_padded.contains(array) =>
                {
                    Ok(arena.int(0))
                }
                Err(error) => Err(error),
            }
        }
        SpecExpr::Add(a, b) => {
            let (a, b) = (
                eval(a, env, bindings, arena, array_ids, memo)?,
                eval(b, env, bindings, arena, array_ids, memo)?,
            );
            Ok(arena.add(Type::Real, a, b))
        }
        SpecExpr::Sub(a, b) => {
            let (a, b) = (
                eval(a, env, bindings, arena, array_ids, memo)?,
                eval(b, env, bindings, arena, array_ids, memo)?,
            );
            Ok(arena.sub(Type::Real, a, b))
        }
        SpecExpr::Mul(a, b) => {
            let (a, b) = (
                eval(a, env, bindings, arena, array_ids, memo)?,
                eval(b, env, bindings, arena, array_ids, memo)?,
            );
            Ok(arena.mul(Type::Real, a, b))
        }
        SpecExpr::Div(a, b) => {
            let (a, b) = (
                eval(a, env, bindings, arena, array_ids, memo)?,
                eval(b, env, bindings, arena, array_ids, memo)?,
            );
            Ok(arena.div(Type::Real, a, b))
        }
        SpecExpr::Neg(a) => {
            let a = eval(a, env, bindings, arena, array_ids, memo)?;
            Ok(arena.neg(Type::Real, a))
        }
        SpecExpr::Min(a, b) => {
            let (a, b) = (
                eval(a, env, bindings, arena, array_ids, memo)?,
                eval(b, env, bindings, arena, array_ids, memo)?,
            );
            Ok(arena.min(Type::Real, a, b))
        }
        SpecExpr::Max(a, b) => {
            let (a, b) = (
                eval(a, env, bindings, arena, array_ids, memo)?,
                eval(b, env, bindings, arena, array_ids, memo)?,
            );
            Ok(arena.max(Type::Real, a, b))
        }
        SpecExpr::Exp(a) => {
            let a = eval(a, env, bindings, arena, array_ids, memo)?;
            Ok(arena.exp(Type::Real, a))
        }
        SpecExpr::Log(a) => {
            let a = eval(a, env, bindings, arena, array_ids, memo)?;
            Ok(arena.log(Type::Real, a))
        }
        SpecExpr::Sqrt(a) => {
            let a = eval(a, env, bindings, arena, array_ids, memo)?;
            Ok(arena.sqrt(Type::Real, a))
        }
        SpecExpr::Abs(a) => {
            let a = eval(a, env, bindings, arena, array_ids, memo)?;
            Ok(arena.abs(Type::Real, a))
        }
        SpecExpr::Sign(a) => {
            let a = eval(a, env, bindings, arena, array_ids, memo)?;
            Ok(arena.sign(Type::Real, a))
        }
        SpecExpr::Erf(a) => {
            let a = eval(a, env, bindings, arena, array_ids, memo)?;
            Ok(arena.erf(Type::Real, a))
        }
        SpecExpr::BitAnd(a, b)
        | SpecExpr::BitOr(a, b)
        | SpecExpr::BitXor(a, b)
        | SpecExpr::Shl(a, b)
        | SpecExpr::Shr(a, b) => {
            let (x, y) = (
                eval(a, env, bindings, arena, array_ids, memo)?,
                eval(b, env, bindings, arena, array_ids, memo)?,
            );
            Ok(match expr {
                SpecExpr::BitAnd(..) => arena.bit_and(WORD, x, y),
                SpecExpr::BitOr(..) => arena.bit_or(WORD, x, y),
                SpecExpr::BitXor(..) => arena.bit_xor(WORD, x, y),
                SpecExpr::Shl(..) => arena.shl(WORD, x, y),
                _ => arena.lshr(WORD, x, y),
            })
        }
        SpecExpr::Where {
            condition,
            then,
            otherwise,
        } => {
            let (lhs, rhs) = (
                eval(&condition.lhs, env, bindings, arena, array_ids, memo)?,
                eval(&condition.rhs, env, bindings, arena, array_ids, memo)?,
            );
            let holds = match condition.op {
                Comparison::Greater => arena.gt(Type::Real, lhs, rhs),
                Comparison::GreaterEq => arena.ge(Type::Real, lhs, rhs),
                Comparison::Less => arena.lt(Type::Real, lhs, rhs),
                Comparison::LessEq => arena.le(Type::Real, lhs, rhs),
                Comparison::Equal => arena.eq(Type::Real, lhs, rhs),
                Comparison::NotEqual => arena.ne(Type::Real, lhs, rhs),
            };
            // A condition on index values is decided while unfolding: only the branch it takes
            // is built, so the other may read past an array (a partial rotation's partner).
            if let Some(decided) = arena.as_bool(holds) {
                let taken = if decided { then } else { otherwise };
                return eval(taken, env, bindings, arena, array_ids, memo);
            }
            let (then, otherwise) = (
                eval(then, env, bindings, arena, array_ids, memo)?,
                eval(otherwise, env, bindings, arena, array_ids, memo)?,
            );
            Ok(arena.select(Type::Real, holds, then, otherwise))
        }
        SpecExpr::Let { name, value, body } => {
            let value = eval(value, env, bindings, arena, array_ids, memo)?;
            let mut inner = bindings.clone();
            inner.insert(name.clone(), Bound::Value(value));
            eval(body, env, &inner, arena, array_ids, memo)
        }
        SpecExpr::BitNot(a) => {
            let a = eval(a, env, bindings, arena, array_ids, memo)?;
            Ok(arena.bit_not(WORD, a))
        }
        SpecExpr::Popc(a) => {
            let a = eval(a, env, bindings, arena, array_ids, memo)?;
            Ok(arena.popc(WORD, a))
        }
        SpecExpr::Reduce {
            op,
            var,
            start,
            end,
            body,
        } => eval_reduce(
            expr,
            *op,
            var,
            [start, end],
            body,
            env,
            bindings,
            arena,
            array_ids,
            memo,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `C[i,j] = sum_k A[i,k] * B[k,j]` over an M x N x K env.
    fn matmul_spec() -> Vec<OutputSpec> {
        let body = SpecExpr::sum(
            "k",
            IndexExpr::var("K"),
            SpecExpr::index("A", vec![IndexExpr::var("i"), IndexExpr::var("k")])
                * SpecExpr::index("B", vec![IndexExpr::var("k"), IndexExpr::var("j")]),
        );
        vec![OutputSpec {
            array: "C".to_string(),
            shape: Shape::new(vec![2, 2]),
            vars: vec!["i".to_string(), "j".to_string()],
            body,
        }]
    }

    fn matmul_env() -> SpecEnv {
        SpecEnv {
            dims: HashMap::from([("K".to_string(), 3)]),
            arrays: HashMap::from([
                ("A".to_string(), Shape::new(vec![2, 3])),
                ("B".to_string(), Shape::new(vec![3, 2])),
            ]),
            ..SpecEnv::default()
        }
    }

    #[test]
    fn unfold_produces_one_element_per_output_index_in_ascending_order() {
        let output = unfold(&matmul_spec(), &matmul_env(), 0).unwrap();
        assert_eq!(output.outputs.len(), 1);
        let (name, elems) = &output.outputs[0];
        assert_eq!(name, "C");
        let indices: Vec<u64> = elems.iter().map(|&(i, _)| i).collect();
        assert_eq!(indices, vec![0, 1, 2, 3]);
    }

    #[test]
    fn unbound_index_variable_is_rejected() {
        let body = SpecExpr::index("A", vec![IndexExpr::var("i"), IndexExpr::var("missing")]);
        let specs = vec![OutputSpec {
            array: "C".to_string(),
            shape: Shape::new(vec![1, 1]),
            vars: vec!["i".to_string(), "j".to_string()],
            body,
        }];
        let env = SpecEnv {
            dims: HashMap::new(),
            arrays: HashMap::from([("A".to_string(), Shape::new(vec![1, 1]))]),
            ..SpecEnv::default()
        };
        assert!(matches!(
            unfold(&specs, &env, 0),
            Err(SpecError::UnboundVar(name)) if name == "missing"
        ));
    }

    #[test]
    fn out_of_bounds_index_is_rejected() {
        let body = SpecExpr::index("A", vec![IndexExpr::var("i")]);
        let specs = vec![OutputSpec {
            array: "C".to_string(),
            shape: Shape::new(vec![5]),
            vars: vec!["i".to_string()],
            body,
        }];
        let env = SpecEnv {
            dims: HashMap::new(),
            arrays: HashMap::from([("A".to_string(), Shape::new(vec![3]))]),
            ..SpecEnv::default()
        };
        assert!(matches!(
            unfold(&specs, &env, 0),
            Err(SpecError::IndexOutOfBounds { .. })
        ));
    }

    /// Sanity check for the transcendental variants added for the spec
    /// grammar's builtin functions (`exp`/`log`/`sqrt`/`abs`): the
    /// unfolded tree must land on the matching arena node.
    #[test]
    fn transcendental_ops_unfold_to_the_matching_arena_node() {
        use revolta_expr::symbolic_full::ExprNode;
        let body = SpecExpr::index("A", vec![IndexExpr::var("i")])
            .exp()
            .log()
            .sqrt()
            .abs();
        let specs = vec![OutputSpec {
            array: "C".to_string(),
            shape: Shape::new(vec![1]),
            vars: vec!["i".to_string()],
            body,
        }];
        let env = SpecEnv {
            dims: HashMap::new(),
            arrays: HashMap::from([("A".to_string(), Shape::new(vec![1]))]),
            ..SpecEnv::default()
        };
        let output = unfold(&specs, &env, 0).unwrap();
        let (_, elems) = &output.outputs[0];
        let (_, id) = elems[0];
        assert!(matches!(output.arena.node(id), ExprNode::Abs(_)));
    }

    /// `Reduce`'s memo: the row max in `out[i,k] = A[i,k] - max(j in 0..N, A[i,j])` is
    /// invariant in `k`, so every element of a row must share one row-max `ExprId`, and
    /// the two rows must not share one.
    #[test]
    fn where_unfolds_to_a_select_of_its_comparison() {
        use revolta_expr::symbolic_full::ExprNode;
        let source = "dim N; array a[N]; array c[N]; c[i] = where(a[i] >= 20, a[i], 0);";
        let output =
            crate::extract_expressions_from_spec(source, &HashMap::from([("N".into(), 1)]))
                .unwrap();
        let (_, id) = output.outputs[0].1[0];
        let ExprNode::Select(condition, _, _) = *output.arena.node(id) else {
            panic!("expected a select, found {:?}", output.arena.node(id));
        };
        assert!(matches!(output.arena.node(condition), ExprNode::Ge(..)));
    }

    #[test]
    fn max_reduction_is_memoized_across_output_elements_that_share_its_bindings() {
        use revolta_expr::symbolic_full::ExprNode;

        let body = SpecExpr::index("A", vec![IndexExpr::var("i"), IndexExpr::var("k")])
            - SpecExpr::max_reduce(
                "j",
                IndexExpr::var("N"),
                SpecExpr::index("A", vec![IndexExpr::var("i"), IndexExpr::var("j")]),
            );
        let specs = vec![OutputSpec {
            array: "out".to_string(),
            shape: Shape::new(vec![2, 3]),
            vars: vec!["i".to_string(), "k".to_string()],
            body,
        }];
        let env = SpecEnv {
            dims: HashMap::from([("N".to_string(), 3)]),
            arrays: HashMap::from([("A".to_string(), Shape::new(vec![2, 3]))]),
            ..SpecEnv::default()
        };
        let output = unfold(&specs, &env, 0).unwrap();
        let (_, elems) = &output.outputs[0];
        assert_eq!(elems.len(), 6);

        let row_max_id = |flat: u64| {
            let (_, id) = elems.iter().find(|&&(f, _)| f == flat).unwrap();
            match output.arena.node(*id) {
                ExprNode::Sub(_, max_id) => *max_id,
                other => panic!("expected a Sub node, got {:?}", other),
            }
        };
        let row0: Vec<_> = (0..3).map(row_max_id).collect();
        let row1: Vec<_> = (3..6).map(row_max_id).collect();
        assert!(
            row0.iter().all(|&id| id == row0[0]),
            "row 0's max should be the same ExprId for every column: {:?}",
            row0
        );
        assert!(
            row1.iter().all(|&id| id == row1[0]),
            "row 1's max should be the same ExprId for every column: {:?}",
            row1
        );
        assert_ne!(
            row0[0], row1[0],
            "the two rows' maxes must not collapse into one"
        );
    }

    /// `out[i] = sum(k in 0..i + 1, A[k])`: the memo keys on the range's variables, so each
    /// prefix is its own sum, `out[i]` reading `A[0..=i]`.
    #[test]
    fn a_range_over_an_enclosing_variable_unfolds_per_binding() {
        let body = SpecExpr::reduce(
            ReduceOp::Sum,
            "k",
            IndexExpr::int(0),
            IndexExpr::var("i") + IndexExpr::int(1),
            SpecExpr::index("A", vec![IndexExpr::var("k")]),
        );
        let specs = vec![OutputSpec {
            array: "out".to_string(),
            shape: Shape::new(vec![3]),
            vars: vec!["i".to_string()],
            body,
        }];
        let env = SpecEnv {
            arrays: HashMap::from([("A".to_string(), Shape::new(vec![3]))]),
            ..SpecEnv::default()
        };
        let output = unfold(&specs, &env, 0).unwrap();
        let (_, elems) = &output.outputs[0];
        let reads: Vec<usize> = elems
            .iter()
            .map(|&(_, id)| input_reads(&output.arena, id))
            .collect();
        assert_eq!(reads, [1, 2, 3]);
    }

    #[test]
    fn a_non_empty_range_below_zero_is_an_error() {
        let body = SpecExpr::reduce(
            ReduceOp::Sum,
            "k",
            IndexExpr::var("i") - IndexExpr::int(1),
            IndexExpr::int(1),
            SpecExpr::int(1),
        );
        let specs = vec![OutputSpec {
            array: "out".to_string(),
            shape: Shape::new(vec![1]),
            vars: vec!["i".to_string()],
            body,
        }];
        assert!(matches!(
            unfold(&specs, &SpecEnv::default(), 0),
            Err(SpecError::NegativeRangeStart { start: -1, .. })
        ));
    }

    /// The number of input-element reads under `id`, counting shared nodes once per use.
    fn input_reads(arena: &ExprArena, id: ExprId) -> usize {
        use revolta_expr::symbolic_full::ExprNode;
        match arena.node(id) {
            ExprNode::InputElement { .. } => 1,
            ExprNode::Add(a, b) => input_reads(arena, *a) + input_reads(arena, *b),
            _ => 0,
        }
    }
}
