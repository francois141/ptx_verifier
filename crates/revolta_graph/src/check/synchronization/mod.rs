//! The synchronization stage: which generation each synchronization operation belongs to,
//! proved for every execution, and the happens-before order that map induces. Three phases:
//!
//! 1. [`separation`]: Weft's generation separation over the candidate map's execution order.
//! 2. extraction ([`order`]): the execution and memory orders of the separated objects'
//!    generations.
//! 3. [`prefix`]: no proper prefix of a generation's updates completes it (one minimum cut per
//!    candidate, [`flow`]), over the extracted execution order.
//!
//! The counter model the phases share is [`counter`]. Membership is a question of execution,
//! where every contribution precedes its generation's completion; visibility is one of memory,
//! where only joins do: `mbarrier.init` and the blocking waits are the synchronization, and
//! relaxed updates (`expect_tx`, `complete_tx`) only count.

pub(crate) mod counter;
pub(crate) mod flow;
pub(crate) mod order;
pub(crate) mod prefix;
pub(crate) mod separation;
