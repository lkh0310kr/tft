//! Obsidian's search grammar, matcher, fuzzy search and collation, shared by
//! the Search view, graph and pickers. [`Query::explain`] is the grammar's
//! acceptance test.

pub mod exclude;
pub mod folds;
pub mod fuzzy;
pub mod matcher;
pub mod query;
pub mod results;
pub mod rows;
pub mod settings;
pub mod snippet;

pub use exclude::ExcludeFilters;
pub use folds::SearchFolds;
pub use fuzzy::{fuzzy_match, simple_search, FuzzyMatch};
pub use matcher::{MatchSet, Search, SearchError, SearchFile};
pub use query::{parse, Compare, Field, Query};
pub use results::{
    compare_file_results, compare_search_results, file_matches, file_result, sort_file_results,
    FileMatches, FileResult, SearchSortKey,
};
pub use rows::{search_rows, SearchRow};
pub use settings::SearchSettings;
pub use snippet::{match_lines, MatchLine};
pub use tft_collation::natural_cmp;
