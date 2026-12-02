use super::*;

pub(super) fn build_web_graph(
    vault: &VaultData,
    documents: &[SearchDocument],
    excluded: &tft_search::ExcludeFilters,
    config: &tft_formats::config::GraphConfig,
    scope: Option<&str>,
    local: Option<&str>,
    local_options: WebLocalGraphOptions,
) -> (tft_graph::GraphData, tft_graph::Layout) {
    let cache = tft_cache::MetadataCache::new(
        vault_resolver(vault),
        documents
            .iter()
            .map(|document| (document.path.clone(), document.metadata.clone())),
    );
    let data = tft_graph::build_graph(
        vault,
        &cache,
        excluded,
        config,
        if local.is_some() { None } else { scope },
        local,
        tft_graph::LocalGraphOptions {
            jumps: local_options.jumps,
            backlinks: local_options.backlinks,
            forelinks: local_options.forelinks,
            interlinks: local_options.interlinks,
        },
    );
    let defaults = tft_graph::Forces::default();
    let forces = tft_graph::Forces {
        center: config.center_strength.unwrap_or(defaults.center),
        repel: config.repel_strength.unwrap_or(defaults.repel),
        link: config.link_strength.unwrap_or(defaults.link),
        link_distance: config.link_distance.unwrap_or(defaults.link_distance),
    };
    let node_size = config.node_size_multiplier.unwrap_or(1.0);
    let options = tft_graph::layout_options(&data, &forces, node_size);
    let mut layout =
        tft_graph::Layout::configured(data.nodes.len(), data.edges.clone(), forces, options);
    for (body, node) in layout.bodies.iter_mut().zip(&data.nodes) {
        body.mass = 1.0 + (node.degree as f32).sqrt() * 0.5;
    }
    (data, layout)
}

/// How a layout's world coordinates map into the pane: bodies are fitted to
/// the pane, then the user's zoom and pan are applied.
struct GraphTransform {
    center: Point<Pixels>,
    center_x: f32,
    center_y: f32,
    fit: f32,
    offset: (f32, f32),
}

impl GraphTransform {
    fn for_bodies(
        bodies: &[tft_graph::Body],
        bounds: Bounds<Pixels>,
        zoom: f32,
        offset: (f32, f32),
    ) -> Option<Self> {
        if bodies.is_empty() {
            return None;
        }
        let (min_x, max_x, min_y, max_y) = bodies.iter().fold(
            (
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
            ),
            |(min_x, max_x, min_y, max_y), body| {
                (
                    min_x.min(body.x),
                    max_x.max(body.x),
                    min_y.min(body.y),
                    max_y.max(body.y),
                )
            },
        );
        let span = (max_x - min_x).max(max_y - min_y).max(1.0);
        let fit = (bounds.size.width.as_f32().min(bounds.size.height.as_f32()) * 0.82 / span)
            .clamp(0.01, 8.0)
            * zoom;
        Some(Self {
            center: bounds.center(),
            center_x: (min_x + max_x) * 0.5,
            center_y: (min_y + max_y) * 0.5,
            fit,
            offset,
        })
    }

    fn screen(&self, x: f32, y: f32) -> Point<Pixels> {
        point(
            self.center.x + px((x - self.center_x) * self.fit + self.offset.0),
            self.center.y + px((y - self.center_y) * self.fit + self.offset.1),
        )
    }
}

pub(super) fn graph_screen_positions(
    bodies: &[tft_graph::Body],
    bounds: Bounds<Pixels>,
    zoom: f32,
    offset: (f32, f32),
) -> Vec<Point<Pixels>> {
    let Some(transform) = GraphTransform::for_bodies(bodies, bounds, zoom, offset) else {
        return Vec::new();
    };
    bodies
        .iter()
        .map(|body| transform.screen(body.x, body.y))
        .collect()
}

/// A world-space circle (the boundary around the connected graph) as its
/// screen centre and pixel radius, using the same fit as the nodes.
pub(super) fn graph_boundary_on_screen(
    x: f32,
    y: f32,
    radius: f32,
    bodies: &[tft_graph::Body],
    bounds: Bounds<Pixels>,
    zoom: f32,
    offset: (f32, f32),
) -> Option<(Point<Pixels>, f32)> {
    let transform = GraphTransform::for_bodies(bodies, bounds, zoom, offset)?;
    Some((transform.screen(x, y), radius * transform.fit))
}
