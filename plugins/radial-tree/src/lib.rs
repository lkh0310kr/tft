//! The Radial tree view: the vault's folders and notes as a radial focus tree,
//! saved as a `.radial-tree` document.

mod capability;
mod pane;
pub use capability::{RadialTreeCapability, RadialTreeSnapshot};

use pane::{RadialTreePane, RadialTreePaneInstance};

/// The view and its tree data helpers. A host that composes the plugin's
/// pane uses the same view; the plugin keeps its pane lifecycle.
pub use radial_tree_explorer;
pub use radial_tree_explorer::{register_fonts, RadialTree, RadialTreeEvent, TreeViewOptions};

use gpui::AppContext;
use tft_plugin_api::{
    PaneContribution, PaneFactory, PaneFactoryContext, PaneKind, PaneScope, PaneSpec, Plugin,
    PluginManifest,
};

fn create_pane(
    cx: &mut gpui::App,
    _context: &PaneFactoryContext,
) -> Option<Box<dyn tft_plugin_api::PaneInstance>> {
    let pane = cx.new(RadialTreePane::new);
    Some(Box::new(RadialTreePaneInstance::new(pane, cx)))
}

pub const PLUGIN: Plugin<PaneFactory> = Plugin {
    id: "radial-tree",
    manifest: PluginManifest {
        panes: &[PaneContribution {
            kind: PaneKind::RADIAL_TREE,
            spec: PaneSpec::new(PaneScope::Singleton)
                .missing("The radial tree is loading")
                .tool()
                .reuses_tab_for_document()
                .untitled("Radial tree"),
            factory: Some(create_pane),
        }],
        bind_keys: None,
    },
};
