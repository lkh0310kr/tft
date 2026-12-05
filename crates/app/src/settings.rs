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
    fn the_base_color_scheme_uses_the_shared_labels_and_values() {
        assert_eq!(BASE_COLOR_SCHEME.selected(None), 0);
        assert_eq!(BASE_COLOR_SCHEME.selected(Some("dark")), 2);
        assert_eq!(BASE_COLOR_SCHEME.selected(Some("unknown")), 0);
        assert_eq!(BASE_COLOR_SCHEME.label(1), "Light");
        assert_eq!(BASE_COLOR_SCHEME.value(2), "dark");
    }
}
