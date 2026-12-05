//! Inline editing of the active view header's document title.

use super::render::GroupView;
use super::{inline_field, PaneKind, Workspace};
use gpui::{Context, Hsla, MouseDownEvent, SharedString, Window};
use tft_shared_ui::foundation::theme::{Theme, FONT_UI_SMALL, HEADER_HEIGHT};

pub(super) use tft_shared_ui::component::inline_field::{
    TitleEdit, TitleEditing as TitleEditingState,
};

impl Workspace {
    /// The view header's title, editable where it stands, so a click starts an edit
    /// (see the view-header title is an inline rename field). Painted
    /// as a shaped line so a click lands the caret on a glyph; a leaf with no file is not renamed.
    pub(super) fn render_title(
        &self,
        view: &GroupView,
        title: SharedString,
        color: Hsla,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let mut selection_color = theme.tokens.interactive_accent;
        selection_color.a = if theme.dark { 0.35 } else { 0.25 };
        let caret_color = theme.tokens.text_normal;
        let group = view.id;
        inline_field::render_title(
            cx.entity(),
            title,
            group,
            view.current.clone(),
            color,
            selection_color,
            caret_color,
            FONT_UI_SMALL,
            HEADER_HEIGHT,
            move |this, path, event, window, cx| {
                this.title_clicked(group, path.to_owned(), event, window, cx)
            },
            cx,
        )
    }

    /// A click on a view-header title focuses the field and puts the caret where the
    /// pointer landed; a double click takes the word. A click past the text changes nothing.
    fn title_clicked(
        &mut self,
        group: u64,
        path: String,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(layout) = self.title_editing.layouts.get(&group).cloned() else {
            return;
        };
        // A click in another group's header makes that group active first.
        self.activate_group(group, cx);
        // The field holds the name without its extension, the same stem the rename prompt boxes.
        let name = self.leaf_title(Some(&path), PaneKind::EDITOR).to_string();
        let mut edit = match self.title_editing.editing.take() {
            Some(edit) if edit.group == group && edit.path == path => edit,
            _ => TitleEdit {
                group,
                path,
                editing: inline_field::Editing::new(name),
            },
        };
        let Some(at) = layout.offset_for(event.position, edit.editing.field.text()) else {
            self.title_editing.editing = None;
            return;
        };
        edit.editing
            .field
            .click(at, event.click_count, event.modifiers.shift);
        self.title_editing.editing = Some(edit);
        // The field's focus handle joins the dispatch tree only with the frame that
        // paints it; a click landing before that frame takes the keys next frame.
        let focus = self.title_editing.focus.clone();
        window.focus(&focus, cx);
        window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        cx.notify();
    }

    /// `workspace:edit-file-title`, a tab menu's Rename, and the note just
    /// created: open the active view header's title as a field, selecting the
    /// stem, as Web's title edit does.
    pub(super) fn begin_title_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.active_group_state.current().map(str::to_owned) else {
            return;
        };
        let group = self.active_group_id();
        let name = self.leaf_title(Some(&path), PaneKind::EDITOR).to_string();
        self.title_editing.editing = Some(TitleEdit {
            group,
            path,
            editing: inline_field::Editing::selected(name),
        });
        let focus = self.title_editing.focus.clone();
        window.focus(&focus, cx);
        window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        cx.notify();
    }

    /// Enter in the view-header title: the same validator and link rewrite as the
    /// rename prompt. A refused name leaves the field open and says why.
    fn commit_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.title_editing.editing.take() else {
            return;
        };
        let value = edit.editing.field.text().trim().to_string();
        let to = match self.renamed_path(&edit.path, &value) {
            Ok(to) => to,
            Err(err) => {
                self.title_editing.editing = Some(edit);
                self.report(err, cx);
                return;
            }
        };
        // The keyboard goes back to the view before the rename, which may raise the
        // "Update links?" prompt and want it.
        self.focus_main(window, cx);
        self.rename_with_links(&edit.path, &to, window, cx);
        cx.notify();
    }

    /// Enter in the note's inline title: the same path, validator and link rewrite as
    /// the view-header title.
    pub(super) fn rename_from_inline_title(
        &mut self,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(from) = self.active_group_state.current().map(str::to_owned) else {
            return;
        };
        match self.renamed_path(&from, value.trim()) {
            Ok(to) => self.rename_with_links(&from, &to, window, cx),
            Err(err) => self.report(err, cx),
        }
    }

    /// Escape in the view-header title: the edit is abandoned, as Obsidian's does.
    fn cancel_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_editing.editing.take().is_none() {
            return;
        }
        self.focus_main(window, cx);
        cx.notify();
    }
}

impl inline_field::TitleHost for Workspace {
    fn title_editing(&self) -> &inline_field::TitleEditing {
        &self.title_editing
    }

    fn title_editing_mut(&mut self) -> &mut inline_field::TitleEditing {
        &mut self.title_editing
    }
}

impl inline_field::Host for Workspace {
    fn editing(&mut self) -> Option<&mut inline_field::Editing> {
        self.title_editing
            .editing
            .as_mut()
            .map(|edit| &mut edit.editing)
    }

    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_title(window, cx);
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_title(window, cx);
    }
}

// Typed, composed and pasted text while the view header's title is being
// renamed in place; the handler is registered by the title's own element
// against the title's own focus handle, so it only sees text meant for that
// field. With no field open every method answers as an empty one would.
tft_shared_ui::impl_inline_field_input_handler!(Workspace);
