//! Custom checks and their check keys (the paper's check-key API, §3.2 and §4.3).
//!
//! A producer registers a builtin check over a scope with [`crate::GraphBuilder::add_check`],
//! receives the [`Label`]s bound to the check's roles, and binds the events it records to them
//! with [`crate::GraphBuilder::label`]. The graph only stores checks and labels; `crate::check`
//! holds one algorithm per builtin and no knowledge of the ISA that labeled the events.
//!
//! | Builtin     | Keys                    | Requirement over the labeled events in scope          |
//! |-------------|-------------------------|-------------------------------------------------------|
//! | [`Ordered`] | `member`                | every two members are ordered, either way              |
//! | [`Before`]  | `first`, `second`       | every `first` precedes every `second`                  |
//! | [`Between`] | `start`, `effect`, `end`| one `start`, before every `effect`, before one `end`   |
//! | [`Through`] | `first`, `via..`, `second` | an ordered `first`, `second` has a path through `via` |
//! | [`Prefix`]  | `update` (with a delta) | no incomplete prefix of a generation zeroes its counter |

use crate::ids::{CheckId, EventId, GenerationId, SyncObjectId};

/// A check key: one role of one registered check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Label {
    check: CheckId,
    role: Role,
}

impl Label {
    pub fn check(self) -> CheckId {
        self.check
    }
}

/// The key of a [`Prefix`] check: an update is labeled with its counter delta
/// ([`crate::GraphBuilder::label_update`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UpdateLabel(CheckId);

impl UpdateLabel {
    pub fn check(self) -> CheckId {
        self.0
    }
}

/// A role's index among its check's roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Role(u8);

/// Which labeled events of a check relate to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Events whose footprints ([`crate::EventGraph::footprint`]) share a location. A fence
    /// relates to every event, unless it names bytes ([`crate::EventGraph::fenced_bytes`]).
    Address,
    /// One allocation of Tensor Memory columns `[col, col + cols)`.
    Allocation { col: u16, cols: u16 },
    /// One synchronization object.
    Barrier(SyncObjectId),
    /// Each generation of one synchronization object, separately.
    Generation(SyncObjectId),
    /// The whole analyzed block.
    Cta,
}

impl Scope {
    /// Whether the scope is one resource, every labeled event relating to every other.
    pub fn is_resource(self) -> bool {
        !matches!(self, Scope::Address | Scope::Generation(_))
    }
}

/// Which thread a [`Through`] via event must run on. The paper's check is `Anywhere`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Anywhere,
    /// The thread the first event acts for.
    OnFirst,
    /// The thread the second event acts for.
    OnSecond,
    /// Either of them.
    OnEither,
}

/// Whether a [`Between`] lifetime must end on a completed trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The paper's check: the end is constrained only if present.
    Optional,
    /// The resource must be released: a completed trace without an end is a violation.
    Required,
}

/// A counter delta `(Δr, Δt)` of a [`Prefix`] update: arrivals and transaction bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delta {
    pub arrivals: i64,
    pub bytes: i64,
}

/// One labeled update of a [`Prefix`] check: `event` moves `generation`'s counter by `delta`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Update {
    pub event: EventId,
    pub generation: GenerationId,
    pub delta: Delta,
}

/// A registered check's builtin, with its parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Builtin {
    Ordered,
    Before,
    Between { end: End },
    Through { via: Vec<Placement> },
    Prefix { arrivals: u64 },
}

impl Builtin {
    pub fn name(&self) -> &'static str {
        match self {
            Builtin::Ordered => "ORDERED",
            Builtin::Before => "BEFORE",
            Builtin::Between { .. } => "BETWEEN",
            Builtin::Through { .. } => "THROUGH",
            Builtin::Prefix { .. } => "PREFIX",
        }
    }

    fn roles(&self) -> usize {
        match self {
            Builtin::Ordered => 1,
            Builtin::Before => 2,
            Builtin::Between { .. } => 3,
            Builtin::Through { via } => 2 + via.len(),
            Builtin::Prefix { .. } => 0,
        }
    }
}

/// A check a producer registered, and the events it labeled with the check's keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomCheck {
    pub name: String,
    pub builtin: Builtin,
    pub scope: Scope,
    /// Per role, its events in trace order.
    labeled: Vec<Vec<EventId>>,
    updates: Vec<Update>,
}

impl CustomCheck {
    pub(crate) fn new(name: String, builtin: Builtin, scope: Scope) -> CustomCheck {
        let scoped = match (&builtin, scope) {
            (Builtin::Prefix { .. }, scope) => matches!(scope, Scope::Generation(_)),
            (Builtin::Between { .. }, scope) => scope.is_resource(),
            (_, scope) => !matches!(scope, Scope::Generation(_)),
        };
        assert!(scoped, "{} has no meaning over {scope:?}", builtin.name());
        let labeled = vec![Vec::new(); builtin.roles()];
        CustomCheck {
            name,
            builtin,
            scope,
            labeled,
            updates: Vec::new(),
        }
    }

    /// The events labeled `label`, in trace order.
    pub fn events(&self, label: Label) -> &[EventId] {
        &self.labeled[usize::from(label.role.0)]
    }

    /// The updates labeled with the check's [`UpdateLabel`], in labeling order.
    pub fn updates(&self) -> &[Update] {
        &self.updates
    }

    pub(crate) fn label(&mut self, event: EventId, label: Label) {
        let events = &mut self.labeled[usize::from(label.role.0)];
        if let Err(at) = events.binary_search(&event) {
            events.insert(at, event);
        }
    }

    pub(crate) fn update(&mut self, update: Update) {
        self.updates.push(update);
    }
}

/// A builtin check as a producer names it in [`crate::GraphBuilder::add_check`]: the keys it
/// gets back are the builtin's own.
pub trait Check {
    type Keys;

    #[doc(hidden)]
    fn register(self, check: CheckId) -> (Builtin, Self::Keys);
}

/// `ORDERED(k)`: every two distinct events labeled `member` in scope are ordered.
#[derive(Debug, Clone, Copy)]
pub struct Ordered;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrderedKeys {
    pub member: Label,
}

/// `BEFORE(k1, k2)`: every event labeled `first` precedes every event labeled `second` in scope.
#[derive(Debug, Clone, Copy)]
pub struct Before;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BeforeKeys {
    pub first: Label,
    pub second: Label,
}

/// `BETWEEN(k_start, k_eff, k_end)`: a resource lifetime. At most one `start` and one `end`;
/// the start precedes every `effect` and the end, and every effect precedes the end.
#[derive(Debug, Clone, Copy)]
pub struct Between {
    pub end: End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BetweenKeys {
    pub start: Label,
    pub effect: Label,
    pub end: Label,
}

/// `THROUGH(k1, k_via, k2)`: whenever a `first` event precedes a `second` event in scope, a
/// path runs from the one to the other through one event of each `via` key, in order.
#[derive(Debug, Clone)]
pub struct Through {
    /// One entry per via key: where its event must run.
    pub via: Vec<Placement>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThroughKeys {
    pub first: Label,
    pub via: Vec<Label>,
    pub second: Label,
}

/// `PREFIX(Δr, Δt)`: each generation of a barrier starts at `(arrivals, 0)` and completes at
/// `(0, 0)`; no incomplete prefix of its labeled updates may reach it.
#[derive(Debug, Clone, Copy)]
pub struct Prefix {
    pub arrivals: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrefixKeys {
    pub update: UpdateLabel,
}

fn key(check: CheckId, role: usize) -> Label {
    let role = Role(u8::try_from(role).expect("a check has few roles"));
    Label { check, role }
}

impl OrderedKeys {
    pub(crate) fn of(check: CheckId) -> OrderedKeys {
        OrderedKeys {
            member: key(check, 0),
        }
    }
}

impl BeforeKeys {
    pub(crate) fn of(check: CheckId) -> BeforeKeys {
        BeforeKeys {
            first: key(check, 0),
            second: key(check, 1),
        }
    }
}

impl BetweenKeys {
    pub(crate) fn of(check: CheckId) -> BetweenKeys {
        BetweenKeys {
            start: key(check, 0),
            effect: key(check, 1),
            end: key(check, 2),
        }
    }
}

impl ThroughKeys {
    pub(crate) fn of(check: CheckId, steps: usize) -> ThroughKeys {
        ThroughKeys {
            first: key(check, 0),
            second: key(check, 1),
            via: (0..steps).map(|step| key(check, 2 + step)).collect(),
        }
    }
}

impl Check for Ordered {
    type Keys = OrderedKeys;

    fn register(self, check: CheckId) -> (Builtin, OrderedKeys) {
        (Builtin::Ordered, OrderedKeys::of(check))
    }
}

impl Check for Before {
    type Keys = BeforeKeys;

    fn register(self, check: CheckId) -> (Builtin, BeforeKeys) {
        (Builtin::Before, BeforeKeys::of(check))
    }
}

impl Check for Between {
    type Keys = BetweenKeys;

    fn register(self, check: CheckId) -> (Builtin, BetweenKeys) {
        (Builtin::Between { end: self.end }, BetweenKeys::of(check))
    }
}

impl Check for Through {
    type Keys = ThroughKeys;

    fn register(self, check: CheckId) -> (Builtin, ThroughKeys) {
        let keys = ThroughKeys::of(check, self.via.len());
        (Builtin::Through { via: self.via }, keys)
    }
}

impl Check for Prefix {
    type Keys = PrefixKeys;

    fn register(self, check: CheckId) -> (Builtin, PrefixKeys) {
        let arrivals = self.arrivals;
        let update = UpdateLabel(check);
        (Builtin::Prefix { arrivals }, PrefixKeys { update })
    }
}
