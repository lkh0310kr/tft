//! The "Copy search results" text: link style, list prefix and rendering.

/// One line of the copy modal: a file in the result list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyEntry {
    pub path: String,
    pub name: String,
}

/// The link style of "Copy search results".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkStyle {
    #[default]
    None,
    Wikilink,
    Markdown,
}

impl LinkStyle {
    pub const ALL: [LinkStyle; 3] = [LinkStyle::None, LinkStyle::Wikilink, LinkStyle::Markdown];

    pub fn label(self) -> &'static str {
        match self {
            LinkStyle::None => "None",
            LinkStyle::Wikilink => "Wikilink",
            LinkStyle::Markdown => "Markdown link",
        }
    }
}

/// The list prefix of "Copy search results".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListPrefix {
    #[default]
    None,
    Dash,
    Asterisk,
    Numbered,
}

impl ListPrefix {
    pub const ALL: [ListPrefix; 4] = [
        ListPrefix::None,
        ListPrefix::Dash,
        ListPrefix::Asterisk,
        ListPrefix::Numbered,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ListPrefix::None => "None",
            ListPrefix::Dash => "Dash (-)",
            ListPrefix::Asterisk => "Asterisk (*)",
            ListPrefix::Numbered => "Numbered",
        }
    }
}

/// The text of the "Copy search results" modal: one line per file in list
/// order, joined by `\n` with no trailing newline.
pub fn copy_text(
    entries: &[CopyEntry],
    show_path: bool,
    link: LinkStyle,
    prefix: ListPrefix,
) -> String {
    entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let target = if show_path {
                e.path.as_str()
            } else {
                e.name.as_str()
            };
            let body = match link {
                LinkStyle::None => target.to_string(),
                LinkStyle::Wikilink => format!("[[{target}]]"),
                LinkStyle::Markdown => format!("[{}]({target})", e.name),
            };
            match prefix {
                ListPrefix::None => body,
                ListPrefix::Dash => format!("- {body}"),
                ListPrefix::Asterisk => format!("* {body}"),
                ListPrefix::Numbered => format!("{}. {body}", i + 1),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
