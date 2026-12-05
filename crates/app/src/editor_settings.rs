//! The editor options both hosts apply to a shared Editor.

use gpui::{App, Entity};
use tft_cache::links::LinkFormat;
use tft_document_ui::editor::Editor;
use tft_document_ui::render::BuildOptions;
use tft_formats::config::PropertyTypes;
use tft_formats::properties::PropertiesInDocument;
use tft_suggest::Options;

/// What a host reads from its config and hands to [`apply`].
#[derive(Debug, Clone)]
pub struct EditorSettings {
    pub readable_line_length: bool,
    pub show_inline_title: bool,
    pub smart_indent_list: bool,
    pub use_tab: bool,
    pub tab_size: u8,
    pub property_types: PropertyTypes,
    pub properties_in_document: PropertiesInDocument,
    pub build_options: BuildOptions,
    pub link_options: Options,
}

impl EditorSettings {
    /// The standard editing surface, with the defaults Desktop's config
    /// currently resolves to.
    pub fn standard(
        property_types: PropertyTypes,
        link_format: LinkFormat,
        build_options: BuildOptions,
    ) -> Self {
        Self {
            readable_line_length: tft_formats::defaults::READABLE_LINE_LENGTH,
            show_inline_title: tft_formats::defaults::INLINE_TITLE,
            smart_indent_list: tft_formats::defaults::SMART_LISTS,
            use_tab: tft_formats::defaults::USE_TAB,
            tab_size: tft_formats::defaults::TAB_SIZE,
            property_types,
            properties_in_document: PropertiesInDocument::default(),
            build_options,
            link_options: Options {
                format: link_format,
                markdown_links: false,
            },
        }
    }

    /// The defaults Web can read without a Desktop vault config.
    pub fn default_for(property_types: PropertyTypes) -> Self {
        Self::standard(
            property_types,
            LinkFormat::Shortest,
            BuildOptions::default(),
        )
    }

    /// A hover preview: no readable-line cap and no inline title, but the
    /// same parsing and property behavior as the note it shows.
    pub fn preview(settings: &EditorSettings) -> Self {
        Self {
            readable_line_length: false,
            show_inline_title: false,
            ..settings.clone()
        }
    }
}

/// Whether an editor command can run: no modal is up and the editor owns
/// the keyboard. Hosts differ only in what counts as an open modal.
pub fn editor_has_keys(
    editor: &Entity<Editor>,
    window: &gpui::Window,
    modal_open: bool,
    cx: &App,
) -> bool {
    !modal_open && editor.read(cx).focus_handle_ref().is_focused(window)
}

/// Applies every shared editor option in one place, so a host cannot set a
/// subset and drift from the other.
pub fn apply(editor: &Entity<Editor>, settings: &EditorSettings, cx: &mut App) {
    editor.update(cx, |editor, cx| {
        editor.set_readable_line_length(settings.readable_line_length);
        editor.set_show_inline_title(settings.show_inline_title);
        editor.set_indent_options(
            settings.smart_indent_list,
            settings.use_tab,
            settings.tab_size,
        );
        editor.set_property_types(settings.property_types.clone());
        editor.set_properties_in_document(settings.properties_in_document);
        editor.set_build_options(settings.build_options, cx);
        editor.set_link_options(settings.link_options);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_only_turns_off_the_line_cap_and_inline_title() {
        let standard = EditorSettings::default_for(PropertyTypes::default());
        assert!(standard.readable_line_length);
        assert!(standard.show_inline_title);
        let preview = EditorSettings::preview(&standard);
        assert!(!preview.readable_line_length);
        assert!(!preview.show_inline_title);
        assert_eq!(preview.property_types, standard.property_types);
        assert_eq!(preview.build_options, standard.build_options);
    }
}
