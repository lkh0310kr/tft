//! Settings rows whose labels, keys and option values are shared by the
//! Desktop Settings window and the Web settings panel.

/// One dropdown setting in a host's settings surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    /// The config key it writes.
    pub key: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    /// `(label, written value)` in display order.
    pub options: &'static [(&'static str, &'static str)],
    /// The value Obsidian shows when the key is absent or unrecognized.
    pub default: &'static str,
}

/// `theme:toggle-light-dark` swaps `dark` and `light`, preserving other
/// keys. Under `system`, a missing key or any unrecognized value writes
/// nothing and answers `None`; the host flips its effective scheme instead.
pub fn toggle_light_dark(
    appearance: &tft_formats::config::AppearanceConfig,
) -> Option<tft_formats::config::AppearanceConfig> {
    let swapped = match appearance.theme.as_deref() {
        Some("dark") => "light",
        Some("light") => "dark",
        _ => return None,
    };
    let mut next = appearance.clone();
    next.theme = Some(swapped.to_string());
    Some(next)
}

/// One on/off setting in a host's settings surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Toggle {
    /// The config key it writes.
    pub key: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
}

pub const ALWAYS_UPDATE_LINKS: Toggle = Toggle {
    key: "alwaysUpdateLinks",
    name: "Always update links",
    desc: "Update links automatically after a rename instead of asking.",
};

pub const PAGE_PREVIEW_EDITOR: Toggle = Toggle {
    key: "editor",
    name: "Editor previews",
    desc: "Show a page preview when hovering a link while editing.",
};

pub const PAGE_PREVIEW_FILES: Toggle = Toggle {
    key: "files",
    name: "Files previews",
    desc: "Show a page preview when hovering a file in the sidebar.",
};

pub const PAGE_PREVIEW_TAB_HEADER: Toggle = Toggle {
    key: "tab-header",
    name: "Tab header previews",
    desc: "Show a page preview when hovering a tab header.",
};

pub const BASE_COLOR_SCHEME: Choice = Choice {
    key: "theme",
    name: "Base color scheme",
    desc: "Choose TFT's default color scheme.",
    options: &[
        ("Adapt to system", "system"),
        ("Light", "light"),
        ("Dark", "dark"),
    ],
    default: "system",
};

pub const CHOICES: &[Choice] = &[BASE_COLOR_SCHEME];

impl Toggle {
    /// Whether the page-preview key this toggle names is on; absent means on.
    pub fn preview_value(self, config: &tft_formats::config::PagePreviewConfig) -> bool {
        match self.key {
            "editor" => config.editor.unwrap_or(true),
            "files" => config.files.unwrap_or(true),
            "tab-header" => config.tab_header.unwrap_or(true),
            _ => true,
        }
    }

    /// Writes the page-preview key this toggle names.
    pub fn set_preview(self, config: &mut tft_formats::config::PagePreviewConfig, on: bool) {
        match self.key {
            "editor" => config.editor = Some(on),
            "files" => config.files = Some(on),
            "tab-header" => config.tab_header = Some(on),
            _ => {}
        }
    }
}

/// The page-preview switches, in the order both settings surfaces show them.
pub const PAGE_PREVIEW_TOGGLES: [Toggle; 3] = [
    PAGE_PREVIEW_EDITOR,
    PAGE_PREVIEW_FILES,
    PAGE_PREVIEW_TAB_HEADER,
];

/// One row a settings surface lists. Values are read here so Desktop and Web
/// cannot show different states for the same config.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingRow {
    Choice {
        choice: &'static Choice,
        selected: usize,
    },
    Toggle {
        toggle: Toggle,
        on: bool,
    },
}

/// Every setting, in one order. Hosts decide how a choice is drawn; the rows,
/// their order and the values they show come from here.
pub fn rows(
    appearance: &tft_formats::config::AppearanceConfig,
    app: &tft_formats::config::AppConfig,
    preview: &tft_formats::config::PagePreviewConfig,
) -> Vec<SettingRow> {
    let mut rows = vec![SettingRow::Choice {
        choice: &BASE_COLOR_SCHEME,
        selected: BASE_COLOR_SCHEME.selected(appearance.theme.as_deref()),
    }];
    rows.push(SettingRow::Toggle {
        toggle: ALWAYS_UPDATE_LINKS,
        on: app.always_update_links.unwrap_or(false),
    });
    rows.extend(
        PAGE_PREVIEW_TOGGLES
            .into_iter()
            .map(|toggle| SettingRow::Toggle {
                toggle,
                on: toggle.preview_value(preview),
            }),
    );
    rows
}

impl Choice {
    /// The option's index for `value`, defaulting to the first option.
    pub fn selected(&self, value: Option<&str>) -> usize {
        let value = value
            .filter(|value| !value.is_empty())
            .unwrap_or(self.default);
        self.options
            .iter()
            .position(|(_, option)| *option == value)
            .unwrap_or(0)
    }

    pub fn label(&self, index: usize) -> &'static str {
        self.options.get(index).map_or("", |(label, _)| label)
    }

    pub fn value(&self, index: usize) -> &'static str {
        self.options
            .get(index)
            .map_or(self.default, |(_, value)| value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_read_the_choice_and_toggles_in_one_order() {
        let appearance = tft_formats::config::AppearanceConfig {
            theme: Some("dark".to_owned()),
            ..tft_formats::config::AppearanceConfig::default()
        };
        let app = tft_formats::config::AppConfig {
            always_update_links: Some(true),
            ..tft_formats::config::AppConfig::default()
        };
        let preview = tft_formats::config::PagePreviewConfig {
            editor: Some(false),
            files: None,
            tab_header: Some(false),
            ..tft_formats::config::PagePreviewConfig::default()
        };
        let rows = rows(&appearance, &app, &preview);
        assert!(matches!(rows[0], SettingRow::Choice { selected: 2, .. }));
        assert!(matches!(
            rows[1],
            SettingRow::Toggle {
                toggle: ALWAYS_UPDATE_LINKS,
                on: true
            }
        ));
        assert!(matches!(
            rows[2],
            SettingRow::Toggle {
                toggle: PAGE_PREVIEW_EDITOR,
                on: false
            }
        ));
        assert!(matches!(
            rows[3],
            SettingRow::Toggle {
                toggle: PAGE_PREVIEW_FILES,
                on: true
            }
        ));
        assert!(matches!(
            rows[4],
            SettingRow::Toggle {
                toggle: PAGE_PREVIEW_TAB_HEADER,
                on: false
            }
        ));
    }

    #[test]
    fn the_base_color_scheme_uses_the_shared_labels_and_values() {
        assert_eq!(BASE_COLOR_SCHEME.selected(None), 0);
        assert_eq!(BASE_COLOR_SCHEME.selected(Some("dark")), 2);
        assert_eq!(BASE_COLOR_SCHEME.selected(Some("unknown")), 0);
        assert_eq!(BASE_COLOR_SCHEME.label(1), "Light");
        assert_eq!(BASE_COLOR_SCHEME.value(2), "dark");
    }
}
