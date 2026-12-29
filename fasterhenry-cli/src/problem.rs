//! The JSON problem document: geometry, planes, ports, discretization, an optional
//! conductivity model, and the frequency sweep that [`crate::run`] needs —
//! independent of whether it was read from a `.inp` deck or a JSON document
//! directly.

use std::borrow::Cow;
use std::collections::HashMap;

use fasterhenry::coupling::Coupling;
use fasterhenry::geometry::{Geometry, NodeId};
use fasterhenry::mesh::{MeshError, Port};
use fasterhenry::plane::{GroundPlane, Hole, PlaneMesh};
use fasterhenry::solve::{Discretization, Subdivision};
use serde::{Deserialize, Serialize};

use crate::inp::Deck;
use crate::materials::{apply_conductivity, Conductivity, ConductivityReport};

/// A ground plane named by [`PlaneConnection::plane`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedPlane {
    /// Unique within a problem.
    pub name: String,
    /// The footprint, material and mesh specification, in SI units.
    #[serde(flatten)]
    pub plane: GroundPlane,
}

/// Connect every segment and port using a declared node to a plane.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaneConnection {
    /// Index in the document's geometry.
    pub node: NodeId,
    /// Name of the plane to connect to.
    pub plane: String,
    /// Zero-based patch index. Omit to attach at the node's coordinates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equipotential: Option<usize>,
}

/// A complete input to [`crate::run`]: geometry, ports, filament
/// discretization, and the frequency sweep, all in SI units (metres,
/// siemens/metre, hertz).
///
/// This is exactly the shape a JSON problem document deserializes to
/// (unknown fields are rejected, matching [`Geometry`]'s own strictness); a
/// `.inp` deck converts into one via [`From<Deck>`], with any ground
/// planes already meshed into its geometry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Problem {
    /// Nodes and segments.
    pub geometry: Geometry,
    /// Ground planes meshed after the declared nodes and segments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub planes: Vec<NamedPlane>,
    /// Declared nodes that alias a plane cell or equipotential.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plane_connections: Vec<PlaneConnection>,
    /// Ports at which the impedance is extracted, in the order of the rows
    /// and columns of the result.
    pub ports: Vec<Port>,
    /// How each segment is cut into filaments.
    pub discretization: Discretization,
    /// Which conductor groups are magnetically coupled. Absent — the default
    /// — couples every pair, so an older document reads unchanged.
    #[serde(default, skip_serializing_if = "Coupling::is_trivial")]
    pub coupling: Coupling,
    /// The opt-in temperature- and size-effect model that replaces assigned
    /// segments' σ with an effective one ([`materials`](crate::materials)).
    /// Absent — the default, and always for a deck — every segment solves
    /// with the σ it declares, and the key is left out when the problem is
    /// serialized again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conductivity: Option<Conductivity>,
    /// The frequency sweep, in hertz.
    pub frequencies_hz: Vec<f64>,
}

impl From<Deck> for Problem {
    fn from(deck: Deck) -> Self {
        Self {
            geometry: deck.geometry,
            planes: vec![],
            plane_connections: vec![],
            ports: deck.ports,
            discretization: deck.discretization,
            coupling: deck.coupling,
            conductivity: None,
            frequencies_hz: deck.frequencies,
        }
    }
}

impl Problem {
    /// Resolves conductivity on the declared segments, then meshes the planes.
    /// The returned problem can be counted and assembled directly, with no
    /// model or planes left to apply again. Plain problems are borrowed.
    pub fn resolved(&self) -> Result<(Cow<'_, Self>, Option<ConductivityReport>), String> {
        let mut problem = Cow::Borrowed(self);
        let report = if self.conductivity.is_some() {
            apply_conductivity(problem.to_mut())?
        } else {
            None
        };
        if !self.planes.is_empty() || !self.plane_connections.is_empty() {
            problem.to_mut().expand_planes()?;
        }
        Ok((problem, report))
    }

    /// The number of filaments [`Problem::resolved`]'s result discretizes
    /// to, without building the planes' nodes and bars, so that a caller
    /// with a filament budget can refuse a problem before allocating them.
    pub fn resolved_filament_count(&self) -> Result<usize, String> {
        let mut problem = Cow::Borrowed(self);
        if self.conductivity.is_some() {
            // Effective σ can change a skin-depth grid.
            apply_conductivity(problem.to_mut())?;
        }
        let declared = problem
            .discretization
            .filament_count(&problem.geometry)
            .map_err(|e| e.to_string())?;
        // Each plane bar is one filament.
        let bars: usize = self
            .planes
            .iter()
            .zip(checked_meshes(&self.planes)?)
            .map(|(named, mesh)| named.plane.live_bars(&mesh))
            .sum();
        Ok(declared.saturating_add(bars))
    }

    fn expand_planes(&mut self) -> Result<(), String> {
        let declared = self.geometry.segment_count();
        self.coupling
            .check_segment_count(declared)
            .map_err(|e| e.to_string())?;
        let mut connections = HashMap::new();
        for plane in &self.planes {
            if plane.name.trim().is_empty() {
                return Err("plane name cannot be empty".into());
            }
            if connections.insert(&plane.name, Vec::new()).is_some() {
                return Err(format!("duplicate plane name '{}'", plane.name));
            }
        }
        for connection in &self.plane_connections {
            connections
                .get_mut(&connection.plane)
                .ok_or_else(|| format!("unknown plane '{}'", connection.plane))?
                .push(connection);
        }

        // Keep declared indices stable. Only explicit connections redirect
        // endpoints, and a raw port index cannot address a generated node.
        let mut nodes: Vec<_> = (0..self.geometry.nodes().len()).map(NodeId).collect();
        let mut geometry = self.geometry.clone();
        // Every plane is checked before any of them is built.
        let meshes = checked_meshes(&self.planes)?;
        for (NamedPlane { name, plane }, mesh) in self.planes.iter().zip(meshes) {
            let centres = plane
                .build_into(&mut geometry)
                .map_err(|e| format!("plane '{name}': {e}"))?;
            for connection in &connections[name] {
                let id = connection.node;
                let node = self
                    .geometry
                    .node(id)
                    .ok_or_else(|| format!("plane '{name}': unknown declared node {}", id.0))?;
                if nodes[id.0] != id {
                    return Err(format!("node {} has multiple plane connections", id.0));
                }
                nodes[id.0] = connection
                    .attach(plane, &mesh, &centres, [node.x, node.y, node.z])
                    .map_err(|e| format!("plane '{name}', node {}: {e}", id.0))?;
            }
        }
        for (port, terminals) in self.ports.iter_mut().enumerate() {
            for id in [&mut terminals.positive, &mut terminals.negative] {
                *id = *nodes.get(id.0).ok_or_else(|| {
                    MeshError::UnknownPortNode {
                        port,
                        node: id.0,
                        node_count: nodes.len(),
                    }
                    .to_string()
                })?;
            }
        }
        self.discretization = self
            .discretization
            .with_appended_segments(
                &self.geometry,
                geometry.segment_count() - declared,
                Subdivision::SINGLE,
            )
            .map_err(|e| e.to_string())?;
        if !self.plane_connections.is_empty() {
            let mut segments = geometry.segment_defs().to_vec();
            for segment in &mut segments[..declared] {
                segment.a = nodes[segment.a.0];
                segment.b = nodes[segment.b.0];
            }
            // A tie follows its nodes to the plane nodes they were connected
            // to; one whose ends now share a node is that node already.
            let ties: Vec<[NodeId; 2]> = geometry
                .ties()
                .iter()
                .filter_map(|&[a, b]| {
                    let (a, b) = (nodes[a.0], nodes[b.0]);
                    (a != b).then_some([a, b])
                })
                .collect();
            // Snapping can collapse a segment or invalidate its width direction.
            geometry = Geometry::from_parts_with_ties(geometry.nodes().to_vec(), segments, ties)
                .map_err(|e| format!("after connecting to a plane: {e}"))?;
        }
        self.geometry = geometry;
        self.planes.clear();
        self.plane_connections.clear();
        Ok(())
    }
}

// A small JSON input can request an arbitrarily large tensor product, so the
// cells of all planes together are limited. This bounds what meshing and
// expanding the planes allocates, not what solving the result takes: a
// caller with a memory budget checks `resolved_filament_count` first.
const MAX_CELLS: usize = 1_000_000;

fn checked_meshes(planes: &[NamedPlane]) -> Result<Vec<PlaneMesh>, String> {
    let mut total = 0;
    planes
        .iter()
        .map(|NamedPlane { name, plane }| {
            let mesh = checked_mesh(plane).map_err(|e| format!("plane '{name}': {e}"))?;
            // Each term is at most MAX_CELLS, so the sum cannot overflow.
            total += mesh.nx() * mesh.ny();
            if total > MAX_CELLS {
                return Err(format!(
                    "plane '{name}': the planes up to this one have {total} cells, exceeding the \
                     {MAX_CELLS} cell limit for all planes together"
                ));
            }
            Ok(mesh)
        })
        .collect()
}

// Bounds one plane's edge allocation and then its refined grid.
fn checked_mesh(plane: &GroundPlane) -> Result<PlaneMesh, String> {
    let check = |nx: usize, ny: usize| {
        if nx.saturating_mul(ny) > MAX_CELLS {
            return Err(format!(
                "{nx} by {ny} mesh exceeds the {MAX_CELLS} cell limit"
            ));
        }
        Ok(())
    };
    check(plane.nx, plane.ny)?;
    if plane.thickness <= 0.0 || plane.sigma <= 0.0 {
        return Err("thickness and sigma must be positive".into());
    }
    for hole in &plane.holes {
        if matches!(hole, Hole::Circle { radius, .. } if *radius < 0.0) {
            return Err("circle hole radius must be nonnegative".into());
        }
    }
    let mesh = plane.mesh().map_err(|e| e.to_string())?;
    check(mesh.nx(), mesh.ny())?;
    Ok(mesh)
}

impl PlaneConnection {
    fn attach(
        &self,
        plane: &GroundPlane,
        mesh: &PlaneMesh,
        centres: &[Vec<Option<NodeId>>],
        point: [f64; 3],
    ) -> Result<NodeId, String> {
        if let Some(index) = self.equipotential {
            if index >= plane.equipotentials.len() {
                return Err(format!("equipotential index {index} is out of range"));
            }
            return plane
                .equipotential_node(centres, index)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("equipotential {index} covers no live cell"));
        }
        if !plane.contains(point, 0.0) {
            return Err(format!(
                "point {point:?} outside the plane footprint or thickness"
            ));
        }
        // attach alone snaps across holes. On a shared edge any adjacent
        // live cell suffices, then the deck's nearest-centre rule applies.
        let live = centres
            .iter()
            .zip(mesh.x_edges().windows(2))
            .any(|(column, x)| {
                x[0] <= point[0]
                    && point[0] <= x[1]
                    && column
                        .iter()
                        .zip(mesh.y_edges().windows(2))
                        .any(|(node, y)| node.is_some() && y[0] <= point[1] && point[1] <= y[1])
            });
        if !live {
            return Err(format!("point {point:?} lies in a removed cell"));
        }
        plane.attach(centres, point).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use fasterhenry::geometry::{Node, NodeId, SegmentDef};
    use fasterhenry::solve::Subdivision;

    use super::*;

    fn sample() -> Problem {
        Problem {
            planes: vec![],
            plane_connections: vec![],
            geometry: Geometry::from_parts(
                vec![Node::new(0.0, 0.0, 0.0), Node::new(1e-3, 0.0, 0.0)],
                vec![SegmentDef::new(NodeId(0), NodeId(1), 1e-4, 3.5e-5, 5.8e7)],
            )
            .unwrap(),
            ports: vec![Port::new(NodeId(0), NodeId(1)).named("trace")],
            discretization: Discretization::Uniform(Subdivision::new(3, 2)),
            coupling: Coupling::all_pairs(),
            conductivity: None,
            frequencies_hz: vec![0.0, 1e6],
        }
    }

    #[test]
    fn round_trips_through_json() {
        let problem = sample();
        let text = serde_json::to_string(&problem).unwrap();
        let parsed: Problem = serde_json::from_str(&text).unwrap();
        assert_eq!(problem, parsed);
    }

    /// A truncating coupling survives the document; the default one is left
    /// out of it entirely, so documents written before the knob existed read
    /// back identically.
    #[test]
    fn coupling_round_trips_and_the_default_is_omitted() {
        let text = serde_json::to_string(&sample()).unwrap();
        assert!(!text.contains("coupling"), "{text}");
        assert!(
            !text.contains("planes") && !text.contains("plane_connections"),
            "{text}"
        );

        let mut problem = sample();
        problem.coupling = Coupling::truncated(vec!["board".to_owned()]);
        let text = serde_json::to_string(&problem).unwrap();
        assert!(text.contains("coupling"), "{text}");
        assert_eq!(serde_json::from_str::<Problem>(&text).unwrap(), problem);
    }

    fn plane_problem() -> Problem {
        serde_json::from_str(include_str!("../tests/data/plane.json")).unwrap()
    }

    #[test]
    fn filament_count_is_known_before_expansion() {
        let mut problem = plane_problem();
        problem.planes[0].plane.equipotentials =
            serde_json::from_value(serde_json::json!([{"lo": [0, 0], "hi": [0.005, 0.003]}]))
                .unwrap();
        problem.discretization = Discretization::Uniform(Subdivision::new(3, 2));
        let (resolved, _) = problem.resolved().unwrap();
        assert_eq!(
            problem.resolved_filament_count().unwrap(),
            resolved
                .discretization
                .filament_count(&resolved.geometry)
                .unwrap()
        );
    }

    #[test]
    fn cell_limit_covers_all_planes_together() {
        let mut problem = plane_problem();
        problem.planes[0].plane.nx = 800;
        problem.planes[0].plane.ny = 800;
        // The contact band would otherwise coarsen the requested grid.
        problem.planes[0].plane.contacts.clear();
        let mut second = problem.planes[0].clone();
        second.name = "second".into();
        problem.planes.push(second);
        for error in [
            problem.resolved().unwrap_err(),
            problem.resolved_filament_count().unwrap_err(),
        ] {
            assert!(
                error.starts_with("plane 'second':") && error.contains("all planes together"),
                "{error}"
            );
        }
    }

    #[test]
    fn unknown_field_is_rejected() {
        let mut value: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&sample()).unwrap()).unwrap();
        value["typo"] = serde_json::json!(true);
        let error = serde_json::from_value::<Problem>(value).unwrap_err();
        assert!(error.to_string().contains("typo"));
    }
}
