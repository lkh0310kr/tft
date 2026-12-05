//! Desktop document mode, history, reader edits, and local-buffer save coordination.

use super::{GoBack, GoForward, PaneKind, Workspace};
use crate::editor::Editor;
use gpui::{Context, Entity, Task, Window};
use std::time::Duration;
use tft_app::{history_step, update_history_entry_state, HistoryDirection, HistoryEntry};
use tft_markdown::Subpath;
use tft_vault::WriteStatus;

/// The pending delayed write for the active Markdown buffer. Replacing or cancelling
/// the task preserves the existing GPUI task-drop cancellation behavior.
#[derive(Default)]
pub(super) struct PendingDocumentWrite {
    task: Option<Task<()>>,
    generations: tft_app::save_queue::SaveQueue<()>,
}

impl PendingDocumentWrite {
    fn next_generation(&mut self) -> u64 {
        self.generations.next_generation(&())
    }

    fn is_current(&self, generation: u64) -> bool {
        self.generations.generation(&()) == Some(generation)
    }

    fn schedule(&mut self, task: Task<()>) {
        self.task = Some(task);
    }

    pub(super) fn cancel(&mut self) {
        self.task = None;
        self.generations.cancel_pending(&());
    }
}

impl Workspace {
    pub fn set_mode(&mut self, mode: PaneKind, window: &mut Window, cx: &mut Context<Self>) {
        // A terminal is a pane, not a note: Reading, Graph and the editor
        // toggles do not replace it under the shell. The tab's close is the
        // way out; `terminal:new` is the way back in.
        if self.mode() == PaneKind::TERMINAL && mode != PaneKind::TERMINAL {
            return;
        }
        self.reset_preview(cx);
        // The history entry tracks the current state, so navigating away and back restores the mode.
        self.record_history_state(cx);
        if !mode.is_editing() && self.mode().is_editing() {
            // Reading shows what the editor has: save and rebuild now rather than waiting
            // for the autosave.
            if self.active_editor().read(cx).is_dirty() {
                self.flush_save(cx);
                if let (Some(state), Some(current)) = (
                    self.vault_session.state.clone(),
                    self.current().map(str::to_owned),
                ) {
                    self.show_file(&current, &state, cx);
                }
            }
        }
        let active_ix = self.active_group_ix();
        self.state.model.groups[active_ix].set_mode(mode);
        self.focus_main(window, cx);
        cx.notify();
    }

    /// Opens the editor's find panel, switching to editing first; an empty `query`
    /// keeps the panel's own or the selection.
    pub fn open_find(
        &mut self,
        query: &str,
        replace: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.mode().is_editing() {
            let mode = self.default_mode();
            self.set_mode(mode, window, cx);
        }
        self.active_editor()
            .update(cx, |e, cx| e.open_find(query, replace, window, cx));
    }

    /// The mode a fresh tab or an opened note takes.
    pub fn default_mode(&self) -> PaneKind {
        PaneKind::EDITOR
    }

    /// Opens a vault path by exact match or suffix (`--note`); `Name#Heading` or
    /// `Name#^id` also scrolls to that section.
    pub fn open_by_name(&mut self, name: &str, cx: &mut Context<Self>) -> bool {
        let Some(state) = self.vault_session.state.clone() else {
            return false;
        };
        let link = tft_markdown::parse_linktext(name);
        let wanted = link.path;
        let found = state
            .vault()
            .files()
            .iter()
            .map(|f| f.path.as_str())
            .find(|p| {
                *p == wanted
                    || p.ends_with(wanted)
                    || p.trim_end_matches(".md") == wanted
                    || p.trim_end_matches(".md").ends_with(&format!("/{wanted}"))
            })
            .map(str::to_string);
        match found {
            Some(path) => {
                self.open_file(path, link.subpath, cx);
                true
            }
            None => false,
        }
    }

    /// Opens the first markdown note, if any.
    pub fn open_first(&mut self, cx: &mut Context<Self>) {
        let first = self
            .vault_session
            .state
            .as_ref()
            .and_then(|s| s.vault().markdown_files().next().map(|f| f.path.clone()));
        if let Some(path) = first {
            self.open_file(path, None, cx);
        }
    }

    /// Opens a vault-relative path in the main area and records it in history.
    pub fn open_file(
        &mut self,
        path: String,
        subpath: Option<Subpath<'_>>,
        cx: &mut Context<Self>,
    ) {
        self.reset_preview(cx);
        let Some(state) = self.vault_session.state.clone() else {
            self.set_current(Some(path));
            return;
        };
        let linked_new_tab = tft_app::workspace::linked_note_opens_new_tab(
            self.panes
                .spec(self.mode())
                .is_some_and(|spec| spec.opens_links_new_tab),
            self.active_tab_pinned(),
            self.current(),
            &path,
            false,
        );
        let kind = tft_formats::FileKind::from_path(&path);
        let plan = tft_app::workspace::plan_document_open(
            kind == tft_formats::FileKind::Markdown,
            kind == tft_formats::FileKind::Graph,
            false,
            linked_new_tab,
            self.current(),
            &path,
        );
        if plan.new_tab {
            self.new_tab(cx);
        }
        // Search is a view a tab shows, not a place a note can open in. The
        // quick switcher runs while the search tab is active; the note must
        // replace the search view instead of opening underneath it. A graph
        // restored from an old layout with no file behaves the same way.
        if self
            .panes
            .spec(self.mode())
            .is_some_and(|spec| spec.reuses_tab_for_document)
        {
            let mode = self.default_mode();
            let active_ix = self.active_group_ix();
            self.state.model.groups[active_ix].set_mode(mode);
        }
        if plan.push_history {
            self.flush_save(cx);
            // The entry being left keeps the state it is being left in, so
            // coming back to it comes back to where the reader was.
            self.record_history_state(cx);
            let entry = HistoryEntry::new(path.clone(), self.mode());
            self.push_history(entry);
            self.layout_persistence.record_open_file(&path);
        }
        self.show_file(&path, &state, cx);
        // Opening a note is a move into the main area, wherever it was asked
        // for: a Files row, a search hit, the switcher, a link, the
        // socket. Obsidian hands the keyboard to the note it just opened, and
        // without this the click that opened it leaves focus on the
        // workspace root, where typing and the arrow keys reach nothing.
        self.request_focus_main(cx);
        if self.current() != Some(path.as_str()) {
            // It did not open, so it is not somewhere to go back to either.
            self.forget_history(&path);
            return;
        }
        if let Some(sub) = subpath {
            self.scroll_to_subpath(&path, &sub, &state, cx);
        }
    }

    // ----- file operations -------------------------------------------------------

    pub(super) fn go_back(&mut self, _: &GoBack, _: &mut Window, cx: &mut Context<Self>) {
        self.record_history_state(cx);
        if let Some(history_ix) = history_step(
            self.history_ix(),
            self.history().len(),
            HistoryDirection::Back,
        ) {
            self.set_history_ix(history_ix);
            self.navigate_history(cx);
        }
    }

    pub(super) fn go_forward(&mut self, _: &GoForward, _: &mut Window, cx: &mut Context<Self>) {
        self.record_history_state(cx);
        if let Some(history_ix) = history_step(
            self.history_ix(),
            self.history().len(),
            HistoryDirection::Forward,
        ) {
            self.set_history_ix(history_ix);
            self.navigate_history(cx);
        }
    }

    pub(super) fn navigate_history(&mut self, cx: &mut Context<Self>) {
        let (Some(state), Some(entry)) = (
            self.vault_session.state.clone(),
            self.history()
                .get(self.history_ix().wrapping_sub(1))
                .cloned(),
        ) else {
            return;
        };
        self.flush_save(cx);
        // Obsidian's history carries the view state, so back/forward restore the note's mode too.
        let active_ix = self.active_group_ix();
        self.state.model.groups[active_ix].set_mode(entry.mode);
        self.show_file(&entry.path, &state, cx);
        if entry.offset > 0 {
            self.reveal_offset(entry.offset, cx);
        }
        self.request_focus_main(cx);
    }

    /// Writes the view state into the entry the history stands on: the
    /// caret or selection while editing.
    pub(super) fn record_history_state(&mut self, cx: &mut Context<Self>) {
        let Some(current) = self.current().map(str::to_owned) else {
            return;
        };
        let (mode, offset) = (self.mode(), self.active_editor().read(cx).selection().start);
        let ix = self.history_ix();
        update_history_entry_state(self.history_mut(), ix, &current, mode, offset);
    }

    /// Writes the editor's buffer back two seconds after the last edit, as Obsidian's autosave does.
    pub(super) fn schedule_save(&mut self, cx: &mut Context<Self>) {
        let generation = self.pending_write.next_generation();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            this.update(cx, |ws, cx| {
                if ws.pending_write.is_current(generation) {
                    ws.flush_save(cx);
                }
            })
            .ok();
        });
        self.pending_write.schedule(task);
    }

    /// Writes the editor's buffer now if dirty, with the file's own line endings and
    /// BOM around the edited text.
    pub fn flush_save(&mut self, cx: &mut Context<Self>) -> bool {
        self.pending_write.cancel();
        let Some(state) = self.vault_session.state.clone() else {
            return true;
        };
        self.panes
            .flush(&crate::pane::pane_host(Some(&state), None), cx);
        let (dirty, name) = {
            let editor = self.active_editor().read(cx);
            (editor.is_dirty(), editor.name.to_string())
        };
        // Only the open note is written back; a buffer that is not a vault file
        // (the synthetic stress note) never touches disk.
        if !dirty || self.current() != Some(name.as_str()) {
            return true;
        }
        let editor = self.active_editor().clone();
        self.write_buffer(&editor, cx)
    }

    /// Flushes every group's editor, not just the active one. Used by quit:
    /// a split's dirty buffer is just as real as the active one.
    pub(super) fn flush_all_saves(&mut self, cx: &mut Context<Self>) -> bool {
        let mut saved = self.flush_save(cx);
        let editors = self
            .state
            .model
            .groups
            .iter()
            .enumerate()
            .map(|(ix, group)| {
                (
                    self.groups[ix].editor.clone(),
                    group.active().and_then(|tab| tab.path.clone()),
                )
            })
            .collect::<Vec<_>>();
        for (editor, path) in editors {
            let (dirty, name) = {
                let editor = editor.read(cx);
                (editor.is_dirty(), editor.name.to_string())
            };
            if dirty && path.as_deref() == Some(name.as_str()) && !self.write_buffer(&editor, cx) {
                saved = false;
            }
        }
        saved
    }

    /// Writes an editor's buffer to its file, unless the file changed or went away underneath it.
    pub(super) fn write_buffer(&mut self, editor: &Entity<Editor>, cx: &mut Context<Self>) -> bool {
        let Some(state) = self.vault_session.state.clone() else {
            return true;
        };
        let Some((name, result)) = Self::save_bound_document(&state, editor, cx) else {
            return true;
        };
        let outcome = match result {
            Ok(WriteStatus::Written) => tft_app::WriteOutcome::Saved { revision: None },
            Ok(WriteStatus::ChangedOnDisk) => tft_app::WriteOutcome::Conflict,
            Ok(WriteStatus::Missing) => tft_app::WriteOutcome::Missing,
            Err(err) => tft_app::WriteOutcome::Failed(err.to_string()),
        };
        let saved = outcome.is_saved();
        match &outcome {
            tft_app::WriteOutcome::Saved { .. } => {}
            tft_app::WriteOutcome::Conflict => self.report(
                format!("{name} changed on disk; not overwritten, your edits are still here"),
                cx,
            ),
            tft_app::WriteOutcome::Missing => self.report(
                format!("{name} was deleted; not recreated, your edits are still here"),
                cx,
            ),
            tft_app::WriteOutcome::Failed(err) => {
                self.report(format!("{name} not saved: {err}"), cx)
            }
        }
        cx.notify();
        saved
    }
}
