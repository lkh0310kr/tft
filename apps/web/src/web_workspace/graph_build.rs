use super::*;

pub(super) fn build_web_graph(
    vault: &VaultData,
    documents: &[SearchDocument],
    excluded: &tft_search::ExcludeFilters,
    config: &tft_formats::config::GraphConfig,
    local: Option<&str>,
    local_options: WebLocalGraphOptions,
) -> (
    tft_app::graph_data::GraphData,
    tft_app::graph_layout::Layout,
) {
    let cache = tft_cache::MetadataCache::new(
        vault_resolver(vault),
        documents
            .iter()
            .map(|document| (document.path.clone(), document.metadata.clone())),
    );
    let data = tft_app::graph_data::build_graph(
        vault,
        &cache,
        excluded,
        config,
        local,
        tft_app::graph_data::LocalGraphOptions {
            jumps: local_options.jumps,
            backlinks: local_options.backlinks,
            forelinks: local_options.forelinks,
            interlinks: local_options.interlinks,
        },
    );
    let defaults = tft_app::graph_layout::Forces::default();
    let mut layout = tft_app::graph_layout::Layout::new(
        data.nodes.len(),
        data.edges.clone(),
        tft_app::graph_layout::Forces {
            center: config.center_strength.unwrap_or(defaults.center),
            repel: config.repel_strength.unwrap_or(defaults.repel),
            link: config.link_strength.unwrap_or(defaults.link),
            link_distance: config.link_distance.unwrap_or(defaults.link_distance),
        },
    );
    for (body, node) in layout.bodies.iter_mut().zip(&data.nodes) {
        body.mass = 1.0 + (node.degree as f32).sqrt() * 0.5;
    }
    (data, layout)
}

pub(super) fn graph_screen_positions(
    bodies: &[tft_app::graph_layout::Body],
    bounds: Bounds<Pixels>,
    zoom: f32,
    offset: (f32, f32),
) -> Vec<Point<Pixels>> {
    if bodies.is_empty() {
        return Vec::new();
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
    let center_x = (min_x + max_x) * 0.5;
    let center_y = (min_y + max_y) * 0.5;
    let center = bounds.center();
    bodies
        .iter()
        .map(|body| {
            point(
                center.x + px((body.x - center_x) * fit + offset.0),
                center.y + px((body.y - center_y) * fit + offset.1),
            )
        })
        .collect()
}
