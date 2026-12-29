//! Conductor geometry: nodes, straight rectangular-cross-section segments,
//! and the validated [`Geometry`] container every later stage consumes.
//!
//! The model follows the PEEC discretization of Ruehli and of Kamon, Tsuk &
//! White (IEEE T-MTT 1994, §II): a conductor is a chain of straight segments,
//! each a rectangular bar of uniform conductivity running between two nodes.
//! Segments that share a node are electrically connected there, and so are
//! segments ending on nodes joined by a [tie](Geometry::add_tie): two distinct
//! points that are one electrical node, as an ideal connection between them
//! would make them.
//!
//! # Units
//!
//! The library is unit-agnostic but assumes a *consistent* system. SI is
//! recommended: coordinates and cross-section dimensions in metres,
//! conductivity in siemens per metre.
//!
//! # Cross-section orientation
//!
//! A segment's direction of current flow (its *length* direction) is fixed by
//! its two nodes. The rotation of the rectangular cross-section about that
//! axis is fixed by the *width direction*, see [`Segment::width_dir`] and
//! [`Segment::basis`].

use std::cmp::Ordering;

use nalgebra::Vector3;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Below this value of `|ẑ × l̂|` (the sine of the angle between a segment and
/// the z axis) a segment counts as vertical when choosing the default width
/// direction.
const VERTICAL_SIN_TOLERANCE: f64 = 1.0e-6;

/// An explicit width direction whose component perpendicular to the segment is
/// smaller than this fraction of its norm counts as parallel to the segment.
const PARALLEL_TOLERANCE: f64 = 1.0e-9;

/// `v.norm()`, computed so that a component magnitude outside roughly
/// `1e-162..1e154` — where naively squaring it under/overflows `f64` even
/// though the component itself is finite — does not corrupt the result.
/// Divides by the largest-magnitude component first, so the intermediate
/// squares stay near unit scale, then rescales back.
///
/// Any non-finite component still propagates as `NaN` (rather than being
/// masked by `f64::max`'s NaN-ignoring behavior), so callers that check
/// `is_finite()` on the result keep rejecting non-finite input exactly as
/// before.
fn scale_invariant_norm(v: Vector3<f64>) -> f64 {
    if !(v.x.is_finite() && v.y.is_finite() && v.z.is_finite()) {
        return f64::NAN;
    }
    let scale = v.x.abs().max(v.y.abs()).max(v.z.abs());
    if scale == 0.0 {
        return 0.0;
    }
    (v / scale).norm() * scale
}

/// A point in 3-D space at which segments begin, end, and connect.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    /// x coordinate.
    pub x: f64,
    /// y coordinate.
    pub y: f64,
    /// z coordinate.
    pub z: f64,
}

impl Node {
    /// Creates a node at `(x, y, z)`.
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// The node's position as a vector from the origin.
    pub fn position(&self) -> Vector3<f64> {
        Vector3::new(self.x, self.y, self.z)
    }

    /// `true` when all three coordinates are finite (neither NaN nor ±∞).
    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl From<[f64; 3]> for Node {
    fn from([x, y, z]: [f64; 3]) -> Self {
        Self { x, y, z }
    }
}

impl From<Vector3<f64>> for Node {
    fn from(v: Vector3<f64>) -> Self {
        Self::new(v.x, v.y, v.z)
    }
}

/// A right-handed orthonormal frame attached to a segment or filament.
///
/// `width × height = length`, so `(width, height, length)` is a right-handed
/// triad: `length` is the direction of current flow, `width` and `height`
/// span the rectangular cross-section.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocalBasis {
    /// Unit vector along the direction of current flow (from `a` to `b`).
    pub length: Vector3<f64>,
    /// Unit vector along the cross-section's width.
    pub width: Vector3<f64>,
    /// Unit vector along the cross-section's height.
    pub height: Vector3<f64>,
}

/// Why a single [`Segment`] is not a valid conductor.
#[derive(Clone, Debug, PartialEq, Error)]
#[non_exhaustive]
pub enum SegmentError {
    /// An end-point coordinate is NaN or infinite.
    #[error("segment end point has a non-finite coordinate")]
    NonFiniteEndpoint,
    /// The two end points coincide, so the segment has no direction.
    #[error("segment has zero length (its end points coincide)")]
    ZeroLength,
    /// The width or height is zero, negative, NaN, or infinite.
    #[error("segment {dimension} must be positive and finite, got {value}")]
    NonPositiveDimension {
        /// Which dimension is invalid: `"width"` or `"height"`.
        dimension: &'static str,
        /// The offending value.
        value: f64,
    },
    /// The conductivity is zero, negative, NaN, or infinite.
    #[error("segment conductivity must be positive and finite, got {value}")]
    NonPositiveConductivity {
        /// The offending value.
        value: f64,
    },
    /// The explicit width direction is zero, non-finite, or parallel to the
    /// segment, so it does not fix the cross-section's orientation.
    #[error("segment width direction is zero, non-finite, or parallel to the segment")]
    InvalidWidthDirection,
}

/// A straight conductor of rectangular cross-section between two nodes.
///
/// Current flows along the centreline from [`a`](Self::a) to [`b`](Self::b).
/// The fields are public so a segment can be written as a literal; call
/// [`validate`](Self::validate) (or go through [`Geometry`], which does)
/// before relying on it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    /// Start of the centreline.
    pub a: Node,
    /// End of the centreline.
    pub b: Node,
    /// Cross-section extent along the width direction.
    pub width: f64,
    /// Cross-section extent along the height direction.
    pub height: f64,
    /// Electrical conductivity.
    pub sigma: f64,
    /// Optional explicit width direction, as `[x, y, z]`.
    ///
    /// It need not be normalized nor exactly perpendicular to the segment:
    /// [`basis`](Self::basis) uses its component perpendicular to the
    /// centreline. When `None`, the default rule documented on
    /// [`basis`](Self::basis) applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_dir: Option<[f64; 3]>,
}

impl Segment {
    /// Creates a segment with the default cross-section orientation.
    pub const fn new(a: Node, b: Node, width: f64, height: f64, sigma: f64) -> Self {
        Self {
            a,
            b,
            width,
            height,
            sigma,
            width_dir: None,
        }
    }

    /// Returns the segment with an explicit width direction.
    #[must_use]
    pub const fn with_width_dir(mut self, width_dir: [f64; 3]) -> Self {
        self.width_dir = Some(width_dir);
        self
    }

    /// Centreline length, `|b − a|`.
    pub fn length(&self) -> f64 {
        scale_invariant_norm(self.b.position() - self.a.position())
    }

    /// Midpoint of the centreline.
    pub fn center(&self) -> Vector3<f64> {
        (self.a.position() + self.b.position()) * 0.5
    }

    /// Cross-section area, `width · height`.
    pub fn area(&self) -> f64 {
        self.width * self.height
    }

    /// Checks that the segment is a well-formed conductor: finite end points,
    /// non-zero length, positive finite width, height and conductivity, and a
    /// usable width direction.
    pub fn validate(&self) -> Result<(), SegmentError> {
        self.basis().map(|_| ())
    }

    /// The segment's local right-handed frame, validating the segment first.
    ///
    /// * `length` is the unit vector from `a` to `b`.
    /// * `width` is, when [`width_dir`](Self::width_dir) is given, the
    ///   normalized component of that vector perpendicular to `length`.
    ///   Otherwise it is `ẑ × length` normalized, which lies in the x–y plane
    ///   — so a segment along `+x` has its width along `+y` and its height
    ///   along `+z`. A segment parallel to the z axis (for which that product
    ///   vanishes) takes `+x` as its width direction.
    /// * `height = length × width`.
    pub fn basis(&self) -> Result<LocalBasis, SegmentError> {
        if !(self.a.is_finite() && self.b.is_finite()) {
            return Err(SegmentError::NonFiniteEndpoint);
        }
        for (dimension, value) in [("width", self.width), ("height", self.height)] {
            if !(value.is_finite() && value > 0.0) {
                return Err(SegmentError::NonPositiveDimension { dimension, value });
            }
        }
        if !(self.sigma.is_finite() && self.sigma > 0.0) {
            return Err(SegmentError::NonPositiveConductivity { value: self.sigma });
        }

        let span = self.b.position() - self.a.position();
        let norm = scale_invariant_norm(span);
        if !(norm.is_finite() && norm > 0.0) {
            return Err(SegmentError::ZeroLength);
        }
        let length = span / norm;

        let hint = match self.width_dir {
            Some(dir) => {
                let dir = Vector3::from(dir);
                let dir_norm = scale_invariant_norm(dir);
                if !(dir_norm.is_finite() && dir_norm > 0.0) {
                    return Err(SegmentError::InvalidWidthDirection);
                }
                let dir = dir / dir_norm;
                let perpendicular = dir - length * dir.dot(&length);
                if perpendicular.norm() <= PARALLEL_TOLERANCE {
                    return Err(SegmentError::InvalidWidthDirection);
                }
                perpendicular
            }
            None => {
                let in_plane = Vector3::z().cross(&length);
                if in_plane.norm() < VERTICAL_SIN_TOLERANCE {
                    Vector3::x()
                } else {
                    in_plane
                }
            }
        };

        // Gram–Schmidt against `length`, so the frame is orthonormal to
        // round-off whatever the hint was.
        let width = (hint - length * hint.dot(&length)).normalize();
        let height = length.cross(&width);
        Ok(LocalBasis {
            length,
            width,
            height,
        })
    }
}

/// Index of a node within a [`Geometry`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NodeId(pub usize);

/// A segment as stored in a [`Geometry`]: its end points are references to
/// the geometry's nodes, which is what records that two segments meet.
///
/// [`Geometry::segment`] resolves it to a self-contained [`Segment`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SegmentDef {
    /// Node at the start of the centreline.
    pub a: NodeId,
    /// Node at the end of the centreline.
    pub b: NodeId,
    /// Cross-section extent along the width direction.
    pub width: f64,
    /// Cross-section extent along the height direction.
    pub height: f64,
    /// Electrical conductivity.
    pub sigma: f64,
    /// Optional explicit width direction; see [`Segment::width_dir`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_dir: Option<[f64; 3]>,
}

impl SegmentDef {
    /// Creates a segment definition with the default cross-section
    /// orientation.
    pub const fn new(a: NodeId, b: NodeId, width: f64, height: f64, sigma: f64) -> Self {
        Self {
            a,
            b,
            width,
            height,
            sigma,
            width_dir: None,
        }
    }

    /// Returns the definition with an explicit width direction.
    #[must_use]
    pub const fn with_width_dir(mut self, width_dir: [f64; 3]) -> Self {
        self.width_dir = Some(width_dir);
        self
    }
}

/// Why a [`Geometry`] was rejected.
#[derive(Clone, Debug, PartialEq, Error)]
#[non_exhaustive]
pub enum GeometryError {
    /// A node has a NaN or infinite coordinate.
    #[error("node {node} has a non-finite coordinate")]
    NonFiniteNode {
        /// Index of the offending node.
        node: usize,
    },
    /// A segment refers to a node the geometry does not contain.
    #[error(
        "segment {segment} refers to node {node}, but the geometry has only {node_count} nodes"
    )]
    DanglingNode {
        /// Index of the offending segment.
        segment: usize,
        /// The node index that does not exist.
        node: usize,
        /// Number of nodes in the geometry.
        node_count: usize,
    },
    /// A segment is not a valid conductor.
    #[error("segment {segment} is invalid: {reason}")]
    InvalidSegment {
        /// Index of the offending segment.
        segment: usize,
        /// What is wrong with it.
        reason: SegmentError,
    },
    /// A tie refers to a node the geometry does not contain.
    #[error("tie {tie} refers to node {node}, but the geometry has only {node_count} nodes")]
    DanglingTie {
        /// Index of the offending tie.
        tie: usize,
        /// The node index that does not exist.
        node: usize,
        /// Number of nodes in the geometry.
        node_count: usize,
    },
    /// A tie joins a node to itself.
    #[error("tie {tie} joins node {node} to itself")]
    DegenerateTie {
        /// Index of the offending tie.
        tie: usize,
        /// The node index named twice.
        node: usize,
    },
}

/// A validated set of nodes, the segments connecting them, and the ties
/// between them.
///
/// Every `Geometry` value is valid: [`add_node`](Self::add_node),
/// [`add_segment`](Self::add_segment), [`add_tie`](Self::add_tie),
/// [`from_parts`](Self::from_parts) and deserialization all reject
/// non-finite nodes, dangling node references, zero-length segments,
/// non-positive dimensions and degenerate ties, so the accessors are
/// infallible.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "GeometryParts")]
pub struct Geometry {
    nodes: Vec<Node>,
    segments: Vec<SegmentDef>,
    /// Every tie as the pair of nodes it joins; see [`add_tie`](Self::add_tie).
    /// Left out of the document when there are none, so one written before
    /// ties existed reads unchanged.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ties: Vec<[NodeId; 2]>,
}

/// Unvalidated wire form of a [`Geometry`], used to validate on deserialize.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GeometryParts {
    #[serde(default)]
    nodes: Vec<Node>,
    #[serde(default)]
    segments: Vec<SegmentDef>,
    #[serde(default)]
    ties: Vec<[NodeId; 2]>,
}

impl TryFrom<GeometryParts> for Geometry {
    type Error = GeometryError;

    fn try_from(parts: GeometryParts) -> Result<Self, Self::Error> {
        Self::from_parts_with_ties(parts.nodes, parts.segments, parts.ties)
    }
}

impl Geometry {
    /// Creates an empty geometry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds a geometry from its nodes and segment definitions, validating
    /// all of them. Reports the first problem found.
    pub fn from_parts(nodes: Vec<Node>, segments: Vec<SegmentDef>) -> Result<Self, GeometryError> {
        Self::from_parts_with_ties(nodes, segments, Vec::new())
    }

    /// [`from_parts`](Self::from_parts), also joining each pair in `ties`
    /// electrically; see [`add_tie`](Self::add_tie).
    pub fn from_parts_with_ties(
        nodes: Vec<Node>,
        segments: Vec<SegmentDef>,
        ties: Vec<[NodeId; 2]>,
    ) -> Result<Self, GeometryError> {
        let mut geometry = Self::new();
        for node in nodes {
            geometry.add_node(node)?;
        }
        for segment in segments {
            geometry.add_segment(segment)?;
        }
        for [a, b] in ties {
            geometry.add_tie(a, b)?;
        }
        Ok(geometry)
    }

    /// Adds a node and returns its id. Fails if a coordinate is not finite.
    pub fn add_node(&mut self, node: Node) -> Result<NodeId, GeometryError> {
        let index = self.nodes.len();
        if !node.is_finite() {
            return Err(GeometryError::NonFiniteNode { node: index });
        }
        self.nodes.push(node);
        Ok(NodeId(index))
    }

    /// Adds a segment between two existing nodes and returns its index.
    ///
    /// Fails — leaving the geometry unchanged — if either node id is
    /// dangling or the resolved segment does not pass
    /// [`Segment::validate`].
    pub fn add_segment(&mut self, def: SegmentDef) -> Result<usize, GeometryError> {
        let index = self.segments.len();
        let segment = self.resolve(index, &def)?;
        segment
            .validate()
            .map_err(|reason| GeometryError::InvalidSegment {
                segment: index,
                reason,
            })?;
        self.segments.push(def);
        Ok(index)
    }

    /// Adds an electrical tie between two distinct existing nodes and
    /// returns its index.
    ///
    /// A tie makes its two nodes one electrical node — what an ideal
    /// connection between them would — without moving either: a segment
    /// ending on one of them keeps its own end point, and the loop basis
    /// ([`crate::mesh`]) routes current through the tie. Conductors that
    /// meet through a tie are one conductor.
    ///
    /// Fails — leaving the geometry unchanged — if either node id is
    /// dangling or both name the same node. Ties are idempotent: repeating
    /// one, or closing a ring of them, changes nothing.
    ///
    /// ```
    /// # use fasterhenry::{Geometry, Node, SegmentDef};
    /// let mut geometry = Geometry::new();
    /// let a = geometry.add_node(Node::new(0.0, 0.0, 0.0))?;
    /// let b = geometry.add_node(Node::new(1.0, 0.0, 0.0))?;
    /// let c = geometry.add_node(Node::new(2.0, 0.0, 0.0))?;
    /// geometry.add_segment(SegmentDef::new(a, b, 1e-3, 1e-3, 5.8e7))?;
    /// geometry.add_segment(SegmentDef::new(b, c, 1e-3, 1e-3, 5.8e7))?;
    /// geometry.add_tie(a, c)?;
    /// // a and c are one electrical node; b, which a segment joins them
    /// // through, keeps its own.
    /// assert_eq!(geometry.electrical_nodes(), vec![0, 1, 0]);
    /// # Ok::<(), fasterhenry::GeometryError>(())
    /// ```
    pub fn add_tie(&mut self, a: NodeId, b: NodeId) -> Result<usize, GeometryError> {
        let index = self.ties.len();
        for node in [a.0, b.0] {
            if node >= self.nodes.len() {
                return Err(GeometryError::DanglingTie {
                    tie: index,
                    node,
                    node_count: self.nodes.len(),
                });
            }
        }
        if a == b {
            return Err(GeometryError::DegenerateTie {
                tie: index,
                node: a.0,
            });
        }
        self.ties.push([a, b]);
        Ok(index)
    }

    /// Every tie as the pair of nodes it joins, in the order they were added.
    pub fn ties(&self) -> &[[NodeId; 2]] {
        &self.ties
    }

    /// For every node, the smallest index among the nodes it is
    /// electrically one with — its own when no tie joins it to another.
    ///
    /// Two nodes share a label exactly when current can pass from one to
    /// the other without a segment: they are the same node, or a chain of
    /// ties joins them.
    pub fn electrical_nodes(&self) -> Vec<usize> {
        fn find(root: &mut [usize], mut node: usize) -> usize {
            while root[node] != node {
                root[node] = root[root[node]];
                node = root[node];
            }
            node
        }
        // The smaller index always becomes the root, so a class's root is
        // its first node.
        let mut root: Vec<usize> = (0..self.nodes.len()).collect();
        for &[a, b] in &self.ties {
            let (ra, rb) = (find(&mut root, a.0), find(&mut root, b.0));
            match ra.cmp(&rb) {
                Ordering::Less => root[rb] = ra,
                Ordering::Greater => root[ra] = rb,
                Ordering::Equal => {}
            }
        }
        (0..self.nodes.len())
            .map(|node| find(&mut root, node))
            .collect()
    }

    /// All nodes, indexable by [`NodeId`]`.0`.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// The node with the given id, if it exists.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.0)
    }

    /// All segment definitions, with their end points as node ids — the
    /// connectivity graph of the conductors.
    pub fn segment_defs(&self) -> &[SegmentDef] {
        &self.segments
    }

    /// Number of segments.
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }

    /// The segment at `index`, resolved to node coordinates.
    pub fn segment(&self, index: usize) -> Option<Segment> {
        let def = self.segments.get(index)?;
        self.resolve(index, def).ok()
    }

    /// All segments in index order, resolved to node coordinates.
    pub fn segments(&self) -> impl Iterator<Item = Segment> + '_ {
        (0..self.segments.len()).filter_map(|index| self.segment(index))
    }

    fn resolve(&self, index: usize, def: &SegmentDef) -> Result<Segment, GeometryError> {
        let lookup = |id: NodeId| {
            self.node(id).copied().ok_or(GeometryError::DanglingNode {
                segment: index,
                node: id.0,
                node_count: self.nodes.len(),
            })
        };
        Ok(Segment {
            a: lookup(def.a)?,
            b: lookup(def.b)?,
            width: def.width,
            height: def.height,
            sigma: def.sigma,
            width_dir: def.width_dir,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COPPER: f64 = 5.8e7;

    fn assert_vec_close(actual: Vector3<f64>, expected: [f64; 3]) {
        let expected = Vector3::from(expected);
        assert!(
            (actual - expected).norm() < 1e-12,
            "expected {expected:?}, got {actual:?}"
        );
    }

    fn unit_x_segment() -> Segment {
        Segment::new(
            Node::new(0.0, 0.0, 0.0),
            Node::new(1.0, 0.0, 0.0),
            0.2,
            0.1,
            COPPER,
        )
    }

    #[test]
    fn segment_measures() {
        let s = Segment::new(
            Node::new(1.0, 2.0, 3.0),
            Node::new(4.0, 6.0, 3.0),
            0.2,
            0.1,
            COPPER,
        );
        assert!((s.length() - 5.0).abs() < 1e-15);
        assert!((s.area() - 0.02).abs() < 1e-15);
        assert_vec_close(s.center(), [2.5, 4.0, 3.0]);
    }

    #[test]
    fn default_basis_of_x_directed_segment_is_the_world_frame() {
        let basis = unit_x_segment().basis().unwrap();
        assert_vec_close(basis.length, [1.0, 0.0, 0.0]);
        assert_vec_close(basis.width, [0.0, 1.0, 0.0]);
        assert_vec_close(basis.height, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn default_basis_of_vertical_segment_takes_x_as_width() {
        let up = Segment::new(
            Node::new(0.0, 0.0, 0.0),
            Node::new(0.0, 0.0, 2.0),
            0.2,
            0.1,
            COPPER,
        );
        let basis = up.basis().unwrap();
        assert_vec_close(basis.length, [0.0, 0.0, 1.0]);
        assert_vec_close(basis.width, [1.0, 0.0, 0.0]);
        assert_vec_close(basis.height, [0.0, 1.0, 0.0]);

        let down = Segment {
            a: up.b,
            b: up.a,
            ..up
        };
        let basis = down.basis().unwrap();
        assert_vec_close(basis.length, [0.0, 0.0, -1.0]);
        assert_vec_close(basis.width, [1.0, 0.0, 0.0]);
        assert_vec_close(basis.height, [0.0, -1.0, 0.0]);
    }

    #[test]
    fn basis_is_right_handed_and_orthonormal_for_arbitrary_orientations() {
        let directions = [
            [1.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 1.0, 0.0],
            [1.0, -2.0, 3.0],
            [-0.3, 0.4, -5.0],
            [1e-3, 0.0, 1.0],
            [1e-9, 0.0, 1.0],
        ];
        let hints = [None, Some([0.3, -0.2, 0.9]), Some([5.0, 1.0, 1.0])];
        for direction in directions {
            for hint in hints {
                let segment = Segment {
                    a: Node::new(0.5, -1.0, 2.0),
                    b: Node::from(Vector3::new(0.5, -1.0, 2.0) + Vector3::from(direction)),
                    width: 0.2,
                    height: 0.1,
                    sigma: COPPER,
                    width_dir: hint,
                };
                let LocalBasis {
                    length,
                    width,
                    height,
                } = segment.basis().unwrap();
                for unit in [length, width, height] {
                    assert!((unit.norm() - 1.0).abs() < 1e-12);
                }
                assert!(length.dot(&width).abs() < 1e-12);
                assert!(length.dot(&height).abs() < 1e-12);
                assert!(width.dot(&height).abs() < 1e-12);
                assert!((width.cross(&height) - length).norm() < 1e-12);
                assert!(
                    (length - Vector3::from(direction).normalize()).norm() < 1e-12,
                    "length direction must run from a to b"
                );
            }
        }
    }

    #[test]
    fn explicit_width_direction_is_projected_perpendicular_to_the_segment() {
        // The hint leans along the segment; only its perpendicular part counts.
        let segment = unit_x_segment().with_width_dir([7.0, 0.0, 2.0]);
        let basis = segment.basis().unwrap();
        assert_vec_close(basis.width, [0.0, 0.0, 1.0]);
        assert_vec_close(basis.height, [0.0, -1.0, 0.0]);
    }

    #[test]
    fn invalid_segments_are_rejected() {
        let good = unit_x_segment();
        assert_eq!(good.validate(), Ok(()));

        let zero_length = Segment { b: good.a, ..good };
        assert_eq!(zero_length.validate(), Err(SegmentError::ZeroLength));

        for width in [0.0, -0.2, f64::NAN, f64::INFINITY] {
            let err = Segment { width, ..good }.validate().unwrap_err();
            assert!(
                matches!(
                    err,
                    SegmentError::NonPositiveDimension {
                        dimension: "width",
                        ..
                    }
                ),
                "width {width}: {err:?}"
            );
        }
        for height in [0.0, -0.1, f64::NAN] {
            let err = Segment { height, ..good }.validate().unwrap_err();
            assert!(
                matches!(
                    err,
                    SegmentError::NonPositiveDimension {
                        dimension: "height",
                        ..
                    }
                ),
                "height {height}: {err:?}"
            );
        }
        for sigma in [0.0, -1.0, f64::NAN] {
            let err = Segment { sigma, ..good }.validate().unwrap_err();
            assert!(
                matches!(err, SegmentError::NonPositiveConductivity { .. }),
                "sigma {sigma}: {err:?}"
            );
        }

        let non_finite = Segment {
            b: Node::new(f64::NAN, 0.0, 0.0),
            ..good
        };
        assert_eq!(non_finite.validate(), Err(SegmentError::NonFiniteEndpoint));

        for dir in [[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [f64::NAN, 1.0, 0.0]] {
            assert_eq!(
                good.with_width_dir(dir).validate(),
                Err(SegmentError::InvalidWidthDirection),
                "width_dir {dir:?}"
            );
        }
    }

    /// Extreme-but-finite magnitudes must not be misreported as
    /// `ZeroLength`/`InvalidWidthDirection` — the naive `norm()` under/overflows
    /// for components outside roughly `1e-162..1e154`, even though the segment
    /// is perfectly valid (#12).
    #[test]
    fn extreme_magnitude_but_valid_segments_are_accepted() {
        // Endpoints far enough apart that `norm()` on the naive span would
        // overflow to infinity (1e200^2 overflows f64).
        let huge_span = Segment::new(
            Node::new(0.0, 0.0, 0.0),
            Node::new(1e200, 0.0, 0.0),
            0.2,
            0.1,
            COPPER,
        );
        let basis = huge_span.basis().expect("large-but-finite span is valid");
        assert_vec_close(basis.length, [1.0, 0.0, 0.0]);
        assert_eq!(huge_span.length(), 1e200);

        // Endpoints so close that the naive span's norm underflows to exactly
        // zero (1e-200^2 underflows below the smallest subnormal f64), even
        // though the points are genuinely distinct.
        let tiny_span = Segment::new(
            Node::new(0.0, 0.0, 0.0),
            Node::new(1e-200, 0.0, 0.0),
            0.2,
            0.1,
            COPPER,
        );
        let basis = tiny_span.basis().expect("nonzero-but-tiny span is valid");
        assert_vec_close(basis.length, [1.0, 0.0, 0.0]);
        assert_eq!(tiny_span.length(), 1e-200);

        // An explicit width direction with an extreme-magnitude component:
        // a perfectly good perpendicular direction whose naive norm overflows.
        let huge_width_dir = unit_x_segment().with_width_dir([0.0, 1e200, 0.0]);
        let basis = huge_width_dir
            .basis()
            .expect("huge-but-finite width_dir is valid");
        assert_vec_close(basis.width, [0.0, 1.0, 0.0]);

        // A genuinely zero-length segment or zero width_dir must still be
        // rejected — the fix distinguishes overflow from real degeneracy,
        // it does not relax the zero case.
        let zero_length = Segment {
            b: huge_span.a,
            ..huge_span
        };
        assert_eq!(zero_length.validate(), Err(SegmentError::ZeroLength));
        assert_eq!(
            unit_x_segment().with_width_dir([0.0, 0.0, 0.0]).validate(),
            Err(SegmentError::InvalidWidthDirection)
        );
    }

    fn two_segment_geometry() -> Geometry {
        let mut g = Geometry::new();
        let n0 = g.add_node(Node::new(0.0, 0.0, 0.0)).unwrap();
        let n1 = g.add_node(Node::new(1.0, 0.0, 0.0)).unwrap();
        let n2 = g.add_node(Node::new(1.0, 2.0, 0.0)).unwrap();
        assert_eq!(
            g.add_segment(SegmentDef::new(n0, n1, 0.2, 0.1, COPPER)),
            Ok(0)
        );
        assert_eq!(
            g.add_segment(
                SegmentDef::new(n1, n2, 0.3, 0.1, COPPER).with_width_dir([0.0, 0.0, 1.0])
            ),
            Ok(1)
        );
        g
    }

    #[test]
    fn geometry_resolves_segments_to_node_coordinates() {
        let g = two_segment_geometry();
        assert_eq!(g.nodes().len(), 3);
        assert_eq!(g.segment_count(), 2);
        assert_eq!(g.segment_defs()[1].a, NodeId(1));
        assert_eq!(g.node(NodeId(2)), Some(&Node::new(1.0, 2.0, 0.0)));
        assert_eq!(g.node(NodeId(3)), None);

        let segments: Vec<Segment> = g.segments().collect();
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0], unit_x_segment());
        assert_eq!(
            segments[1],
            Segment::new(
                Node::new(1.0, 0.0, 0.0),
                Node::new(1.0, 2.0, 0.0),
                0.3,
                0.1,
                COPPER
            )
            .with_width_dir([0.0, 0.0, 1.0])
        );
        assert_eq!(g.segment(1), Some(segments[1]));
        assert_eq!(g.segment(2), None);
    }

    #[test]
    fn geometry_rejects_dangling_node_references() {
        let mut g = two_segment_geometry();
        let before = g.clone();
        let err = g
            .add_segment(SegmentDef::new(NodeId(0), NodeId(7), 0.2, 0.1, COPPER))
            .unwrap_err();
        assert_eq!(
            err,
            GeometryError::DanglingNode {
                segment: 2,
                node: 7,
                node_count: 3
            }
        );
        assert_eq!(g, before, "a rejected segment must not be stored");
    }

    #[test]
    fn geometry_rejects_zero_length_and_non_positive_dimensions() {
        let mut g = two_segment_geometry();
        // Two distinct nodes at the same place still make a zero-length segment.
        let twin = g.add_node(Node::new(0.0, 0.0, 0.0)).unwrap();

        assert_eq!(
            g.add_segment(SegmentDef::new(NodeId(0), NodeId(0), 0.2, 0.1, COPPER)),
            Err(GeometryError::InvalidSegment {
                segment: 2,
                reason: SegmentError::ZeroLength
            })
        );
        assert_eq!(
            g.add_segment(SegmentDef::new(NodeId(0), twin, 0.2, 0.1, COPPER)),
            Err(GeometryError::InvalidSegment {
                segment: 2,
                reason: SegmentError::ZeroLength
            })
        );
        assert_eq!(
            g.add_segment(SegmentDef::new(NodeId(0), NodeId(1), 0.2, -0.1, COPPER)),
            Err(GeometryError::InvalidSegment {
                segment: 2,
                reason: SegmentError::NonPositiveDimension {
                    dimension: "height",
                    value: -0.1
                }
            })
        );
        assert_eq!(g.segment_count(), 2);
    }

    #[test]
    fn geometry_rejects_non_finite_nodes() {
        let mut g = Geometry::new();
        assert_eq!(
            g.add_node(Node::new(0.0, f64::INFINITY, 0.0)),
            Err(GeometryError::NonFiniteNode { node: 0 })
        );
        assert!(g.nodes().is_empty());
    }

    /// A tie joins two distinct existing nodes and nothing else: it is kept
    /// in order, reported by `ties`, and leaves the nodes and the segments
    /// as they were. A dangling or degenerate tie is rejected, not stored.
    #[test]
    fn ties_join_distinct_existing_nodes_and_are_validated() {
        let mut g = two_segment_geometry();
        let before = g.clone();
        assert_eq!(g.add_tie(NodeId(0), NodeId(2)), Ok(0));
        assert_eq!(g.add_tie(NodeId(2), NodeId(1)), Ok(1));
        assert_eq!(g.ties(), &[[NodeId(0), NodeId(2)], [NodeId(2), NodeId(1)]]);
        assert_eq!(g.nodes(), before.nodes());
        assert_eq!(g.segment_defs(), before.segment_defs());
        assert_eq!(g.segment(1), before.segment(1));

        let stored = g.clone();
        assert_eq!(
            g.add_tie(NodeId(0), NodeId(7)),
            Err(GeometryError::DanglingTie {
                tie: 2,
                node: 7,
                node_count: 3
            })
        );
        assert_eq!(
            g.add_tie(NodeId(9), NodeId(0)),
            Err(GeometryError::DanglingTie {
                tie: 2,
                node: 9,
                node_count: 3
            })
        );
        assert_eq!(
            g.add_tie(NodeId(1), NodeId(1)),
            Err(GeometryError::DegenerateTie { tie: 2, node: 1 })
        );
        assert_eq!(g, stored, "a rejected tie must not be stored");
    }

    /// Every node carries the smallest index of its tie class. Ties chain:
    /// a class reached from a smaller node later moves under that node's
    /// label, and a tie repeated — in either order — changes nothing. A
    /// segment does not make one electrical node: it has impedance.
    #[test]
    fn electrical_nodes_label_each_tie_class_by_its_first_node() {
        let mut g = two_segment_geometry();
        assert_eq!(
            g.electrical_nodes(),
            vec![0, 1, 2],
            "a shared node is not a tie"
        );

        g.add_tie(NodeId(2), NodeId(1)).unwrap();
        assert_eq!(g.electrical_nodes(), vec![0, 1, 1]);

        g.add_node(Node::new(1.0, 2.0, 3.0)).unwrap();
        g.add_tie(NodeId(2), NodeId(0)).unwrap();
        assert_eq!(g.electrical_nodes(), vec![0, 0, 0, 3]);

        g.add_tie(NodeId(1), NodeId(2)).unwrap();
        assert_eq!(g.electrical_nodes(), vec![0, 0, 0, 3]);
    }

    /// `ties` is a list of node-index pairs, left out of the document when
    /// there are none, and read back validated: a document written before
    /// ties existed reads unchanged, and an invalid tie is a parse error.
    #[test]
    fn ties_round_trip_through_json_and_are_omitted_when_empty() {
        let json = serde_json::to_string(&two_segment_geometry()).unwrap();
        assert!(!json.contains("ties"), "{json}");

        let with_ties = Geometry::from_parts_with_ties(
            two_segment_geometry().nodes().to_vec(),
            two_segment_geometry().segment_defs().to_vec(),
            vec![[NodeId(0), NodeId(2)]],
        )
        .unwrap();
        let json = serde_json::to_string(&with_ties).unwrap();
        assert!(json.contains(r#""ties":[[0,2]]"#), "{json}");
        let back: Geometry = serde_json::from_str(&json).unwrap();
        assert_eq!(back, with_ties);
        assert_eq!(back.electrical_nodes(), vec![0, 1, 0]);

        for (ties, complaint) in [
            ("[[0, 0]]", "tie 0 joins node 0 to itself"),
            ("[[0, 7]]", "tie 0 refers to node 7"),
        ] {
            let json = format!(
                r#"{{
                    "nodes": [{{"x": 0, "y": 0, "z": 0}}, {{"x": 1, "y": 0, "z": 0}}],
                    "segments": [{{"a": 0, "b": 1, "width": 0.2, "height": 0.1, "sigma": 5.8e7}}],
                    "ties": {ties}
                }}"#
            );
            let err = serde_json::from_str::<Geometry>(&json).unwrap_err();
            assert!(err.to_string().contains(complaint), "{ties}: {err}");
        }
    }

    #[test]
    fn geometry_error_messages_name_the_offender() {
        let err = GeometryError::InvalidSegment {
            segment: 4,
            reason: SegmentError::ZeroLength,
        };
        assert_eq!(
            err.to_string(),
            "segment 4 is invalid: segment has zero length (its end points coincide)"
        );
        let err = GeometryError::DanglingNode {
            segment: 1,
            node: 9,
            node_count: 2,
        };
        assert_eq!(
            err.to_string(),
            "segment 1 refers to node 9, but the geometry has only 2 nodes"
        );
    }

    #[test]
    fn geometry_round_trips_through_json() {
        let g = two_segment_geometry();
        let json = serde_json::to_string(&g).unwrap();
        let back: Geometry = serde_json::from_str(&json).unwrap();
        assert_eq!(back, g);
    }

    #[test]
    fn geometry_json_shape_is_stable() {
        let json = r#"{
            "nodes": [{"x": 0, "y": 0, "z": 0}, {"x": 1, "y": 0, "z": 0}],
            "segments": [{"a": 0, "b": 1, "width": 0.2, "height": 0.1, "sigma": 5.8e7}]
        }"#;
        let g: Geometry = serde_json::from_str(json).unwrap();
        assert_eq!(g.segment(0), Some(unit_x_segment()));
    }

    #[test]
    fn deserializing_an_invalid_geometry_fails() {
        let dangling = r#"{
            "nodes": [{"x": 0, "y": 0, "z": 0}],
            "segments": [{"a": 0, "b": 1, "width": 0.2, "height": 0.1, "sigma": 5.8e7}]
        }"#;
        let err = serde_json::from_str::<Geometry>(dangling).unwrap_err();
        assert!(err.to_string().contains("refers to node 1"), "{err}");

        let flat = r#"{
            "nodes": [{"x": 0, "y": 0, "z": 0}, {"x": 1, "y": 0, "z": 0}],
            "segments": [{"a": 0, "b": 1, "width": 0.0, "height": 0.1, "sigma": 5.8e7}]
        }"#;
        let err = serde_json::from_str::<Geometry>(flat).unwrap_err();
        assert!(err.to_string().contains("width must be positive"), "{err}");
    }

    #[test]
    fn segment_round_trips_through_json() {
        let s = unit_x_segment().with_width_dir([0.0, 1.0, 1.0]);
        let back: Segment = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
    }

    /// A misspelt key (`"widthdir"` for `"width_dir"`) must be a parse error,
    /// not silently accepted with the default orientation (#12).
    #[test]
    fn misspelt_segment_field_is_a_parse_error() {
        let json = r#"{
            "nodes": [{"x": 0, "y": 0, "z": 0}, {"x": 1, "y": 0, "z": 0}],
            "segments": [{
                "a": 0, "b": 1, "width": 0.2, "height": 0.1, "sigma": 5.8e7,
                "widthdir": [0.0, 0.0, 1.0]
            }]
        }"#;
        let err = serde_json::from_str::<Geometry>(json).unwrap_err();
        assert!(err.to_string().contains("widthdir"), "{err}");

        // Same check on a bare `Segment` and a bare `Node`.
        let bad_segment = r#"{
            "a": {"x": 0, "y": 0, "z": 0}, "b": {"x": 1, "y": 0, "z": 0},
            "width": 0.2, "height": 0.1, "sigma": 5.8e7, "widthdir": [0.0, 0.0, 1.0]
        }"#;
        assert!(serde_json::from_str::<Segment>(bad_segment).is_err());

        let bad_node = r#"{"x": 0, "y": 0, "z": 0, "w": 1}"#;
        assert!(serde_json::from_str::<Node>(bad_node).is_err());
    }
}
