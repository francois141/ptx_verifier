//! Key/value properties of events, and what a producer declares over them.
//!
//! Every event has the *intrinsic* properties [`EventGraph::property`] derives from the graph
//! (the `Key` constants below); a producer adds its own with
//! [`crate::GraphBuilder::annotate`]. It then declares, with [`crate::GraphBuilder::declare`],
//! the [`Declaration`]s of its ISA: ordering [`Rule`]s, events the checks leave [`Unchecked`],
//! and pairs its hardware performs [`InOrder`]. The graph only stores declarations;
//! `revolta_graph_check` enforces them and has no per-ISA knowledge of its own.

use std::borrow::Cow;

use crate::graph::EventGraph;
use crate::ids::EventId;
use crate::model::{
    AccessMode, EventKind, ExecContext, FenceKind, Footprint, OrderingKind, Proxy, Space,
};

/// A property name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(Cow<'static, str>);

impl Key {
    /// What the event is: `access`, `contribute`, `wait`, `resume`, `complete`, `issue`,
    /// `async_complete`, `commit`, `fence`, `init`, `inval`, `tmem_alloc`, `tmem_dealloc`,
    /// `tmem_relinquish` or `exit`.
    pub const KIND: Key = Key::of("kind");
    /// The instruction kind at the event's program point (the provenance's).
    pub const INSTRUCTION: Key = Key::of("instruction");
    /// An access's `read` or `write`.
    pub const MODE: Key = Key::of("mode");
    /// An access's `ordinary`, `atomic`, `reduction` or `mbarrier`.
    pub const ORDERING: Key = Key::of("ordering");
    /// An access's `generic`, `async` or `tensormap`.
    pub const PROXY: Key = Key::of("proxy");
    /// An access's `global`, `shared` or `tensor`.
    pub const SPACE: Key = Key::of("space");
    /// A byte access's first address, or a tensor-map acquire's map.
    pub const ADDRESS: Key = Key::of("address");
    /// A fence's `proxy.async`, `tcgen05.before_thread_sync`, `tcgen05.after_thread_sync`,
    /// `tensormap.release` or `tensormap.acquire`.
    pub const FENCE: Key = Key::of("fence");
    /// A `proxy.async` fence's `global`, `shared`, `tensor` or `all`.
    pub const FENCE_SPACE: Key = Key::of("fence_space");
    /// The kind name of the async operation an `Async` event or an issue belongs to.
    pub const ASYNC: Key = Key::of("async");
    /// The thread that performs a thread event, or that issued an async event's operation.
    pub const ISSUER: Key = Key::of("issuer");

    pub const INTRINSIC: [Key; 11] = [
        Key::KIND,
        Key::INSTRUCTION,
        Key::MODE,
        Key::ORDERING,
        Key::PROXY,
        Key::SPACE,
        Key::ADDRESS,
        Key::FENCE,
        Key::FENCE_SPACE,
        Key::ASYNC,
        Key::ISSUER,
    ];

    pub const fn of(name: &'static str) -> Key {
        Key(Cow::Borrowed(name))
    }

    pub fn owned(name: String) -> Key {
        Key(Cow::Owned(name))
    }

    pub fn name(&self) -> &str {
        &self.0
    }

    pub fn is_intrinsic(&self) -> bool {
        Key::INTRINSIC.contains(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Value {
    Text(Cow<'static, str>),
    Int(i64),
}

impl Value {
    pub const fn text(text: &'static str) -> Value {
        Value::Text(Cow::Borrowed(text))
    }
}

/// One condition on an event's properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Condition {
    Present(Key),
    Absent(Key),
    Equals(Key, Value),
}

/// A conjunction of conditions.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Pattern(pub Vec<Condition>);

impl Pattern {
    pub fn new() -> Pattern {
        Pattern(Vec::new())
    }

    pub fn with(mut self, key: Key, value: Value) -> Pattern {
        self.0.push(Condition::Equals(key, value));
        self
    }

    pub fn without(mut self, key: Key) -> Pattern {
        self.0.push(Condition::Absent(key));
        self
    }

    pub fn having(mut self, key: Key) -> Pattern {
        self.0.push(Condition::Present(key));
        self
    }
}

/// Which pairs of matching events a declaration relates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Events whose footprints ([`EventGraph::footprint`]) overlap in one space.
    Overlap,
    /// Events carrying `key` with one value.
    SameValue(Key),
}

/// Which thread a path step must run on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Anywhere,
    /// The thread the rule's first event acts for.
    OnFirst,
    /// The thread the rule's second event acts for.
    OnSecond,
}

/// A value a path step must share with one end of the pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Agreement {
    Free,
    WithFirst(Key),
    WithSecond(Key),
}

/// One event of a path: a thread event matching `pattern`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub pattern: Pattern,
    pub placement: Placement,
    pub agreement: Agreement,
}

impl Step {
    pub fn new(pattern: Pattern, placement: Placement) -> Step {
        Step {
            pattern,
            placement,
            agreement: Agreement::Free,
        }
    }

    pub fn agreeing(mut self, agreement: Agreement) -> Step {
        self.agreement = agreement;
        self
    }
}

/// A chain `first < s1 < ... < sn < second` of happens-before through one event per step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Path(pub Vec<Step>);

/// What a rule requires of a first event `a` and a second event `b` in scope, `a` earlier in
/// the trace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Requirement {
    /// `a` happens before `b`.
    Before,
    /// If `a` happens before `b`, one of the paths runs between them.
    Through(Vec<Path>),
    /// Every first event happens before some second event in scope: an existence obligation,
    /// checked on a completed trace only.
    FollowedBy,
}

/// An ordering obligation a producer declares over the events its properties select.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub name: String,
    pub first: Pattern,
    pub second: Pattern,
    pub scope: Scope,
    pub requirement: Requirement,
}

/// Events outside what the checks model: they are not checked, and a graph holding one
/// concludes unknown at best.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unchecked {
    pub name: String,
    pub events: Pattern,
}

/// Two events matching `events` in `scope` that the hardware performs in trace order, with no
/// synchronization the graph records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InOrder {
    pub name: String,
    pub events: Pattern,
    pub scope: Scope,
}

/// One fact a producer declares about its ISA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Declaration {
    Rule(Rule),
    Unchecked(Unchecked),
    InOrder(InOrder),
}

impl From<Rule> for Declaration {
    fn from(rule: Rule) -> Declaration {
        Declaration::Rule(rule)
    }
}

impl From<Unchecked> for Declaration {
    fn from(unchecked: Unchecked) -> Declaration {
        Declaration::Unchecked(unchecked)
    }
}

impl From<InOrder> for Declaration {
    fn from(in_order: InOrder) -> Declaration {
        Declaration::InOrder(in_order)
    }
}

/// Lanes of Tensor Memory: an allocation's columns span all of them.
pub const TMEM_LANES: u8 = 128;

impl EventGraph {
    /// The declarations of the producer, in declaration order.
    pub fn declarations(&self) -> &[Declaration] {
        &self.declarations
    }

    /// The declared rules, in declaration order.
    pub fn rules(&self) -> impl Iterator<Item = &Rule> {
        self.declarations.iter().filter_map(|d| match d {
            Declaration::Rule(r) => Some(r),
            _ => None,
        })
    }

    pub fn unchecked(&self) -> impl Iterator<Item = &Unchecked> {
        self.declarations.iter().filter_map(|d| match d {
            Declaration::Unchecked(u) => Some(u),
            _ => None,
        })
    }

    pub fn in_order(&self) -> impl Iterator<Item = &InOrder> {
        self.declarations.iter().filter_map(|d| match d {
            Declaration::InOrder(o) => Some(o),
            _ => None,
        })
    }

    /// The memory an event covers: an access's footprint, or every lane of the columns a
    /// Tensor Memory allocation or deallocation covers.
    pub fn footprint(&self, event: EventId) -> Option<(Space, Footprint)> {
        match self.events[event].kind {
            EventKind::Access(a) => {
                let access = &self.accesses[a];
                Some((access.space, access.footprint))
            }
            EventKind::TmemAlloc {
                start_col,
                num_cols,
            }
            | EventKind::TmemDealloc {
                start_col,
                num_cols,
            } => Some((
                Space::Tensor,
                Footprint::Tensor {
                    lane: 0,
                    lanes: TMEM_LANES,
                    col: start_col,
                    cols: num_cols,
                },
            )),
            _ => None,
        }
    }

    /// Whether two events' footprints overlap in one space.
    pub fn overlaps(&self, a: EventId, b: EventId) -> bool {
        match (self.footprint(a), self.footprint(b)) {
            (Some((sa, fa)), Some((sb, fb))) => sa == sb && fa.overlaps(&fb),
            _ => false,
        }
    }

    /// `event`'s properties the producer annotated, in annotation order.
    pub fn annotations(&self, event: EventId) -> &[(Key, Value)] {
        self.annotations.get(&event).map_or(&[], Vec::as_slice)
    }

    /// `event`'s value of `key`: intrinsic, else annotated.
    pub fn property(&self, event: EventId, key: &Key) -> Option<Value> {
        if key.is_intrinsic() {
            return self.intrinsic(event, key);
        }
        self.annotations(event)
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }

    pub fn matches(&self, event: EventId, pattern: &Pattern) -> bool {
        pattern.0.iter().all(|condition| match condition {
            Condition::Present(key) => self.property(event, key).is_some(),
            Condition::Absent(key) => self.property(event, key).is_none(),
            Condition::Equals(key, value) => self.property(event, key).as_ref() == Some(value),
        })
    }

    fn intrinsic(&self, event: EventId, key: &Key) -> Option<Value> {
        let ev = &self.events[event];
        let access = match ev.kind {
            EventKind::Access(a) => Some(&self.accesses[a]),
            _ => None,
        };
        let text = |t: &'static str| Some(Value::text(t));
        match key.name() {
            "kind" => text(kind_name(ev.kind)),
            "instruction" => {
                let pc = ev.pc?;
                let info = self.provenance.instructions.get(pc.0 as usize)?;
                text(info.kind)
            }
            "mode" => text(match access?.mode {
                AccessMode::Read => "read",
                AccessMode::Write => "write",
            }),
            "ordering" => text(match access?.ordering {
                OrderingKind::Ordinary => "ordinary",
                OrderingKind::Atomic => "atomic",
                OrderingKind::Reduction(_) => "reduction",
                OrderingKind::Mbarrier => "mbarrier",
            }),
            "proxy" => text(match access?.proxy {
                Proxy::Generic => "generic",
                Proxy::Async => "async",
                Proxy::TensorMap => "tensormap",
            }),
            "space" => text(space_name(access?.space)),
            "address" => match (access, ev.kind) {
                (Some(a), _) => match a.footprint {
                    Footprint::Bytes { addr, .. } => Some(Value::Int(addr as i64)),
                    Footprint::Tensor { .. } => None,
                },
                (None, EventKind::Fence(FenceKind::TensormapAcquire { addr })) => {
                    Some(Value::Int(addr as i64))
                }
                (None, _) => None,
            },
            "fence" => match ev.kind {
                EventKind::Fence(kind) => text(match kind {
                    FenceKind::ProxyAsync { .. } => "proxy.async",
                    FenceKind::Tcgen05BeforeThreadSync => "tcgen05.before_thread_sync",
                    FenceKind::Tcgen05AfterThreadSync => "tcgen05.after_thread_sync",
                    FenceKind::TensormapRelease => "tensormap.release",
                    FenceKind::TensormapAcquire { .. } => "tensormap.acquire",
                }),
                _ => None,
            },
            "fence_space" => match ev.kind {
                EventKind::Fence(FenceKind::ProxyAsync { space }) => {
                    text(space.map_or("all", space_name))
                }
                _ => None,
            },
            "async" => {
                let op = match (ev.ctx, ev.kind) {
                    (ExecContext::Async(op), _) | (_, EventKind::AsyncIssue(op)) => op,
                    _ => return None,
                };
                text(self.async_ops[op].kind.name())
            }
            "issuer" => {
                let thread = match ev.ctx {
                    ExecContext::Thread(t) => t,
                    ExecContext::Async(op) => self.async_ops[op].issuer,
                    ExecContext::Generation(_) => return None,
                };
                Some(Value::Int(i64::from(thread.0)))
            }
            _ => None,
        }
    }
}

fn space_name(space: Space) -> &'static str {
    match space {
        Space::Global => "global",
        Space::Shared => "shared",
        Space::Tensor => "tensor",
    }
}

fn kind_name(kind: EventKind) -> &'static str {
    match kind {
        EventKind::Access(_) => "access",
        EventKind::Contribute(_) => "contribute",
        EventKind::WaitStart { .. } => "wait",
        EventKind::Resume(_) => "resume",
        EventKind::GenerationComplete(_) => "complete",
        EventKind::AsyncIssue(_) => "issue",
        EventKind::AsyncComplete(_) => "async_complete",
        EventKind::GroupCommit(_) => "commit",
        EventKind::Fence(_) => "fence",
        EventKind::ObjectInit(_) => "init",
        EventKind::ObjectInval(_) => "inval",
        EventKind::TmemAlloc { .. } => "tmem_alloc",
        EventKind::TmemDealloc { .. } => "tmem_dealloc",
        EventKind::TmemRelinquish => "tmem_relinquish",
        EventKind::Exit => "exit",
    }
}
