//! The PDF document view: one tab per open `.pdf`.

mod capability;
mod pane;
pub use capability::PdfCapability;

use gpui::AppContext;
use pane::PdfPaneInstance;

/// The document view the plugin owns. Hosts that compose this plugin's pane
/// use the same view; the plugin keeps its loading and selection behavior.
pub use tft_pdf_view;
pub use tft_pdf_view::view::PdfView;
use tft_plugin_api::{
    PaneContribution, PaneFactory, PaneFactoryContext, PaneInstance, PaneKind, PaneScope, PaneSpec,
    Plugin, PluginManifest,
};

fn create_pane(cx: &mut gpui::App, _context: &PaneFactoryContext) -> Option<Box<dyn PaneInstance>> {
    let view = cx.new(PdfView::new);
    Some(Box::new(PdfPaneInstance::new(view, cx)))
}

pub const PLUGIN: Plugin<PaneFactory> = Plugin {
    id: "pdf",
    manifest: PluginManifest {
        panes: &[PaneContribution {
            kind: PaneKind::PDF,
            spec: PaneSpec::new(PaneScope::PerTab)
                .missing("The PDF is loading")
                .untitled("pdf"),
            factory: Some(create_pane),
        }],
        bind_keys: Some(tft_pdf_view::view::bind_keys),
    },
};
