//! Platform-independent workspace state and document-save contracts.
//!
//! This owns persisted ordering/layout values and the view-side document
//! save contract. Pane contribution identities and policies live in
//! `plugin-api`.

mod document;
mod document_state;
pub use document::DocumentBinding;
pub use document_state::{DocumentState, WriteOutcome};

/// A shared ordering choice used by vault file and search result views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortOrder {
    #[default]
    Alphabetical,
    AlphabeticalReverse,
    ByModifiedTime,
    ByModifiedTimeReverse,
    ByCreatedTime,
    ByCreatedTimeReverse,
}

impl SortOrder {
    /// Every order, in the order the menu lists them.
    pub const ALL: [SortOrder; 6] = [
        SortOrder::Alphabetical,
        SortOrder::AlphabeticalReverse,
        SortOrder::ByModifiedTime,
        SortOrder::ByModifiedTimeReverse,
        SortOrder::ByCreatedTime,
        SortOrder::ByCreatedTimeReverse,
    ];

    /// The string `workspace.json` records.
    pub fn as_str(self) -> &'static str {
        match self {
            SortOrder::Alphabetical => "alphabetical",
            SortOrder::AlphabeticalReverse => "alphabeticalReverse",
            SortOrder::ByModifiedTime => "byModifiedTime",
            SortOrder::ByModifiedTimeReverse => "byModifiedTimeReverse",
            SortOrder::ByCreatedTime => "byCreatedTime",
            SortOrder::ByCreatedTimeReverse => "byCreatedTimeReverse",
        }
    }

    pub fn parse(s: &str) -> Option<SortOrder> {
        SortOrder::ALL.into_iter().find(|o| o.as_str() == s)
    }
}

#[cfg(test)]
mod sort_order_tests {
    use super::SortOrder;

    #[test]
    fn sort_order_values_keep_their_persisted_names() {
        let values = [
            (SortOrder::Alphabetical, "alphabetical"),
            (SortOrder::AlphabeticalReverse, "alphabeticalReverse"),
            (SortOrder::ByModifiedTime, "byModifiedTime"),
            (SortOrder::ByModifiedTimeReverse, "byModifiedTimeReverse"),
            (SortOrder::ByCreatedTime, "byCreatedTime"),
            (SortOrder::ByCreatedTimeReverse, "byCreatedTimeReverse"),
        ];
        assert_eq!(SortOrder::ALL.len(), values.len());
        for (order, persisted) in values {
            assert_eq!(SortOrder::parse(persisted), Some(order));
            assert_eq!(order.as_str(), persisted);
        }
        assert_eq!(SortOrder::parse("unknown"), None);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDirection {
    Vertical,
    Horizontal,
}

impl SplitDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            SplitDirection::Vertical => "vertical",
            SplitDirection::Horizontal => "horizontal",
        }
    }

    pub fn parse(name: Option<&str>) -> Self {
        match name {
            Some("horizontal") => SplitDirection::Horizontal,
            _ => SplitDirection::Vertical,
        }
    }
}
