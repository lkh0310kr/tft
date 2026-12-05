//! Per-document save policy: dirty snapshots, generations, the write in
//! flight, and close-after-save. Hosts own the actual I/O; this decides what
//! to write next and when a failed snapshot is retried.

use crate::save_queue::SaveQueue;
use crate::WriteOutcome;
use std::collections::HashMap;
use std::hash::Hash;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveJob<K> {
    pub key: K,
    pub generation: u64,
    pub contents: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveStart<K> {
    /// The session marked this job in flight; the host should write it now.
    Start(SaveJob<K>),
    /// A write is already in flight; this snapshot waits behind it.
    Queued,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFinish<K> {
    pub saved: bool,
    /// A newer snapshot was waiting and can be written now. The session has
    /// already marked it in flight.
    pub next: Option<SaveJob<K>>,
    /// The latest snapshot was not written. The host should retry it after
    /// the autosave debounce.
    pub retry: Option<SaveJob<K>>,
    /// The host asked to close and there is no unsaved work left.
    pub close_ready: bool,
}

/// The dirty snapshots and save queue for every open document.
#[derive(Debug)]
pub struct SaveSession<K> {
    queue: SaveQueue<K>,
    dirty: HashMap<K, String>,
    close_when_saved: bool,
}

impl<K> Default for SaveSession<K> {
    fn default() -> Self {
        Self {
            queue: SaveQueue::default(),
            dirty: HashMap::new(),
            close_when_saved: false,
        }
    }
}

impl<K: Eq + Hash + Clone> SaveSession<K> {
    /// Records an edit and returns the generation a debounced save carries.
    pub fn edited(&mut self, key: &K, contents: String) -> u64 {
        let generation = self.queue.next_generation(key);
        self.dirty.insert(key.clone(), contents);
        generation
    }

    pub fn generation(&self, key: &K) -> Option<u64> {
        self.queue.generation(key)
    }

    pub fn contents(&self, key: &K) -> Option<&str> {
        self.dirty.get(key).map(String::as_str)
    }

    pub fn is_dirty(&self, key: &K) -> bool {
        self.dirty.contains_key(key)
    }

    /// A write is in flight, waiting, or a snapshot is still dirty.
    pub fn is_pending(&self, key: &K) -> bool {
        self.dirty.contains_key(key) || self.queue.is_busy(key)
    }

    /// Any document has unsaved work or a write in flight.
    pub fn has_pending(&self) -> bool {
        !self.dirty.is_empty() || self.queue.has_work()
    }

    pub fn cancel_pending(&mut self, key: &K) {
        self.queue.cancel_pending(key);
    }

    /// Starts a write, or queues it behind the one in flight.
    pub fn begin(&mut self, key: &K, generation: u64, contents: String) -> SaveStart<K> {
        if self.queue.is_saving(key) {
            self.queue.queue(key, generation, contents);
            SaveStart::Queued
        } else {
            self.queue.begin(key);
            SaveStart::Start(SaveJob {
                key: key.clone(),
                generation,
                contents,
            })
        }
    }

    /// Applies a write result and says what the host should do next.
    pub fn finish(
        &mut self,
        key: &K,
        written_generation: u64,
        written_contents: &str,
        outcome: &WriteOutcome,
    ) -> SaveFinish<K> {
        let current = self.queue.generation(key).unwrap_or(written_generation);
        let pending = self.queue.finish(key);
        let saved = outcome.is_saved();
        if saved
            && written_generation == current
            && self.dirty.get(key).map(String::as_str) == Some(written_contents)
        {
            self.dirty.remove(key);
        }
        if let Some((generation, contents)) = pending {
            if generation == current {
                if saved {
                    self.queue.begin(key);
                    return SaveFinish {
                        saved,
                        next: Some(SaveJob {
                            key: key.clone(),
                            generation,
                            contents,
                        }),
                        retry: None,
                        close_ready: false,
                    };
                }
                // The write in flight failed, but this is the newest
                // snapshot. Keep it dirty and let the host retry it.
                self.close_when_saved = false;
                return SaveFinish {
                    saved,
                    next: None,
                    retry: Some(SaveJob {
                        key: key.clone(),
                        generation,
                        contents,
                    }),
                    close_ready: false,
                };
            }
            // A newer edit has its own debounce; drop the stale snapshot.
        }
        if outcome.keeps_edits() {
            self.close_when_saved = false;
        }
        SaveFinish {
            saved,
            next: None,
            retry: None,
            close_ready: self.close_when_saved && self.dirty.is_empty(),
        }
    }

    /// Marks the session as closing and starts a write for every dirty
    /// snapshot. Snapshots queued behind an in-flight write come back from
    /// [`Self::finish`] as `next`.
    pub fn request_close(&mut self) -> Vec<SaveJob<K>> {
        self.close_when_saved = true;
        let jobs = self
            .dirty
            .iter()
            .map(|(key, contents)| (key.clone(), contents.clone()))
            .collect::<Vec<_>>();
        jobs.into_iter()
            .filter_map(|(key, contents)| {
                let generation = self.queue.next_generation(&key);
                self.queue.cancel_pending(&key);
                match self.begin(&key, generation, contents) {
                    SaveStart::Start(job) => Some(job),
                    SaveStart::Queued => None,
                }
            })
            .collect()
    }

    pub fn close_ready(&self) -> bool {
        self.close_when_saved && self.dirty.is_empty()
    }

    pub fn forget(&mut self, key: &K) {
        self.queue.forget(key);
        self.dirty.remove(key);
    }

    pub fn clear(&mut self) {
        self.queue.clear();
        self.dirty.clear();
        self.close_when_saved = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved() -> WriteOutcome {
        WriteOutcome::Saved { revision: None }
    }

    #[test]
    fn a_saved_latest_snapshot_becomes_clean() {
        let mut session = SaveSession::default();
        let generation = session.edited(&1, "one".into());
        let SaveStart::Start(job) = session.begin(&1, generation, "one".into()) else {
            panic!("first write starts");
        };
        let finish = session.finish(&1, job.generation, &job.contents, &saved());
        assert!(finish.saved);
        assert!(finish.next.is_none());
        assert!(!session.is_dirty(&1));
    }

    #[test]
    fn a_newer_snapshot_waits_behind_the_write_in_flight() {
        let mut session = SaveSession::default();
        let first = session.edited(&1, "one".into());
        let SaveStart::Start(job) = session.begin(&1, first, "one".into()) else {
            panic!("first write starts");
        };
        let second = session.edited(&1, "two".into());
        assert_eq!(session.begin(&1, second, "two".into()), SaveStart::Queued);

        let finish = session.finish(&1, job.generation, &job.contents, &saved());
        let next = finish.next.expect("the queued snapshot runs next");
        assert_eq!(next.generation, second);
        assert_eq!(next.contents, "two");
        assert!(session.is_dirty(&1));

        let finish = session.finish(&1, next.generation, &next.contents, &saved());
        assert!(finish.saved);
        assert!(!session.is_dirty(&1));
    }

    #[test]
    fn a_failed_write_retries_the_latest_snapshot_and_keeps_edits() {
        let mut session = SaveSession::default();
        let first = session.edited(&1, "one".into());
        let SaveStart::Start(job) = session.begin(&1, first, "one".into()) else {
            panic!("first write starts");
        };
        let second = session.edited(&1, "two".into());
        session.begin(&1, second, "two".into());

        let finish = session.finish(
            &1,
            job.generation,
            &job.contents,
            &WriteOutcome::Failed("offline".into()),
        );
        let retry = finish.retry.expect("the latest snapshot retries");
        assert_eq!(retry.generation, second);
        assert_eq!(retry.contents, "two");
        assert!(session.is_dirty(&1));
        assert!(!finish.close_ready);
    }

    #[test]
    fn a_conflict_keeps_the_buffer_and_cancels_close() {
        let mut session = SaveSession::default();
        session.edited(&1, "one".into());
        let job = session
            .request_close()
            .into_iter()
            .next()
            .expect("close starts a write");
        let finish = session.finish(&1, job.generation, &job.contents, &WriteOutcome::Conflict);
        assert!(!finish.saved);
        assert!(!finish.close_ready);
        assert!(session.is_dirty(&1));
    }

    #[test]
    fn request_close_flushes_every_dirty_snapshot_and_reports_readiness() {
        let mut session = SaveSession::default();
        session.edited(&1, "one".into());
        session.edited(&2, "two".into());
        let jobs = session.request_close();
        assert_eq!(jobs.len(), 2);
        assert!(jobs.iter().any(|job| job.key == 1 && job.contents == "one"));
        assert!(jobs.iter().any(|job| job.key == 2 && job.contents == "two"));
        assert!(!session.close_ready());

        for job in jobs {
            session.finish(&job.key, job.generation, &job.contents, &saved());
        }
        assert!(session.close_ready());
    }
}
