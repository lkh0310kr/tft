//! Editor autocompletion without a window: triggers, candidates and the text
//! an accepted row writes. The GPUI popup only renders [`Suggestion`]s.
//!
//! One line of text, one query, three answers:
//!
//! ```
//! # use tft_suggest::{trigger, Kind};
//! let t = trigger("see [[Alpha#first", 17).expect("a link query");
//! assert_eq!(t.kind, Kind::Link);
//! assert_eq!(t.query, "Alpha#first");
//! ```

pub mod blocks;
mod candidates;
mod insert;
mod trigger;

pub use candidates::{suggestions, BlockId, Item, Suggestion, Vault, LIMIT};
pub use insert::{file_link, insert, Accept, Insertion, Options};
/// The Excluded files rules a [`Vault`] carries, from `search`.
pub use tft_search::ExcludeFilters;
pub use trigger::{trigger, Kind, Triggered};

/// An edit produced when a host suggestion is accepted in a document editor.
#[derive(Debug, Clone)]
pub struct SuggestionInsertion {
    pub text: Insertion,
    pub own_note: Option<blocks::IdInsertion>,
}

/// The host-provided source for editor completion rows and accepted edits.
pub trait SuggestionSource: Send + Sync {
    fn suggestions(&self, trigger: &Triggered<'_>, source: &str) -> Vec<Suggestion>;

    #[allow(
        clippy::too_many_arguments,
        reason = "the accepted row carries the trigger, item, vault context and editor bytes"
    )]
    fn insert(
        &self,
        trigger: &Triggered<'_>,
        item: &Item,
        accept: Accept,
        source: &str,
        current_text: &str,
        options: Options,
        crlf: bool,
    ) -> Result<SuggestionInsertion, String>;
}
