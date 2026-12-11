//! The arithmetic idioms of compiled kernels, read as the real operations they compute, shared
//! by every frontend: a symbolic value is a real with no bits, a concrete integer is a bit
//! pattern until an instruction reads it at a type, and floats are exact reals, so each idiom
//! is a fact about IEEE 754 or a compiler's lowering, never about one instruction set. Two
//! stages, each knowing only what it can: [`reading`] during execution, over the full arena,
//! called by a frontend with typed operands; [`lowering`] while the full language is lowered,
//! on node kind, [`crate::symbolic_full::Type`] and constants. The rewrites over the simplified
//! graph are [`crate::symbolic_simplified::rewrite`].

pub mod lowering;
pub mod reading;
