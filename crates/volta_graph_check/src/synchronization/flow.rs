//! Maximum flow by Dinic's algorithm, and the minimum-weight ideal of a partial order as one
//! minimum cut (Picard 1976), ported from SentryWard's `MinimumWeightIdealSolver`.

use std::collections::VecDeque;

/// A capacity no finite cut reaches.
const INFINITE: i128 = i128::MAX / 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Node(usize);

#[derive(Debug, Clone, Copy)]
struct Edge {
    to: Node,
    capacity: i128,
}

/// A flow network; edge `2i + 1` is the residual of edge `2i`.
#[derive(Debug)]
struct Network {
    edges: Vec<Edge>,
    out: Vec<Vec<usize>>,
}

impl Network {
    fn new(nodes: usize) -> Network {
        Network {
            edges: Vec::new(),
            out: vec![Vec::new(); nodes],
        }
    }

    fn add(&mut self, from: Node, to: Node, capacity: i128) {
        self.out[from.0].push(self.edges.len());
        self.edges.push(Edge { to, capacity });
        self.out[to.0].push(self.edges.len());
        self.edges.push(Edge {
            to: from,
            capacity: 0,
        });
    }

    /// Saturates the network from `source` to `sink`.
    fn max_flow(&mut self, source: Node, sink: Node) {
        while let Some(level) = self.levels(source, sink) {
            let mut next = vec![0usize; self.out.len()];
            while self.augment(source, sink, INFINITE, &level, &mut next) > 0 {}
        }
    }

    /// BFS levels of the residual graph, if `sink` is reachable.
    fn levels(&self, source: Node, sink: Node) -> Option<Vec<Option<u32>>> {
        let mut level = vec![None; self.out.len()];
        level[source.0] = Some(0);
        let mut queue = VecDeque::from([source]);
        while let Some(u) = queue.pop_front() {
            let depth = level[u.0].expect("queued nodes have a level");
            for &e in &self.out[u.0] {
                let Edge { to, capacity } = self.edges[e];
                if capacity > 0 && level[to.0].is_none() {
                    level[to.0] = Some(depth + 1);
                    queue.push_back(to);
                }
            }
        }
        level[sink.0].map(|_| level)
    }

    fn augment(
        &mut self,
        u: Node,
        sink: Node,
        limit: i128,
        level: &[Option<u32>],
        next: &mut [usize],
    ) -> i128 {
        if u == sink {
            return limit;
        }
        while next[u.0] < self.out[u.0].len() {
            let e = self.out[u.0][next[u.0]];
            let Edge { to, capacity } = self.edges[e];
            let deeper = matches!((level[u.0], level[to.0]), (Some(a), Some(b)) if b == a + 1);
            if capacity > 0 && deeper {
                let pushed = self.augment(to, sink, limit.min(capacity), level, next);
                if pushed > 0 {
                    self.edges[e].capacity -= pushed;
                    self.edges[e ^ 1].capacity += pushed;
                    return pushed;
                }
            }
            next[u.0] += 1;
        }
        0
    }

    /// The nodes the residual graph reaches from `source`.
    fn reachable(&self, source: Node) -> Vec<bool> {
        let mut seen = vec![false; self.out.len()];
        seen[source.0] = true;
        let mut stack = vec![source];
        while let Some(u) = stack.pop() {
            for &e in &self.out[u.0] {
                let Edge { to, capacity } = self.edges[e];
                if capacity > 0 && !seen[to.0] {
                    seen[to.0] = true;
                    stack.push(to);
                }
            }
        }
        seen
    }
}

/// A finite partial order on `0..n` with integer weights: `below[v]` lists every `u < v`.
#[derive(Debug, Clone)]
pub struct WeightedOrder {
    pub weights: Vec<i128>,
    pub below: Vec<Vec<usize>>,
}

/// A downward-closed subset and its weight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ideal {
    pub members: Vec<usize>,
    pub weight: i128,
}

impl WeightedOrder {
    /// The ideal of minimum weight that excludes `excluded` (and so everything above it).
    ///
    /// Source edges carry negative weights and sink edges positive ones; an infinite edge
    /// from each element to each element below keeps the source side downward closed, so a
    /// minimum cut's source side is a minimum-weight ideal.
    pub fn minimum_ideal(&self, excluded: Option<usize>) -> Ideal {
        let n = self.weights.len();
        let (source, sink) = (Node(n), Node(n + 1));
        let mut network = Network::new(n + 2);
        for (v, &w) in self.weights.iter().enumerate() {
            if w < 0 {
                network.add(source, Node(v), -w);
            } else if w > 0 {
                network.add(Node(v), sink, w);
            }
            for &u in &self.below[v] {
                network.add(Node(v), Node(u), INFINITE);
            }
        }
        if let Some(x) = excluded {
            network.add(Node(x), sink, INFINITE);
        }
        network.max_flow(source, sink);
        let side = network.reachable(source);
        let members: Vec<usize> = (0..n).filter(|&v| side[v]).collect();
        let weight = members.iter().map(|&v| self.weights[v]).sum();
        Ideal { members, weight }
    }
}
