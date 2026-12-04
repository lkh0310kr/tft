//! Optional folder-oriented radial explorer, isolated from the force graph.

use std::sync::OnceLock;

use gpui::{Entity, FocusHandle, Subscription, Window};
use radial_tree_explorer::RadialTree;
use serde_json::Value;

use super::source::GraphSource;

static FONTS_REGISTERED: OnceLock<()> = OnceLock::new();

#[derive(Default)]
pub(super) struct RadialState {
    pub(super) view: Option<Entity<RadialTree>>,
    pub(super) focus: Option<FocusHandle>,
    pub(super) active: bool,
    pub(super) paths: Vec<Option<String>>,
    pub(super) _subscription: Option<Subscription>,
}

pub(super) fn register_fonts(window: &mut Window) {
    FONTS_REGISTERED.get_or_init(|| {
        radial_tree_explorer::register_fonts(window.text_system());
    });
}

pub(super) fn folder_tree(source: &dyn GraphSource) -> (Value, Vec<Option<String>>) {
    let data = source.data();
    let name = data
        .node(data.root)
        .map(|node| node.name.as_str())
        .unwrap_or_default();
    let folders = data.folders();
    let files = data.files();
    tft_app::file_tree::radial_tree_data(name, &folders, &files)
}
