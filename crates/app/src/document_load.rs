//! Which note bodies a host has requested and which have actually arrived.
//! A lazy backend can leave an empty placeholder in the vault index, so
//! "loaded" must be explicit: an empty buffer is not a loaded document.

use std::collections::HashSet;
use tft_domain::NodeId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadRequest {
    /// The host should ask the backend for the body.
    Request,
    /// The body is already here; nothing to do.
    Loaded,
    /// A request is already in flight.
    InFlight,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocumentLoads {
    loaded: HashSet<NodeId>,
    requested: HashSet<NodeId>,
}

impl DocumentLoads {
    pub fn new(loaded: impl IntoIterator<Item = NodeId>) -> Self {
        Self {
            loaded: loaded.into_iter().collect(),
            requested: HashSet::new(),
        }
    }

    /// Marks a body as requested, unless it is loaded or already in flight.
    pub fn request(&mut self, node: NodeId) -> LoadRequest {
        if self.loaded.contains(&node) {
            return LoadRequest::Loaded;
        }
        if self.requested.insert(node) {
            LoadRequest::Request
        } else {
            LoadRequest::InFlight
        }
    }

    /// Records an arrived body and reports whether it answered a request
    /// (rather than arriving as a background prefetch).
    pub fn complete(&mut self, node: NodeId) -> bool {
        let requested = self.requested.remove(&node);
        self.loaded.insert(node);
        requested
    }

    /// A failed read clears both marks so opening the note can retry.
    pub fn failed(&mut self, node: NodeId) {
        self.requested.remove(&node);
        self.loaded.remove(&node);
    }

    pub fn is_loaded(&self, node: NodeId) -> bool {
        self.loaded.contains(&node)
    }

    pub fn is_requested(&self, node: NodeId) -> bool {
        self.requested.contains(&node)
    }

    pub fn requested_len(&self) -> usize {
        self.requested.len()
    }

    pub fn forget(&mut self, node: NodeId) {
        self.loaded.remove(&node);
        self.requested.remove(&node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_request_per_body_until_it_arrives() {
        let mut loads = DocumentLoads::default();
        let node = NodeId(1);
        assert_eq!(loads.request(node), LoadRequest::Request);
        assert_eq!(loads.request(node), LoadRequest::InFlight);
        assert!(loads.is_requested(node));
        assert!(!loads.is_loaded(node));

        assert!(loads.complete(node));
        assert!(loads.is_loaded(node));
        assert!(!loads.is_requested(node));
        assert_eq!(loads.request(node), LoadRequest::Loaded);
    }

    #[test]
    fn a_failed_read_can_be_requested_again() {
        let mut loads = DocumentLoads::default();
        let node = NodeId(1);
        loads.request(node);
        loads.failed(node);
        assert!(!loads.is_requested(node));
        assert!(!loads.is_loaded(node));
        assert_eq!(loads.request(node), LoadRequest::Request);
    }

    #[test]
    fn a_prefetched_body_is_loaded_but_was_not_requested() {
        let mut loads = DocumentLoads::default();
        assert!(!loads.complete(NodeId(2)));
        assert!(loads.is_loaded(NodeId(2)));
    }
}
