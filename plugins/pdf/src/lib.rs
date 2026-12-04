//! The PDF document view: one tab per open `.pdf`.

mod pane;

use gpui::AppContext;
use pane::PdfPaneInstance;
use tft_pdf_view::view::PdfView;
use tft_plugin_api::{
    PaneContribution, PaneFactory, PaneFactoryContext, PaneInstance, PaneKind, PaneLeaf, PaneScope,
    PaneSpec, Plugin, PluginManifest,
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
                .leaf(PaneLeaf::Own)
                .missing("The PDF is loading"),
            factory: Some(create_pane),
        }],
        bind_keys: Some(tft_pdf_view::view::bind_keys),
    },
};
