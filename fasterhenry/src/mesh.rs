//! Ports and the mesh (loop) basis of the filament circuit.
//!
//! After discretization the conductors are an electrical network: every
//! filament is a *branch* joining the two nodes of its segment, so the
//! `nw × nh` filaments of one segment are branches in parallel. Kamon, Tsuk &
//! White (IEEE T-MTT 1994, §II.B) solve that network by *mesh analysis*: the
//! unknowns are currents circulating in a set of independent closed loops
//! (meshes), which satisfy Kirchhoff's current law by construction, and the
//! equations are Kirchhoff's voltage law around each loop.
//!
//! This module builds the loop basis, as the sparse signed incidence matrix
//! `M` (loops × branches) of [`MeshMatrix`]. The impedance assembly and the
//! solve live in [`mod@crate::solve`].
//!
//! # Conventions
//!
//! * Branch `k` is oriented like its segment, from [`SegmentDef::a`] to
//!   [`SegmentDef::b`]. Its current `I_k` is positive in that direction and
//!   its voltage is `v_k = φ(a) − φ(b)`, so that `v = Z_b · I` with
//!   `Z_b = R + jωL`.
//! * `M[i][k]` is `+1` if loop `i` traverses branch `k` forwards, `−1` if
//!   backwards, `0` if not at all. Branch currents follow from loop currents
//!   by `I_b = Mᵀ · I_m`.
//! * A [`Port`] is closed externally by a source: the port current `I_p`
//!   enters the conductor at [`Port::positive`], leaves it at
//!   [`Port::negative`], and the port voltage is
//!   `V_p = φ(positive) − φ(negative)`. The port's loop runs through the
//!   conductor from `positive` to `negative` and back through the source, so
//!   its loop current *is* the port current.
//! * Nodes joined by a [`Geometry::add_tie`] are one electrical node: the
//!   loops below pass through the tie as through a branch of zero
//!   impedance, so conductors that meet only through a tie are connected.
//!
//! # The loop basis
//!
//! Three families of loops, which together are a basis of the cycle space of
//! the network closed by its port sources:
//!
//! 1. **Bundle loops** — within every segment, filament `k ≥ 1` forwards and
//!    filament `0` backwards: `nw·nh − 1` two-branch loops per segment. These
//!    carry the redistribution of current over a cross-section (skin and
//!    proximity effect).
//! 2. **Conductor loops** — a breadth-first spanning forest of the segment
//!    graph is grown; every segment left out of it closes one loop through
//!    the forest, realised on filament `0` of each segment involved. A
//!    geometry without closed rings has none. A segment whose two ends are
//!    the same electrical node — both on one node, or on two tied nodes — is
//!    a closed ring by itself and closes one through nothing.
//! 3. **Port loops** — for every port, the forest path from its positive to
//!    its negative node, again on filament `0` of each segment.
//!
//! Families 1 and 2 are the *internal* loops (no source in them); they come
//! first in the row order, then the port loops in port order. The
//! construction is deterministic: it depends only on the order of nodes,
//! segments, ties and ports.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::geometry::{Geometry, NodeId, SegmentDef};

/// A terminal pair at which the impedance is extracted.
///
/// See the [module documentation](self) for the sign convention: current
/// enters at [`positive`](Self::positive), and the voltage is that of
/// `positive` relative to [`negative`](Self::negative). Swapping the two
/// nodes flips the sign of the port's off-diagonal impedances and leaves its
/// self-impedance unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Port {
    /// Node at which the port current enters the conductor.
    pub positive: NodeId,
    /// Node at which the port current leaves the conductor.
    pub negative: NodeId,
    /// Optional label, carried through to the results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl Port {
    /// An unnamed port from `positive` to `negative`.
    pub const fn new(positive: NodeId, negative: NodeId) -> Self {
        Self {
            positive,
            negative,
            name: None,
        }
    }

    /// Returns the port with a label.
    #[must_use]
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
}

/// Why a set of ports cannot be attached to a geometry.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum MeshError {
    /// No port was given, so there is no impedance to extract.
    #[error("at least one port is required")]
    NoPorts,
    /// A port refers to a node the geometry does not have.
    #[error("port {port} refers to node {node}, but the geometry has {node_count} nodes")]
    UnknownPortNode {
        /// Index of the offending port.
        port: usize,
        /// The node index it refers to.
        node: usize,
        /// Number of nodes in the geometry.
        node_count: usize,
    },
    /// Both terminals of a port are the same electrical node: the same node,
    /// or two a tie joins.
    #[error("port {port} has the same node ({node}) as both terminals")]
    DegeneratePort {
        /// Index of the offending port.
        port: usize,
        /// The repeated node index.
        node: usize,
    },
    /// The two terminals of a port are not joined by conductor, so no current
    /// can flow between them and the port has no impedance.
    #[error(
        "port {port}: nodes {positive} and {negative} are not connected by any chain of segments"
    )]
    PortNotConnected {
        /// Index of the offending port.
        port: usize,
        /// The port's positive node index.
        positive: usize,
        /// The port's negative node index.
        negative: usize,
    },
    /// The per-segment filament counts do not match the geometry.
    #[error("got filament counts for {got} segments, but the geometry has {expected}")]
    SegmentCountMismatch {
        /// Number of segments in the geometry.
        expected: usize,
        /// Number of filament counts supplied.
        got: usize,
    },
    /// A segment was given no filaments.
    #[error("segment {segment} has no filaments")]
    EmptySegment {
        /// Index of the offending segment.
        segment: usize,
    },
}

/// The sparse signed loop–branch incidence matrix `M`; see the
/// [module documentation](self).
#[derive(Clone, Debug, PartialEq)]
pub struct MeshMatrix {
    rows: Vec<Vec<(usize, f64)>>,
    branch_count: usize,
    internal_count: usize,
}

impl MeshMatrix {
    /// Builds the loop basis of `geometry`, whose segment `s` contributes
    /// `filaments_per_segment[s]` parallel branches, closed by `ports`.
    ///
    /// Branches are numbered segment by segment, in the order
    /// [`discretize`](crate::discretize) produces the filaments.
    ///
    /// # Errors
    ///
    /// A [`MeshError`] if the ports or the filament counts do not fit the
    /// geometry.
    pub fn build(
        geometry: &Geometry,
        filaments_per_segment: &[usize],
        ports: &[Port],
    ) -> Result<Self, MeshError> {
        Self::build_with_components(geometry, filaments_per_segment, ports).map(|(mesh, _)| mesh)
    }

    /// Also returns the forest's component label for each non-isolated node,
    /// by node index: two nodes share a label when conductor joins them,
    /// through segments, ties, or both.
    pub(crate) fn build_with_components(
        geometry: &Geometry,
        filaments_per_segment: &[usize],
        ports: &[Port],
    ) -> Result<(Self, Vec<Option<usize>>), MeshError> {
        let defs = geometry.segment_defs();
        if filaments_per_segment.len() != defs.len() {
            return Err(MeshError::SegmentCountMismatch {
                expected: defs.len(),
                got: filaments_per_segment.len(),
            });
        }
        if let Some(segment) = filaments_per_segment.iter().position(|&n| n == 0) {
            return Err(MeshError::EmptySegment { segment });
        }
        if ports.is_empty() {
            return Err(MeshError::NoPorts);
        }

        // First branch of every segment: the one conductor and port loops use.
        let first_branch: Vec<usize> = filaments_per_segment
            .iter()
            .scan(0, |next, &n| {
                let first = *next;
                *next += n;
                Some(first)
            })
            .collect();
        let branch_count = filaments_per_segment.iter().sum();

        let mut rows = Vec::new();
        for (&first, &n) in first_branch.iter().zip(filaments_per_segment) {
            rows.extend((1..n).map(|k| vec![(first + k, 1.0), (first, -1.0)]));
        }

        // The forest grows over electrical nodes: a tied node is the vertex
        // of the node it is tied to, so a path may step through a tie.
        let electrical = geometry.electrical_nodes();
        let forest = Forest::grow(&electrical, defs);
        for (s, def) in defs.iter().enumerate() {
            if !forest.in_tree[s] {
                // Forwards along the segment, then home through the forest.
                let mut row = vec![(s, 1.0)];
                row.extend(forest.path(electrical[def.b.0], electrical[def.a.0]));
                rows.push(row);
            }
        }
        let internal_count = rows.len();

        let node_count = geometry.nodes().len();
        for (port, p) in ports.iter().enumerate() {
            if let Some(&node) = [p.positive.0, p.negative.0]
                .iter()
                .find(|&&n| n >= node_count)
            {
                return Err(MeshError::UnknownPortNode {
                    port,
                    node,
                    node_count,
                });
            }
            let (positive, negative) = (electrical[p.positive.0], electrical[p.negative.0]);
            if positive == negative {
                return Err(MeshError::DegeneratePort {
                    port,
                    node: p.positive.0,
                });
            }
            match (forest.component[positive], forest.component[negative]) {
                (Some(a), Some(b)) if a == b => rows.push(forest.path(positive, negative)),
                _ => {
                    return Err(MeshError::PortNotConnected {
                        port,
                        positive: p.positive.0,
                        negative: p.negative.0,
                    })
                }
            }
        }

        // The forest works in segment indices; the loops live on branches.
        for row in &mut rows[internal_count - forest.link_count()..] {
            for entry in row {
                entry.0 = first_branch[entry.0];
            }
        }
        let node_component = (0..node_count)
            .map(|node| forest.component[electrical[node]])
            .collect();
        Ok((
            Self {
                rows,
                branch_count,
                internal_count,
            },
            node_component,
        ))
    }

    /// Total number of loops: internal loops plus one per port.
    pub fn loop_count(&self) -> usize {
        self.rows.len()
    }

    /// Number of internal (source-free) loops; they are rows
    /// `0..internal_count()`.
    pub fn internal_count(&self) -> usize {
        self.internal_count
    }

    /// Number of port loops; port `p` is row `internal_count() + p`.
    pub fn port_count(&self) -> usize {
        self.rows.len() - self.internal_count
    }

    /// Number of branches (columns).
    pub fn branch_count(&self) -> usize {
        self.branch_count
    }

    /// The non-zero entries `(branch, ±1)` of loop `index`, in the order the
    /// loop traverses them.
    ///
    /// # Panics
    ///
    /// If `index >= loop_count()`.
    pub fn row(&self, index: usize) -> &[(usize, f64)] {
        &self.rows[index]
    }

    /// A basis from explicit rows, for tests of consumers that need a
    /// partition [`build`](Self::build) rejects: no ports, or no loops.
    #[cfg(test)]
    pub(crate) fn from_rows(
        rows: Vec<Vec<(usize, f64)>>,
        branch_count: usize,
        internal_count: usize,
    ) -> Self {
        Self {
            rows,
            branch_count,
            internal_count,
        }
    }
}

/// Breadth-first spanning forest of the segment graph over electrical nodes.
struct Forest {
    /// For every non-root node reached: its parent, the tree segment joining
    /// them, and whether that segment is oriented parent → node.
    parent: Vec<Option<(usize, usize, bool)>>,
    depth: Vec<usize>,
    /// Connected component of every non-isolated node.
    component: Vec<Option<usize>>,
    in_tree: Vec<bool>,
}

impl Forest {
    /// Grows the forest of the graph whose vertices are the electrical nodes
    /// of a geometry — `electrical[node]` is the vertex each node is — and
    /// whose edges are its `defs`.
    fn grow(electrical: &[usize], defs: &[SegmentDef]) -> Self {
        let node_count = electrical.len();
        let mut adjacency = vec![Vec::new(); node_count];
        for (s, def) in defs.iter().enumerate() {
            let (a, b) = (electrical[def.a.0], electrical[def.b.0]);
            adjacency[a].push((b, s, true));
            adjacency[b].push((a, s, false));
        }
        let mut forest = Self {
            parent: vec![None; node_count],
            depth: vec![0; node_count],
            component: vec![None; node_count],
            in_tree: vec![false; defs.len()],
        };
        let mut components = 0;
        for root in 0..node_count {
            if forest.component[root].is_some() || adjacency[root].is_empty() {
                continue;
            }
            forest.component[root] = Some(components);
            let mut queue = VecDeque::from([root]);
            while let Some(node) = queue.pop_front() {
                for &(next, segment, forwards) in &adjacency[node] {
                    if forest.component[next].is_none() {
                        forest.component[next] = Some(components);
                        forest.parent[next] = Some((node, segment, forwards));
                        forest.depth[next] = forest.depth[node] + 1;
                        forest.in_tree[segment] = true;
                        queue.push_back(next);
                    }
                }
            }
            components += 1;
        }
        forest
    }

    fn link_count(&self) -> usize {
        self.in_tree.iter().filter(|&&t| !t).count()
    }

    /// The signed tree segments traversed from `from` to `to`, which must be
    /// in the same component.
    fn path(&self, from: usize, to: usize) -> Vec<(usize, f64)> {
        let (mut up, mut down) = (Vec::new(), Vec::new());
        let (mut x, mut y) = (from, to);
        while x != y {
            // Climb from whichever end is deeper (from `from` on a tie).
            if self.depth[x] >= self.depth[y] {
                let (parent, segment, forwards) = self.parent[x].expect("same component");
                // Moving child → parent runs against a parent → child segment.
                up.push((segment, if forwards { -1.0 } else { 1.0 }));
                x = parent;
            } else {
                let (parent, segment, forwards) = self.parent[y].expect("same component");
                down.push((segment, if forwards { 1.0 } else { -1.0 }));
                y = parent;
            }
        }
        up.extend(down.into_iter().rev());
        up
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Node;
    use nalgebra::DMatrix;

    const COPPER: f64 = 5.8e7;

    /// Nodes at `points`, joined by `segments` given as node-index pairs.
    fn geometry(points: &[[f64; 3]], segments: &[(usize, usize)]) -> Geometry {
        let mut geometry = Geometry::new();
        for &point in points {
            geometry.add_node(Node::from(point)).unwrap();
        }
        for &(a, b) in segments {
            geometry
                .add_segment(SegmentDef::new(NodeId(a), NodeId(b), 1e-4, 1e-4, COPPER))
                .unwrap();
        }
        geometry
    }

    /// A unit square ring 0-1-2-3-0 with a stub 3-4, and a separate bar 5-6.
    fn ring_with_stub_and_floating_bar() -> Geometry {
        geometry(
            &[
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 2.0, 0.0],
                [5.0, 0.0, 0.0],
                [6.0, 0.0, 0.0],
            ],
            // The ring is deliberately not oriented consistently.
            &[(0, 1), (2, 1), (2, 3), (0, 3), (3, 4), (5, 6)],
        )
    }

    /// Net current leaving every node when loop `row` carries unit current.
    fn node_divergence(
        geometry: &Geometry,
        per_segment: &[usize],
        row: &[(usize, f64)],
    ) -> Vec<f64> {
        let owner: Vec<usize> = per_segment
            .iter()
            .enumerate()
            .flat_map(|(s, &n)| std::iter::repeat_n(s, n))
            .collect();
        let mut divergence = vec![0.0; geometry.nodes().len()];
        for &(branch, sign) in row {
            let def = geometry.segment_defs()[owner[branch]];
            divergence[def.a.0] += sign;
            divergence[def.b.0] -= sign;
        }
        divergence
    }

    fn dense(mesh: &MeshMatrix) -> DMatrix<f64> {
        let mut dense = DMatrix::zeros(mesh.loop_count(), mesh.branch_count());
        for i in 0..mesh.loop_count() {
            for &(branch, sign) in mesh.row(i) {
                assert_eq!(dense[(i, branch)], 0.0, "loop {i} repeats branch {branch}");
                dense[(i, branch)] = sign;
            }
        }
        dense
    }

    #[test]
    fn loops_are_closed_independent_and_complete() {
        let geometry = ring_with_stub_and_floating_bar();
        let per_segment = [3, 1, 2, 4, 2, 3];
        let ports = [
            Port::new(NodeId(1), NodeId(4)),
            Port::new(NodeId(3), NodeId(0)),
        ];
        let mesh = MeshMatrix::build(&geometry, &per_segment, &ports).unwrap();

        // Cycle-space dimension: branches − nodes + components, plus the ports.
        let branches: usize = per_segment.iter().sum();
        assert_eq!(mesh.branch_count(), branches);
        assert_eq!(mesh.internal_count(), branches - 7 + 2);
        assert_eq!(mesh.port_count(), 2);
        assert_eq!(mesh.loop_count(), mesh.internal_count() + 2);

        for i in 0..mesh.internal_count() {
            let divergence = node_divergence(&geometry, &per_segment, mesh.row(i));
            assert!(
                divergence.iter().all(|&d| d == 0.0),
                "loop {i} is not closed"
            );
        }
        for (p, port) in ports.iter().enumerate() {
            let row = mesh.row(mesh.internal_count() + p);
            let mut expected = vec![0.0; 7];
            expected[port.positive.0] = 1.0;
            expected[port.negative.0] = -1.0;
            assert_eq!(node_divergence(&geometry, &per_segment, row), expected);
        }

        let rank = dense(&mesh).rank(1e-9);
        assert_eq!(rank, mesh.loop_count(), "the loops are not independent");
    }

    #[test]
    fn single_filament_chain_has_only_the_port_loop() {
        let geometry = geometry(
            &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
            &[(0, 1), (2, 1)],
        );
        let mesh =
            MeshMatrix::build(&geometry, &[1, 1], &[Port::new(NodeId(0), NodeId(2))]).unwrap();
        assert_eq!(mesh.internal_count(), 0);
        // Forwards along segment 0, backwards along segment 1.
        assert_eq!(mesh.row(0), &[(0, 1.0), (1, -1.0)]);

        let reversed =
            MeshMatrix::build(&geometry, &[1, 1], &[Port::new(NodeId(2), NodeId(0))]).unwrap();
        assert_eq!(reversed.row(0), &[(1, 1.0), (0, -1.0)]);
    }

    #[test]
    fn bundle_loops_pair_each_filament_with_the_first() {
        let geometry = geometry(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]], &[(0, 1)]);
        let mesh = MeshMatrix::build(&geometry, &[3], &[Port::new(NodeId(0), NodeId(1))]).unwrap();
        assert_eq!(mesh.internal_count(), 2);
        assert_eq!(mesh.row(0), &[(1, 1.0), (0, -1.0)]);
        assert_eq!(mesh.row(1), &[(2, 1.0), (0, -1.0)]);
        assert_eq!(mesh.row(2), &[(0, 1.0)]);
    }

    #[test]
    fn construction_is_deterministic() {
        let geometry = ring_with_stub_and_floating_bar();
        let ports = [Port::new(NodeId(0), NodeId(2)).named("across")];
        let first = MeshMatrix::build(&geometry, &[2; 6], &ports).unwrap();
        assert_eq!(
            first,
            MeshMatrix::build(&geometry, &[2; 6], &ports).unwrap()
        );
    }

    #[test]
    fn invalid_ports_and_counts_are_rejected() {
        let geometry = ring_with_stub_and_floating_bar();
        let build = |counts: &[usize], ports: &[Port]| MeshMatrix::build(&geometry, counts, ports);
        let ok = [1; 6];

        assert_eq!(build(&ok, &[]), Err(MeshError::NoPorts));
        assert_eq!(
            build(&ok, &[Port::new(NodeId(0), NodeId(7))]),
            Err(MeshError::UnknownPortNode {
                port: 0,
                node: 7,
                node_count: 7
            })
        );
        assert_eq!(
            build(
                &ok,
                &[
                    Port::new(NodeId(0), NodeId(1)),
                    Port::new(NodeId(2), NodeId(2))
                ]
            ),
            Err(MeshError::DegeneratePort { port: 1, node: 2 })
        );
        // Node 5 belongs to the floating bar, node 0 to the ring.
        assert_eq!(
            build(&ok, &[Port::new(NodeId(0), NodeId(5))]),
            Err(MeshError::PortNotConnected {
                port: 0,
                positive: 0,
                negative: 5
            })
        );
        assert_eq!(
            build(&[1; 5], &[Port::new(NodeId(0), NodeId(1))]),
            Err(MeshError::SegmentCountMismatch {
                expected: 6,
                got: 5
            })
        );
        assert_eq!(
            build(&[1, 1, 0, 1, 1, 1], &[Port::new(NodeId(0), NodeId(1))]),
            Err(MeshError::EmptySegment { segment: 2 })
        );
    }

    #[test]
    fn a_node_without_segments_cannot_carry_a_port() {
        let geometry = geometry(
            &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [9.0, 9.0, 9.0]],
            &[(0, 1)],
        );
        assert_eq!(
            MeshMatrix::build(&geometry, &[1], &[Port::new(NodeId(0), NodeId(2))]),
            Err(MeshError::PortNotConnected {
                port: 0,
                positive: 0,
                negative: 2
            })
        );
    }

    /// Net current leaving every electrical node when loop `row` carries
    /// unit current: what a tie carries shows up as a flow between the
    /// nodes it joins, not as a branch.
    fn electrical_divergence(
        geometry: &Geometry,
        electrical: &[usize],
        per_segment: &[usize],
        row: &[(usize, f64)],
    ) -> Vec<f64> {
        let owner: Vec<usize> = per_segment
            .iter()
            .enumerate()
            .flat_map(|(s, &n)| std::iter::repeat_n(s, n))
            .collect();
        let mut divergence = vec![0.0; electrical.len()];
        for &(branch, sign) in row {
            let def = geometry.segment_defs()[owner[branch]];
            divergence[electrical[def.a.0]] += sign;
            divergence[electrical[def.b.0]] -= sign;
        }
        divergence
    }

    /// The first branch of segment `s` when each segment contributes
    /// `per_segment[s]` filaments.
    fn first_branch(per_segment: &[usize], s: usize) -> usize {
        per_segment[..s].iter().sum()
    }

    /// Two bars that meet nowhere are connected by a tie between one end
    /// of each: the port across both closes through the tie, on the two
    /// segments alone, and every node of both bars is one conductor.
    #[test]
    fn a_tie_connects_what_it_joins() {
        let mut two_bars = geometry(
            &[
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
                [3.0, 0.0, 0.0],
            ],
            &[(0, 1), (2, 3)],
        );
        assert_eq!(
            MeshMatrix::build(&two_bars, &[1, 1], &[Port::new(NodeId(0), NodeId(3))]),
            Err(MeshError::PortNotConnected {
                port: 0,
                positive: 0,
                negative: 3
            })
        );

        two_bars.add_tie(NodeId(1), NodeId(2)).unwrap();
        let (mesh, components) = MeshMatrix::build_with_components(
            &two_bars,
            &[1, 1],
            &[Port::new(NodeId(0), NodeId(3))],
        )
        .unwrap();
        assert_eq!(mesh.internal_count(), 0, "a tie adds no loop by itself");
        assert_eq!(mesh.row(0), &[(0, 1.0), (1, 1.0)]);
        assert_eq!(components, vec![Some(0); 4]);

        // A port on the tied nodes themselves is a port shorted by the tie.
        assert_eq!(
            MeshMatrix::build(&two_bars, &[1, 1], &[Port::new(NodeId(1), NodeId(2))]),
            Err(MeshError::DegeneratePort { port: 0, node: 1 })
        );
    }

    /// Ties chain, and close rings. The fixture's floating bar, tied across
    /// the ring's first segment at both ends, becomes a second path between
    /// the same two electrical nodes: one more independent, closed loop,
    /// made of that bar and the segment it parallels.
    #[test]
    fn ties_chain_and_close_rings() {
        let mut tied = ring_with_stub_and_floating_bar();
        tied.add_tie(NodeId(5), NodeId(1)).unwrap();
        tied.add_tie(NodeId(6), NodeId(0)).unwrap();
        let electrical = tied.electrical_nodes();
        assert_eq!(electrical, vec![0, 1, 2, 3, 4, 1, 0]);

        let per_segment = [3, 1, 2, 4, 2, 3];
        let ports = [
            Port::new(NodeId(1), NodeId(4)),
            Port::new(NodeId(5), NodeId(3)),
        ];
        let (mesh, components) =
            MeshMatrix::build_with_components(&tied, &per_segment, &ports).unwrap();

        // Five electrical nodes where there were seven, in one conductor.
        let branches: usize = per_segment.iter().sum();
        assert_eq!(mesh.internal_count(), branches - 5 + 1);
        assert_eq!(mesh.port_count(), 2);
        assert_eq!(components, vec![Some(0); 7]);

        for i in 0..mesh.loop_count() {
            let mut expected = vec![0.0; electrical.len()];
            if let Some(p) = i.checked_sub(mesh.internal_count()) {
                expected[electrical[ports[p].positive.0]] = 1.0;
                expected[electrical[ports[p].negative.0]] = -1.0;
            }
            assert_eq!(
                electrical_divergence(&tied, &electrical, &per_segment, mesh.row(i)),
                expected,
                "loop {i}"
            );
        }
        assert_eq!(dense(&mesh).rank(1e-9), mesh.loop_count());
        let parallel = [
            (first_branch(&per_segment, 5), 1.0),
            (first_branch(&per_segment, 0), 1.0),
        ];
        assert!(
            (0..mesh.internal_count()).any(|i| mesh.row(i) == parallel),
            "the bar parallels segment 0"
        );
    }

    /// A segment whose ends are tied is a closed ring of its own: one loop
    /// through the segment and back through the tie, touching no other.
    #[test]
    fn a_segment_across_a_tie_is_a_loop_of_its_own() {
        let mut shorted = geometry(
            &[
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
                [3.0, 0.0, 0.0],
            ],
            &[(0, 1), (2, 3)],
        );
        shorted.add_tie(NodeId(0), NodeId(1)).unwrap();
        let electrical = shorted.electrical_nodes();
        assert_eq!(electrical, vec![0, 0, 2, 3]);
        let (mesh, components) = MeshMatrix::build_with_components(
            &shorted,
            &[1, 1],
            &[Port::new(NodeId(2), NodeId(3))],
        )
        .unwrap();
        assert_eq!(mesh.internal_count(), 1);
        assert_eq!(mesh.row(0), &[(0, 1.0)]);
        assert_eq!(mesh.row(1), &[(1, 1.0)]);
        assert_eq!(
            electrical_divergence(&shorted, &electrical, &[1, 1], mesh.row(0)),
            vec![0.0; 4]
        );
        assert_eq!(components, vec![Some(0), Some(0), Some(1), Some(1)]);
    }
}
