//! The Radial tree view: the vault's folders and notes as a radial focus tree,
//! saved as a `.radial-tree` document.

mod pane;

use pane::{RadialTreePane, RadialTreePaneInstance};

use gpui::AppContext;
use tft_plugin_api::{
    PaneContribution, PaneFactory, PaneFactoryContext, PaneKind, PaneLeaf, PaneScope, PaneSpec,
    Plugin, PluginManifest,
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
                .leaf(PaneLeaf::Own)
                .missing("The radial tree is loading"),
            factory: Some(create_pane),
        }],
        bind_keys: None,
    },
};
