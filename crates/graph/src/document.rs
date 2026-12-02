//! The `.graph` file: a saved graph view.
//!
//! Opening a graph file opens the graph view with the settings the file
//! carries, and the view writes them back to the same file. The layout is one
//! plain force graph; `scope` narrows it to a vault folder instead of letting
//! folders shape the map.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tft_formats::config::GraphConfig;

/// The extension a saved graph view uses (`Map.graph`).
pub const GRAPH_EXTENSION: &str = "graph";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphDocument {
    /// Vault folder path the graph is limited to; empty is the whole vault.
    #[serde(default)]
    pub scope: String,
    #[serde(flatten)]
    pub config: GraphConfig,
}

impl GraphDocument {
    /// Reads a graph file. An empty file is a graph with the defaults, the
    /// way an empty canvas is an empty canvas.
    pub fn parse(text: &str) -> Result<Self, serde_json::Error> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        if text.trim().is_empty() {
            return Ok(Self::default());
        }
        serde_json::from_str(text)
    }

    /// The whole document, in the same key order a fresh `graph.json` uses,
    /// with `scope` and any keys TFT does not model kept.
    pub fn to_json(&self) -> String {
        let mut value = self.config.full_document();
        if let Value::Object(map) = &mut value {
            map.insert("scope".to_owned(), json!(self.scope));
            for (key, extra) in &self.config.extra {
                map.entry(key.clone()).or_insert_with(|| extra.clone());
            }
        }
        serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned())
    }

    /// The scope as a filter argument: `None` for the whole vault.
    pub fn scope_filter(&self) -> Option<&str> {
        let scope = self.scope.trim().trim_matches('/');
        (!scope.is_empty()).then_some(scope)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tft_formats::config::GraphConfig;

    #[test]
    fn empty_graph_file_is_the_defaults() {
        let document = GraphDocument::parse("").unwrap();
        assert_eq!(document, GraphDocument::default());
        assert_eq!(document.scope_filter(), None);
    }

    #[test]
    fn scope_and_settings_round_trip() {
        let document = GraphDocument {
            scope: "Wiki/Deep".to_owned(),
            config: GraphConfig {
                show_tags: Some(true),
                link_distance: Some(180.0),
                ..GraphConfig::default()
            },
        };
        let text = document.to_json();
        let back = GraphDocument::parse(&text).unwrap();
        assert_eq!(back.scope, "Wiki/Deep");
        assert_eq!(back.scope_filter(), Some("Wiki/Deep"));
        assert_eq!(back.config.show_tags, Some(true));
        assert_eq!(back.config.link_distance, Some(180.0));
    }

    #[test]
    fn unknown_keys_survive_a_write() {
        let document =
            GraphDocument::parse(r#"{"scope":"","futureKey":{"a":1},"showTags":true}"#).unwrap();
        let back = GraphDocument::parse(&document.to_json()).unwrap();
        assert_eq!(back.config.extra.get("futureKey"), Some(&json!({"a": 1})));
    }
}
