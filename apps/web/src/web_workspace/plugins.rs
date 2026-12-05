//! Plugin manifests available to the Web host.
//!
//! Web uses the shared views from these plugins through its Drive-backed
//! workspace adapters. The other native plugin manifests are deliberately
//! omitted here; support decisions live at this host boundary.

use gpui::App;
use tft_plugin_api::{PaneFactory, PaneKind, PaneScope, PaneSpec, Plugin};

const WEB_PLUGINS: [Plugin<PaneFactory>; 3] = [
    tft_graph_plugin::PLUGIN,
    tft_pdf_plugin::PLUGIN,
    tft_radial_tree_plugin::PLUGIN,
];

pub(super) fn supports(kind: PaneKind) -> bool {
    WEB_PLUGINS.iter().any(|plugin| {
        plugin
            .manifest
            .panes
            .iter()
            .any(|pane| pane.kind == kind && pane.factory.is_some())
    })
}

pub(super) fn spec(kind: PaneKind) -> Option<PaneSpec> {
    if kind == PaneKind::SEARCH {
        return Some(
            PaneSpec::new(PaneScope::Singleton)
                .tool()
                .reuses_tab_for_document()
                .untitled("Search"),
        );
    }
    WEB_PLUGINS
        .iter()
        .flat_map(|plugin| plugin.manifest.panes.iter())
        .find(|pane| pane.kind == kind)
        .map(|pane| pane.spec)
}

pub(super) fn untitled(kind: PaneKind) -> &'static str {
    spec(kind).and_then(|spec| spec.untitled).unwrap_or(
        if matches!(kind, PaneKind::EDITOR | PaneKind::EMPTY) {
            "New tab"
        } else {
            kind.as_str()
        },
    )
}

/// Installs key bindings contributed through the same manifests Desktop uses.
pub fn bind_plugin_keys(cx: &mut App) {
    for plugin in WEB_PLUGINS {
        if let Some(bind_keys) = plugin.manifest.bind_keys {
            bind_keys(cx);
        }
    }
}
