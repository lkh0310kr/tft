//! Force-directed layout for the graph view.
//!
//! Nodes repel each other (Barnes-Hut approximation over a quadtree so a
//! 20k-note vault stays interactive), linked nodes attract along their
//! edges, and everything is pulled weakly toward the origin. The forces and
//! their default strengths follow the graph document: `centerStrength`,
//! `repelStrength`, `linkStrength`, `linkDistance`.
//!
//! There are no cluster anchors: folders do not shape the layout. A graph
//! document narrows the vault with its `scope` instead.

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Forces {
    pub center: f32,
    pub repel: f32,
    pub link: f32,
    pub link_distance: f32,
}

impl Default for Forces {
    fn default() -> Forces {
        Forces {
            center: 0.5,
            repel: 10.0,
            link: 1.0,
            link_distance: 250.0,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Body {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    /// Node radius weight: larger nodes repel more and move less.
    pub mass: f32,
    pub pinned: bool,
    /// Collision radius in layout units; 0 when the caller has no sizes.
    pub radius: f32,
    /// No links at all. Such a node takes no part in the simulation and is
    /// parked outside the boundary ring, around the connected graph.
    pub isolated: bool,
}

/// Optional shape for a layout: per-node radii and per-edge
/// distances/strengths. Empty vectors keep the plain force graph.
#[derive(Debug, Clone, Default)]
pub struct LayoutOptions {
    /// Collision radius per body.
    pub radii: Vec<f32>,
    /// Per-edge rest length; falls back to `Forces::link_distance`.
    pub edge_lengths: Vec<f32>,
    /// Per-edge strength; falls back to `Forces::link`.
    pub edge_strengths: Vec<f32>,
    /// Extra gap kept between node circles; 0 disables collision.
    pub collision: f32,
    /// True for a body with no links; it is placed in the outer halo.
    pub isolated: Vec<bool>,
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub bodies: Vec<Body>,
    /// Pairs of body indexes.
    pub edges: Vec<(u32, u32)>,
    pub forces: Forces,
    /// Simulated annealing temperature; the layout stops when it cools.
    pub alpha: f32,
    pub iterations: u32,
    pub collision: f32,
    /// Per-edge rest length/strength, aligned with `edges`; empty uses `forces`.
    pub edge_lengths: Vec<f32>,
    pub edge_strengths: Vec<f32>,
    /// Centre and radius of the boundary ring around the connected graph.
    /// `None` when there are no isolated nodes to separate (or nothing is
    /// connected).
    pub boundary: Option<(f32, f32, f32)>,
}

const ALPHA_MIN: f32 = 0.001;
const ALPHA_DECAY: f32 = 0.0228;
const VELOCITY_DECAY: f32 = 0.6;
const SPEED_CAP: f32 = 40.0;
const THETA: f32 = 0.9;
const GOLDEN_ANGLE: f32 = 2.399_963;

impl Layout {
    /// Places `n` nodes on a spiral so the first steps are not degenerate.
    pub fn new(n: usize, edges: Vec<(u32, u32)>, forces: Forces) -> Layout {
        Self::configured(n, edges, forces, LayoutOptions::default())
    }

    /// Like [`Layout::new`], with collision radii and degree-aware edges.
    pub fn configured(
        n: usize,
        edges: Vec<(u32, u32)>,
        forces: Forces,
        options: LayoutOptions,
    ) -> Layout {
        let mut bodies = Vec::with_capacity(n);
        for i in 0..n {
            let radius = options.radii.get(i).copied().unwrap_or(0.8);
            let angle = i as f32 * GOLDEN_ANGLE;
            let ring = 12.0 * (i as f32).sqrt();
            let (x, y) = (ring * angle.cos(), ring * angle.sin());
            bodies.push(Body {
                x,
                y,
                vx: 0.0,
                vy: 0.0,
                // Callers set mass from degree after this; a plain layout
                // keeps unit mass so link and repulsion stay balanced.
                mass: 1.0,
                pinned: false,
                radius,
                isolated: options.isolated.get(i).copied().unwrap_or(false),
            });
        }
        let mut layout = Layout {
            bodies,
            edges,
            forces,
            alpha: 1.0,
            iterations: 0,
            collision: options.collision,
            edge_lengths: options.edge_lengths,
            edge_strengths: options.edge_strengths,
            boundary: None,
        };
        layout.place_isolated();
        layout
    }

    pub fn is_settled(&self) -> bool {
        self.alpha < ALPHA_MIN
    }

    /// Reheats after the user drags a node or changes a setting.
    pub fn reheat(&mut self) {
        self.alpha = self.alpha.max(0.3);
    }

    /// One simulation step.
    pub fn step(&mut self) {
        if self.is_settled() || self.bodies.is_empty() {
            return;
        }
        let n = self.bodies.len();
        let alpha = self.alpha;
        let f = self.forces;

        // Repulsion through a quadtree.
        let tree = QuadTree::build(&self.bodies);
        let mut fx = vec![0.0f32; n];
        let mut fy = vec![0.0f32; n];
        for i in 0..n {
            if self.bodies[i].isolated {
                continue;
            }
            let b = &self.bodies[i];
            tree.apply(b.x, b.y, i, f.repel * 1500.0, &mut fx[i], &mut fy[i]);
        }
        // Attraction along edges. A well-connected hub pulls its neighbours
        // in shorter than a leaf does, and the per-edge strength can be
        // softened by degree; both come from the caller.
        for (ix, &(a, b)) in self.edges.iter().enumerate() {
            let (a, b) = (a as usize, b as usize);
            if a == b || a >= n || b >= n || self.bodies[a].isolated || self.bodies[b].isolated {
                continue;
            }
            let dx = self.bodies[b].x - self.bodies[a].x;
            let dy = self.bodies[b].y - self.bodies[a].y;
            let dist = (dx * dx + dy * dy).sqrt().max(1.0);
            let rest = self
                .edge_lengths
                .get(ix)
                .copied()
                .unwrap_or(f.link_distance);
            let strength = self.edge_strengths.get(ix).copied().unwrap_or(f.link) * 0.3;
            let pull = (dist - rest) / dist * strength;
            fx[a] += dx * pull;
            fy[a] += dy * pull;
            fx[b] -= dx * pull;
            fy[b] -= dy * pull;
        }
        // Centering: weak, so a large graph spreads out and the view fits it.
        // A hub sits where its links balance, which is the middle of its own
        // star, not at a folder anchor.
        for (i, b) in self.bodies.iter().enumerate() {
            if b.isolated {
                continue;
            }
            fx[i] -= b.x * f.center * 0.002;
            fy[i] -= b.y * f.center * 0.002;
        }
        for (i, b) in self.bodies.iter_mut().enumerate() {
            if b.isolated {
                b.vx = 0.0;
                b.vy = 0.0;
                continue;
            }
            if b.pinned {
                b.vx = 0.0;
                b.vy = 0.0;
                continue;
            }
            let inv = 1.0 / b.mass.max(0.1);
            b.vx = (b.vx + fx[i] * inv * alpha) * VELOCITY_DECAY;
            b.vy = (b.vy + fy[i] * inv * alpha) * VELOCITY_DECAY;
            let speed = (b.vx * b.vx + b.vy * b.vy).sqrt();
            if speed > SPEED_CAP {
                b.vx *= SPEED_CAP / speed;
                b.vy *= SPEED_CAP / speed;
            }
            b.x += b.vx;
            b.y += b.vy;
        }
        resolve_collisions(&mut self.bodies, self.collision);
        self.place_isolated();
        self.alpha += (0.0 - self.alpha) * ALPHA_DECAY;
        self.iterations += 1;
    }

    /// Parks every unlinked body outside a ring that encloses the connected
    /// graph. The ring's radius is measured from the connected bodies' centre,
    /// so it follows the graph as it relaxes. The unlinked nodes fill a
    /// sunflower halo just beyond it: outward, never inside, which keeps the
    /// two kinds of node visually apart without hiding either.
    fn place_isolated(&mut self) {
        let has_isolated = self.bodies.iter().any(|b| b.isolated);
        if !has_isolated {
            self.boundary = None;
            return;
        }
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        let mut connected = false;
        for b in &self.bodies {
            if b.isolated {
                continue;
            }
            connected = true;
            min_x = min_x.min(b.x);
            min_y = min_y.min(b.y);
            max_x = max_x.max(b.x);
            max_y = max_y.max(b.y);
        }
        if !connected {
            // Nothing to separate from: the isolated nodes are the graph.
            self.boundary = None;
            let mut k = 0usize;
            for body in self.bodies.iter_mut().filter(|b| b.isolated) {
                let angle = k as f32 * GOLDEN_ANGLE;
                let radius = 12.0 * (k as f32 + 0.5).sqrt();
                body.x = radius * angle.cos();
                body.y = radius * angle.sin();
                k += 1;
            }
            return;
        }
        let cx = (min_x + max_x) * 0.5;
        let cy = (min_y + max_y) * 0.5;
        let radius = self
            .bodies
            .iter()
            .filter(|b| !b.isolated)
            .map(|b| ((b.x - cx).powi(2) + (b.y - cy).powi(2)).sqrt() + b.radius)
            .fold(10.0f32, f32::max);
        self.boundary = Some((cx, cy, radius));
        let spacing = self
            .bodies
            .iter()
            .filter(|b| b.isolated)
            .map(|b| 2.0 * b.radius + self.collision)
            .fold(7.0f32, f32::max);
        let start = radius + spacing;
        let mut k = 0usize;
        for body in self.bodies.iter_mut().filter(|b| b.isolated) {
            let angle = k as f32 * GOLDEN_ANGLE;
            let r = start + spacing * (k as f32).sqrt();
            body.x = cx + r * angle.cos();
            body.y = cy + r * angle.sin();
            k += 1;
        }
    }

    /// Bounding box of all bodies: `(min_x, min_y, max_x, max_y)`.
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        let mut out = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for b in &self.bodies {
            out.0 = out.0.min(b.x);
            out.1 = out.1.min(b.y);
            out.2 = out.2.max(b.x);
            out.3 = out.3.max(b.y);
        }
        if self.bodies.is_empty() {
            (0.0, 0.0, 0.0, 0.0)
        } else {
            out
        }
    }
}

/// Pushes overlapping circles apart on a uniform grid. Pinned bodies stay
/// put and their neighbours take the whole correction.
fn resolve_collisions(bodies: &mut [Body], padding: f32) {
    if padding <= 0.0 || bodies.len() < 2 {
        return;
    }
    let cell = bodies
        .iter()
        .map(|body| 2.0 * (body.radius + padding))
        .fold(1.0f32, f32::max)
        .max(1.0);
    let cell_of = |body: &Body| {
        (
            (body.x / cell).floor() as i32,
            (body.y / cell).floor() as i32,
        )
    };
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (ix, body) in bodies.iter().enumerate() {
        // The outer halo spaces itself; keeping it out also stops it from
        // pushing the connected graph around.
        if body.isolated {
            continue;
        }
        grid.entry(cell_of(body)).or_default().push(ix);
    }
    let keys: Vec<(i32, i32)> = grid.keys().copied().collect();
    for (cx, cy) in keys {
        let Some(here) = grid.get(&(cx, cy)) else {
            continue;
        };
        for dx in -1..=1 {
            for dy in -1..=1 {
                let neighbour = (cx + dx, cy + dy);
                // Each pair of cells is visited once; the same cell is
                // handled by `i < j` below.
                if neighbour < (cx, cy) {
                    continue;
                }
                let Some(other) = grid.get(&neighbour) else {
                    continue;
                };
                for &i in here {
                    for &j in other {
                        if i >= j {
                            continue;
                        }
                        let (lo, hi) = (i.min(j), i.max(j));
                        let (left, right) = bodies.split_at_mut(hi);
                        let a = &mut left[lo];
                        let b = &mut right[0];
                        let (ra, rb) = (a.radius + padding * 0.5, b.radius + padding * 0.5);
                        let dx = a.x - b.x;
                        let dy = a.y - b.y;
                        let d2 = dx * dx + dy * dy;
                        let want = ra + rb;
                        if d2 >= want * want || d2 <= 1e-6 {
                            continue;
                        }
                        let d = d2.sqrt();
                        let overlap = want - d;
                        let nx = dx / d;
                        let ny = dy / d;
                        let (wa, wb) = match (a.pinned, b.pinned) {
                            (true, true) => continue,
                            (true, false) => (0.0, 1.0),
                            (false, true) => (1.0, 0.0),
                            (false, false) => (1.0, 1.0),
                        };
                        let total = wa + wb;
                        a.x += nx * overlap * wa / total;
                        a.y += ny * overlap * wa / total;
                        b.x -= nx * overlap * wb / total;
                        b.y -= ny * overlap * wb / total;
                    }
                }
            }
        }
    }
}

struct Node {
    /// Center of mass.
    cx: f32,
    cy: f32,
    mass: f32,
    /// Square cell: top-left corner and side.
    x: f32,
    y: f32,
    side: f32,
    /// Body index when the cell holds exactly one body.
    body: Option<usize>,
    children: Option<[usize; 4]>,
}

struct QuadTree {
    nodes: Vec<Node>,
}

impl QuadTree {
    fn build(bodies: &[Body]) -> QuadTree {
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        for b in bodies.iter().filter(|b| !b.isolated) {
            min_x = min_x.min(b.x);
            min_y = min_y.min(b.y);
            max_x = max_x.max(b.x);
            max_y = max_y.max(b.y);
        }
        if min_x == f32::MAX {
            min_x = 0.0;
            min_y = 0.0;
            max_x = 0.0;
            max_y = 0.0;
        }
        let side = (max_x - min_x).max(max_y - min_y).max(1.0) + 1.0;
        let mut tree = QuadTree {
            nodes: vec![Node {
                cx: 0.0,
                cy: 0.0,
                mass: 0.0,
                x: min_x - 0.5,
                y: min_y - 0.5,
                side,
                body: None,
                children: None,
            }],
        };
        for (i, b) in bodies.iter().enumerate() {
            if b.isolated {
                continue;
            }
            tree.insert(0, i, b, bodies, 0);
        }
        tree
    }

    fn insert(&mut self, node: usize, ix: usize, b: &Body, bodies: &[Body], depth: usize) {
        // Accumulate center of mass on the way down.
        {
            let n = &mut self.nodes[node];
            let total = n.mass + b.mass;
            n.cx = (n.cx * n.mass + b.x * b.mass) / total;
            n.cy = (n.cy * n.mass + b.y * b.mass) / total;
            n.mass = total;
        }
        if self.nodes[node].children.is_none() {
            match self.nodes[node].body {
                None => {
                    self.nodes[node].body = Some(ix);
                    return;
                }
                Some(other) if depth > 24 => {
                    // Coincident points: keep the cell as a leaf with merged mass.
                    let _ = other;
                    return;
                }
                Some(other) => {
                    self.subdivide(node);
                    let ob = &bodies[other];
                    let q = self.quadrant(node, ob.x, ob.y);
                    let child = self.nodes[node].children.unwrap()[q];
                    self.nodes[node].body = None;
                    self.insert(child, other, ob, bodies, depth + 1);
                }
            }
        }
        let q = self.quadrant(node, b.x, b.y);
        let child = self.nodes[node].children.unwrap()[q];
        self.insert(child, ix, b, bodies, depth + 1);
    }

    fn subdivide(&mut self, node: usize) {
        let (x, y, half) = {
            let n = &self.nodes[node];
            (n.x, n.y, n.side / 2.0)
        };
        let mut ids = [0usize; 4];
        for (q, id) in ids.iter_mut().enumerate() {
            let (ox, oy) = match q {
                0 => (0.0, 0.0),
                1 => (half, 0.0),
                2 => (0.0, half),
                _ => (half, half),
            };
            *id = self.nodes.len();
            self.nodes.push(Node {
                cx: 0.0,
                cy: 0.0,
                mass: 0.0,
                x: x + ox,
                y: y + oy,
                side: half,
                body: None,
                children: None,
            });
        }
        self.nodes[node].children = Some(ids);
    }

    fn quadrant(&self, node: usize, px: f32, py: f32) -> usize {
        let n = &self.nodes[node];
        let half = n.side / 2.0;
        let right = px >= n.x + half;
        let down = py >= n.y + half;
        match (right, down) {
            (false, false) => 0,
            (true, false) => 1,
            (false, true) => 2,
            (true, true) => 3,
        }
    }

    fn apply(&self, px: f32, py: f32, me: usize, strength: f32, fx: &mut f32, fy: &mut f32) {
        let mut stack = vec![0usize];
        while let Some(id) = stack.pop() {
            let n = &self.nodes[id];
            if n.mass == 0.0 {
                continue;
            }
            let mut dx = px - n.cx;
            let mut dy = py - n.cy;
            if dx == 0.0 && dy == 0.0 {
                // Coincident points: nudge apart deterministically.
                dx = 0.01 * ((me % 7) as f32 + 1.0);
                dy = 0.01 * ((me % 5) as f32 + 1.0);
            }
            let d2 = dx * dx + dy * dy;
            let far = n.side * n.side < THETA * THETA * d2;
            match (&n.children, n.body) {
                (None, Some(b)) if b == me => continue,
                (Some(children), _) if !far => stack.extend(children.iter().copied()),
                _ => {
                    let d2 = d2.max(25.0);
                    let force = strength * n.mass / d2;
                    let d = d2.sqrt();
                    *fx += dx / d * force;
                    *fy += dy / d * force;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dist(a: &Body, b: &Body) -> f32 {
        ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
    }

    #[test]
    fn isolated_bodies_sit_outside_the_boundary() {
        let layout = Layout::configured(
            5,
            vec![(0, 1), (1, 2)],
            Forces::default(),
            LayoutOptions {
                radii: vec![1.0; 5],
                isolated: vec![false, false, false, false, true],
                collision: 2.0,
                ..LayoutOptions::default()
            },
        );
        let (cx, cy, radius) = layout
            .boundary
            .expect("a boundary around the connected nodes");
        let lone = &layout.bodies[4];
        let distance = ((lone.x - cx).powi(2) + (lone.y - cy).powi(2)).sqrt();
        assert!(distance > radius, "lone {distance} boundary {radius}");
        for body in &layout.bodies[..4] {
            let distance = ((body.x - cx).powi(2) + (body.y - cy).powi(2)).sqrt();
            assert!(distance <= radius, "connected {distance} boundary {radius}");
        }
    }

    #[test]
    fn isolated_bodies_do_not_move_the_connected_graph() {
        let forces = Forces::default();
        let mut plain = Layout::configured(
            2,
            vec![(0, 1)],
            forces,
            LayoutOptions {
                radii: vec![1.0; 2],
                collision: 2.0,
                ..LayoutOptions::default()
            },
        );
        let mut with_lone = Layout::configured(
            3,
            vec![(0, 1)],
            forces,
            LayoutOptions {
                radii: vec![1.0; 3],
                isolated: vec![false, false, true],
                collision: 2.0,
                ..LayoutOptions::default()
            },
        );
        for _ in 0..200 {
            plain.step();
            with_lone.step();
        }
        for i in 0..2 {
            assert!((plain.bodies[i].x - with_lone.bodies[i].x).abs() < 0.001);
            assert!((plain.bodies[i].y - with_lone.bodies[i].y).abs() < 0.001);
        }
    }

    #[test]
    fn collision_pushes_overlapping_nodes_apart() {
        let forces = Forces {
            center: 0.0,
            repel: 0.0,
            link: 0.0,
            ..Forces::default()
        };
        let mut layout = Layout::new(2, Vec::new(), forces);
        layout.bodies[0].x = 0.0;
        layout.bodies[0].y = 0.0;
        layout.bodies[0].radius = 10.0;
        layout.bodies[1].x = 1.0;
        layout.bodies[1].y = 0.0;
        layout.bodies[1].radius = 10.0;
        layout.collision = 2.0;
        layout.step();
        assert!(dist(&layout.bodies[0], &layout.bodies[1]) > 15.0);
    }

    #[test]
    fn linked_nodes_end_closer_than_unlinked_ones() {
        let forces = Forces {
            link_distance: 80.0,
            ..Forces::default()
        };
        let mut layout = Layout::new(4, vec![(0, 1), (2, 3)], forces);
        for _ in 0..400 {
            layout.step();
        }
        assert!(layout.is_settled());
        let linked = dist(&layout.bodies[0], &layout.bodies[1]);
        let unlinked = dist(&layout.bodies[0], &layout.bodies[2]);
        assert!(linked < unlinked, "linked {linked} unlinked {unlinked}");
        assert!(layout
            .bodies
            .iter()
            .all(|b| b.x.is_finite() && b.y.is_finite()));
    }

    #[test]
    fn coincident_and_pinned_bodies_are_stable() {
        let mut layout = Layout::new(3, vec![(0, 1)], Forces::default());
        layout.bodies[1].x = layout.bodies[0].x;
        layout.bodies[1].y = layout.bodies[0].y;
        layout.bodies[2].pinned = true;
        let (px, py) = (layout.bodies[2].x, layout.bodies[2].y);
        for _ in 0..100 {
            layout.step();
        }
        assert!(layout
            .bodies
            .iter()
            .all(|b| b.x.is_finite() && b.y.is_finite()));
        assert_eq!((layout.bodies[2].x, layout.bodies[2].y), (px, py));
        assert!(dist(&layout.bodies[0], &layout.bodies[1]) > 1.0);
    }

    #[test]
    fn large_graphs_step_quickly() {
        let n = 5000;
        let edges: Vec<(u32, u32)> = (1..n as u32).map(|i| (i, i / 2)).collect();
        let mut layout = Layout::new(n, edges, Forces::default());
        let started = std::time::Instant::now();
        for _ in 0..5 {
            layout.step();
        }
        assert!(started.elapsed().as_millis() < 2000);
        let (x0, y0, x1, y1) = layout.bounds();
        assert!(x1 > x0 && y1 > y0);
    }
}
