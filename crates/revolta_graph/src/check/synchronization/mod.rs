//! The synchronization stage: which generation each synchronization operation belongs to,
//! proved for every execution, and the happens-before order that map induces.
//!
//! 1. [`separation`]: Weft's generation separation over the candidate map's execution order.
//! 2. extraction ([`order`]): the execution and memory orders of the separated objects'
//!    generations.
//!
//! That a generation completes only once all its updates are applied is the producer's `PREFIX`
//! checks ([`crate::check::custom::prefix`]), over the extracted execution order. Membership is
//! a question of execution, where every contribution precedes its generation's completion;
//! visibility is one of memory, where only joins do.

pub(crate) mod counter;
pub(crate) mod order;
pub(crate) mod separation;
