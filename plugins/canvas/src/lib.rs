//! The canvas view: draws a `.canvas` file and edits it.
//!
//! `view` owns the element — viewport, painting of edges and card frames,
//! selection, dragging, resizing, drawing edges, saving through
//! `tft_formats::canvas` — over the model in the `canvas` crate.
//! `cards` builds what is drawn inside a card: a text card's Markdown, a file
//! card's note or image, a link card, a group's label. `minimap` is the
//! picture a canvas embedded in a note is drawn as.

pub mod cards;
pub mod menu;
pub use tft_app::canvas::minimap;
pub mod view;

pub use view::{CanvasEvent, CanvasView, FilePick};

use tft_plugin_api::{
    PaneContribution, PaneFactory, PaneKind, PaneLeaf, PaneScope, PaneSpec, Plugin, PluginManifest,
};

pub const PLUGIN: Plugin<PaneFactory> = Plugin {
    id: "canvas",
    manifest: PluginManifest {
        panes: &[PaneContribution {
            kind: PaneKind::CANVAS,
            spec: PaneSpec::new(PaneScope::PerTab)
                .leaf(PaneLeaf::Own)
                .missing("The canvas is loading"),
            factory: None,
        }],
        commands: &[],
        bind_keys: Some(view::bind_keys),
    },
};
