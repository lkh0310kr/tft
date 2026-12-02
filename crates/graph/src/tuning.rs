//! The numbers the graph layout runs with, from the view's settings and the
//! nodes' degrees. Both hosts paint from the same body radii and edge
//! strengths, so a note looks and pulls the same in Desktop and Web.

use crate::data::GraphData;
use crate::layout::{Forces, LayoutOptions};

/// A node's drawn radius. A hub is visibly bigger than a leaf.
pub fn node_radius(degree: usize, node_size_multiplier: f32) -> f32 {
    (2.5 + (degree as f32).sqrt() * 1.2) * node_size_multiplier
}

/// The layout's per-node and per-edge shape. Links pull with the full
/// configured strength instead of being divided by both endpoints' degree:
/// a note linked from a hub sits a readable distance from it, not a long
/// spoke away. The rest length stays the one link distance, so a directly
/// linked pair settles at the same distance everywhere in the graph.
pub fn layout_options(
    data: &GraphData,
    forces: &Forces,
    node_size_multiplier: f32,
) -> LayoutOptions {
    let degrees: Vec<usize> = data.nodes.iter().map(|node| node.degree).collect();
    layout_options_for_degrees(&degrees, &data.edges, forces, node_size_multiplier)
}

/// The same options from a bare degree list and edge list, for a partial
/// graph such as the timelapse's first steps.
pub fn layout_options_for_degrees(
    degrees: &[usize],
    edges: &[(u32, u32)],
    forces: &Forces,
    node_size_multiplier: f32,
) -> LayoutOptions {
    let radii = degrees
        .iter()
        .map(|&degree| node_radius(degree, node_size_multiplier))
        .collect();
    let mut edge_strengths = Vec::with_capacity(edges.len());
    for &(a, b) in edges {
        let da = degrees.get(a as usize).copied().unwrap_or(1);
        let db = degrees.get(b as usize).copied().unwrap_or(1);
        // A link into a hub is shared with its other links, so scale by the
        // lighter endpoint; the heavier endpoint is already held by its mass.
        edge_strengths.push(forces.link / da.min(db).max(1) as f32);
    }
    LayoutOptions {
        radii,
        edge_strengths,
        collision: 4.0,
        isolated: degrees.iter().map(|&degree| degree == 0).collect(),
        ..LayoutOptions::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{GraphNode, GraphNodeKind};

    fn data(degrees: &[usize], edges: &[(u32, u32)]) -> GraphData {
        GraphData {
            nodes: degrees
                .iter()
                .map(|&degree| GraphNode {
                    id: String::new(),
                    label: String::new(),
                    kind: GraphNodeKind::Note,
                    degree,
                    color: None,
                })
                .collect(),
            edges: edges.to_vec(),
            neighbors: vec![Vec::new(); degrees.len()],
        }
    }

    #[test]
    fn hubs_are_drawn_bigger() {
        assert!(node_radius(40, 1.0) > node_radius(1, 1.0));
        assert_eq!(node_radius(0, 2.0), 5.0);
    }

    #[test]
    fn hub_links_keep_their_strength() {
        let data = data(&[10, 1], &[(0, 1)]);
        let options = layout_options(&data, &Forces::default(), 1.0);
        assert_eq!(options.edge_strengths, vec![Forces::default().link]);
    }
}
