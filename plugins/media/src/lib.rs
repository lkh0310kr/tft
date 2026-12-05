//! The Media feature plugin: the read-only preview tab for images, audio and
//! video.

mod capability;
mod pane;
pub use capability::MediaCapability;

use gpui::AppContext;
use pane::{MediaPaneInstance, MediaView};
use tft_plugin_api::{
    PaneContribution, PaneFactory, PaneFactoryContext, PaneInstance, PaneKind, PaneScope, PaneSpec,
    Plugin, PluginManifest,
};

fn create_pane(cx: &mut gpui::App, _context: &PaneFactoryContext) -> Option<Box<dyn PaneInstance>> {
    let view = cx.new(MediaView::new);
    Some(Box::new(MediaPaneInstance::new(view, cx)))
}

pub const PLUGIN: Plugin<PaneFactory> = Plugin {
    id: "media",
    manifest: PluginManifest {
        panes: &[PaneContribution {
            kind: PaneKind::PREVIEW,
            spec: PaneSpec::new(PaneScope::PerTab)
                .missing("The preview is loading")
                .untitled("preview"),
            factory: Some(create_pane),
        }],
        bind_keys: None,
    },
};
