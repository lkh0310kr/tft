//! The `.graph` file: a saved graph view.
//!
//! Opening a graph file opens the graph view with the settings the file
//! carries, and the view writes them back to the same file. The layout is one
//! plain force graph; the file's own folder is the graph's root, so a graph
//! in `Projects/` shows that folder and a graph at the vault root shows the
//! whole vault.

use serde::{Deserialize, Serialize};
use tft_formats::config::GraphConfig;

/// The extension a saved graph view uses (`Map.graph`).
pub const GRAPH_EXTENSION: &str = "graph";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphDocument {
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

    /// The whole document, in the same key order a fresh graph file uses,
    /// with any keys TFT does not model kept.
    pub fn to_json(&self) -> String {
        let mut value = self.config.full_document();
        if let serde_json::Value::Object(map) = &mut value {
            for (key, extra) in &self.config.extra {
                map.entry(key.clone()).or_insert_with(|| extra.clone());
            }
        }
        serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned())
    }

    /// The graph's root folder from its own path: the folder holding the
    /// file, or `None` for the whole vault when it sits at the root.
    pub fn root_of(path: &str) -> Option<&str> {
        path.rsplit_once('/').map(|(folder, _)| folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn empty_graph_file_is_the_defaults() {
        let document = GraphDocument::parse("").unwrap();
        assert_eq!(document, GraphDocument::default());
    }

    #[test]
    fn settings_round_trip() {
        let document = GraphDocument {
            config: GraphConfig {
                show_tags: Some(true),
                link_distance: Some(180.0),
                ..GraphConfig::default()
            },
        };
        let text = document.to_json();
        let back = GraphDocument::parse(&text).unwrap();
        assert_eq!(back.config.show_tags, Some(true));
        assert_eq!(back.config.link_distance, Some(180.0));
    }

    #[test]
    fn unknown_keys_survive_a_write() {
        let document =
            GraphDocument::parse(r#"{"scope":"old","futureKey":{"a":1},"showTags":true}"#).unwrap();
        let back = GraphDocument::parse(&document.to_json()).unwrap();
        assert_eq!(back.config.extra.get("futureKey"), Some(&json!({"a": 1})));
    }

    #[test]
    fn a_graphs_root_is_the_folder_that_holds_it() {
        assert_eq!(
            GraphDocument::root_of("Projects/Graph.graph"),
            Some("Projects")
        );
        assert_eq!(
            GraphDocument::root_of("Projects/Deep/Graph.graph"),
            Some("Projects/Deep")
        );
        assert_eq!(GraphDocument::root_of("Graph.graph"), None);
    }
}
