//! Markdown-specific callout and highlight styling over shared theme tokens.

use gpui::Hsla;
use tft_shared_ui::foundation::theme::Theme;

/// Obsidian's default callout color by canonical Markdown callout type.
pub(super) fn callout_color(theme: &Theme, kind: &str) -> Hsla {
    let t = &theme.tokens;
    match kind {
        "abstract" | "tip" => t.color_cyan,
        "success" => t.color_green,
        "question" | "warning" => t.color_orange,
        "failure" | "danger" | "bug" => t.background_modifier_error,
        "example" => t.color_purple,
        "quote" => gpui::rgb(0x9e9e9e).into(),
        _ => t.color_blue,
    }
}

/// The Lucide icon Obsidian uses for a canonical callout type.
pub(super) fn callout_icon(kind: &str) -> &'static str {
    match kind {
        "abstract" => "clipboard-list",
        "info" => "info",
        "todo" => "circle-check",
        "tip" => "flame",
        "success" => "check",
        "question" => "circle-help",
        "warning" => "triangle-alert",
        "failure" => "x",
        "danger" => "zap",
        "bug" => "bug",
        "example" => "list",
        "quote" => "quote",
        _ => "pencil",
    }
}

/// The wash behind a Markdown highlight, selected from the shared palette.
pub(super) fn highlight_color(theme: &Theme, color: tft_markdown::HighlightColor) -> Hsla {
    use tft_markdown::HighlightColor as C;
    let t = &theme.tokens;
    let mut c = match color {
        C::Red => t.background_modifier_error,
        C::Orange => t.color_orange,
        C::Yellow => t.color_yellow,
        C::Green => t.color_green,
        C::Blue => t.color_blue,
        C::Purple => t.color_purple,
    };
    c.a = 0.3;
    c
}

#[cfg(test)]
mod tests {
    use super::callout_icon;
    use gpui::AssetSource;
    use tft_markdown::canonical_callout_type;
    use tft_shared_ui::foundation::assets::Assets;

    #[test]
    fn every_callout_type_draws_the_icon_reference_draws() {
        let table = [
            ("note", "pencil"),
            ("abstract", "clipboard-list"),
            ("summary", "clipboard-list"),
            ("tldr", "clipboard-list"),
            ("info", "info"),
            ("todo", "circle-check"),
            ("tip", "flame"),
            ("hint", "flame"),
            ("important", "flame"),
            ("success", "check"),
            ("check", "check"),
            ("done", "check"),
            ("question", "circle-help"),
            ("help", "circle-help"),
            ("faq", "circle-help"),
            ("warning", "triangle-alert"),
            ("caution", "triangle-alert"),
            ("attention", "triangle-alert"),
            ("failure", "x"),
            ("fail", "x"),
            ("missing", "x"),
            ("danger", "zap"),
            ("error", "zap"),
            ("bug", "bug"),
            ("example", "list"),
            ("quote", "quote"),
            ("cite", "quote"),
            ("nosuchtype", "pencil"),
        ];
        for (written, want) in table {
            let name = callout_icon(canonical_callout_type(written));
            assert_eq!(name, want, "[!{written}]");
            let path = format!("icons/{name}.svg");
            assert!(
                Assets.load(&path).unwrap().is_some(),
                "{path} is not bundled"
            );
        }
        for name in ["chevron-down", "chevron-right"] {
            assert!(Assets.load(&format!("icons/{name}.svg")).unwrap().is_some());
        }
    }
}
