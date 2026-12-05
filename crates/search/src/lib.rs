//! Obsidian's search grammar, matcher, fuzzy search and collation, shared by
//! the Search view, graph and pickers. [`Query::explain`] is the grammar's
//! acceptance test.

pub mod exclude;
pub mod fuzzy;
pub mod matcher;
pub mod query;
pub mod results;
pub mod snippet;

pub use exclude::ExcludeFilters;
pub use fuzzy::{FuzzyMatch, fuzzy_match, simple_search};
pub use matcher::{MatchSet, Search, SearchError, SearchFile};
pub use query::{Compare, Field, Query, parse};
pub use results::{FileMatches, SearchSortKey, compare_search_results, file_matches};
pub use snippet::{MatchLine, match_lines};
pub use tft_collation::natural_cmp;
