//! Search view settings shared by Desktop and Web.

use tft_workspace::SortOrder;

use crate::folds::SearchFolds;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchSettings {
    pub matching_case: bool,
    pub sort: SortOrder,
    pub folds: SearchFolds,
}
