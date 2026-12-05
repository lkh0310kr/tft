//! A name edited where it is drawn, with no box of its own.
//!
//! Obsidian has two of these and they behave alike: the view header's
//! `.view-header-title`, editable in its resting state, and the file tree's
//! `.nav-file-title-content`, which F2 makes `contenteditable` (see
//! the view-header title is an inline rename field and
//! the 2026-10-25 pass: real drags, and the inline rename
//! committed). A caret sits in running text, typing edits the name while
//! the file keeps its old one, Enter commits and Escape abandons.
//!
//! [`TitleField`] is the text model both share. This is everything above it
//! that GPUI needs -- the shaping and painting, the click that lands the
//! caret, the platform input method's half, and the editing keys -- so the
//! behaviour has one implementation and a host only says where its field is
//! drawn and what committing means.
//!
//! A field is *not* a [`crate::component::text_input::TextInput`]: that widget draws a
//! 30 px bordered box and keeps its caret private, so a click could not land
//! the caret where the pointer was.

use crate::component::text_input;
use crate::component::title_field::{self, TitleField};
use gpui::{
    div, point, prelude::*, px, AnyElement, App, Bounds, ClipboardItem, Context, Entity,
    FocusHandle, Hsla, MouseButton, MouseDownEvent, Pixels, ShapedLine, SharedString,
    UTF16Selection, Window,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

/// The title edit open in one group's view header.
#[derive(Debug, Clone)]
pub struct TitleEdit {
    pub group: u64,
    pub path: String,
    pub editing: Editing,
}

/// The title field state both hosts keep beside their workspace: the field
/// being edited, the input focus and the shaped line for each group.
pub struct TitleEditing {
    pub focus: FocusHandle,
    pub editing: Option<TitleEdit>,
    pub layouts: Rc<RefCell<HashMap<u64, Layout>>>,
}

impl TitleEditing {
    pub fn new(focus: FocusHandle) -> Self {
        Self {
            focus,
            editing: None,
            layouts: Rc::default(),
        }
    }

    /// Opens `group`'s title on `path` with the whole stem selected, as a
    /// command or a newly created note does. The host validates the target
    /// and supplies the stem; focusing is the same for both hosts.
    pub fn begin(
        &mut self,
        group: u64,
        path: String,
        name: String,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.editing = Some(TitleEdit {
            group,
            path,
            editing: Editing::selected(name),
        });
        self.focus_field(window, cx);
    }

    /// A click on a painted title: keeps the open edit for the same target,
    /// otherwise opens one, and puts the caret where the pointer landed. A
    /// click past the text closes the field and answers false.
    pub fn click(
        &mut self,
        group: u64,
        path: String,
        name: String,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let Some(layout) = self.layouts.borrow().get(&group).cloned() else {
            return false;
        };
        let mut edit = match self.editing.take() {
            Some(edit) if edit.group == group && edit.path == path => edit,
            _ => TitleEdit {
                group,
                path,
                editing: Editing::new(name),
            },
        };
        let Some(offset) = layout.offset_for(event.position, edit.editing.field.text()) else {
            self.editing = None;
            return false;
        };
        edit.editing
            .field
            .click(offset, event.click_count, event.modifiers.shift);
        self.editing = Some(edit);
        self.focus_field(window, cx);
        true
    }

    /// Closes the open title edit, if any.
    pub fn cancel(&mut self) -> bool {
        self.editing.take().is_some()
    }

    fn focus_field(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
        let focus = self.focus.clone();
        window.on_next_frame(move |window, cx| window.focus(&focus, cx));
    }
}

/// A field open somewhere: the text being typed into and the composition
/// the platform's input method has in it.
#[derive(Debug, Clone, Default)]
pub struct Editing {
    pub field: TitleField,
    /// The bytes an open composition will replace with its committed text.
    pub marked: Option<Range<usize>>,
}

impl Editing {
    /// A field over `text` with the caret at its end, which is where one
    /// opened by anything but a click starts.
    pub fn new(text: impl Into<String>) -> Editing {
        Editing {
            field: TitleField::new(text),
            marked: None,
        }
    }

    /// A field over `text` with all of it selected, which is the state F2
    /// leaves a tree row in: the probe of 2026-10-25 read the selection as
    /// the whole basename, `Beta` and not `Beta.md`.
    pub fn selected(text: impl Into<String>) -> Editing {
        let mut editing = Editing::new(text);
        editing.field.select_all();
        editing
    }

    /// Where typed or composed text lands: the range the platform named,
    /// else the composition it has open, else the selection -- so a
    /// keystroke with text selected replaces it.
    fn input_range(&self, range_utf16: Option<Range<usize>>) -> Range<usize> {
        let text = self.field.text();
        range_utf16
            .map(|r| {
                title_field::utf16_to_byte(text, r.start)..title_field::utf16_to_byte(text, r.end)
            })
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.field.selection())
    }
}

/// Where a field was last painted and how its text was shaped: what a click
/// is measured against to find the offset it landed on, and what the input
/// method is told when it asks where the text is.
#[derive(Clone)]
pub struct Layout {
    pub bounds: Bounds<Pixels>,
    pub line: ShapedLine,
    pub line_height: Pixels,
    pub scroll_x: Pixels,
}

impl Layout {
    /// The byte offset a press at `position` landed on, or `None` for one
    /// past the end of the text -- which is a press on whatever holds the
    /// field rather than on the field, and changes nothing.
    pub fn offset_for(&self, position: gpui::Point<Pixels>, text: &str) -> Option<usize> {
        let x = position.x - self.bounds.origin.x + self.scroll_x;
        if x > self.line.width + px(4.) {
            return None;
        }
        let mut at = self.line.closest_index_for_x(x).min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        Some(at)
    }
}

/// What a field works out before it paints: the same shaped line the
/// bordered [`crate::component::text_input::TextInput`] uses.
pub use crate::component::text_input::LinePrepaint as Prepaint;

/// Shapes the line a field will paint, and works out how far it has to
/// scroll to keep the caret in view. `editing` is the open field, if the
/// host has one here; with none the text is painted as plain text.
///
/// Call this from a [`gpui::canvas`]'s prepaint, where the text style is
/// the one the field is drawn in.
pub fn shape(
    text: SharedString,
    editing: Option<&Editing>,
    color: Hsla,
    focused: bool,
    bounds: Bounds<Pixels>,
    previous_scroll_x: Pixels,
    window: &mut Window,
) -> Prepaint {
    let cursor = editing.map(|e| e.field.cursor()).unwrap_or(0);
    let selection = editing.map(|e| e.field.selection());
    text_input::shape_line(
        text,
        cursor,
        selection,
        color,
        editing.is_some() && focused,
        bounds,
        previous_scroll_x,
        window,
    )
}

/// Paints the shaped line, its selection and its caret, and returns where
/// it landed so the next click can be measured against it.
pub fn paint(
    prepaint: Prepaint,
    bounds: Bounds<Pixels>,
    selection_color: Hsla,
    caret_color: Hsla,
    window: &mut Window,
    cx: &mut App,
) -> Layout {
    text_input::paint_line(&prepaint, bounds, selection_color, caret_color, window, cx);
    Layout {
        bounds,
        line: prepaint.line,
        line_height: prepaint.line_height,
        scroll_x: prepaint.scroll_x,
    }
}

// ----- the platform input method's half -------------------------------------
//
// Text comes in through GPUI's input handler so IME composition and dead
// keys work, as they do in the crate's other field. Each host registers one
// against its own focus handle and hands these the field it has open; with
// no field open every one of them answers as an empty field would.

pub fn text_for_range(
    editing: &Editing,
    range_utf16: Range<usize>,
    adjusted_range: &mut Option<Range<usize>>,
) -> Option<String> {
    let text = editing.field.text();
    let start = title_field::utf16_to_byte(text, range_utf16.start);
    let end = title_field::utf16_to_byte(text, range_utf16.end);
    adjusted_range
        .replace(title_field::byte_to_utf16(text, start)..title_field::byte_to_utf16(text, end));
    Some(text[start..end].to_string())
}

pub fn selected_text_range(editing: &Editing) -> UTF16Selection {
    let text = editing.field.text();
    let selection = editing.field.selection();
    UTF16Selection {
        range: title_field::byte_to_utf16(text, selection.start)
            ..title_field::byte_to_utf16(text, selection.end),
        reversed: editing.field.reversed(),
    }
}

pub fn marked_text_range(editing: &Editing) -> Option<Range<usize>> {
    let marked = editing.marked.clone()?;
    let text = editing.field.text();
    Some(
        title_field::byte_to_utf16(text, marked.start)
            ..title_field::byte_to_utf16(text, marked.end),
    )
}

pub fn replace_text_in_range(
    editing: &mut Editing,
    range_utf16: Option<Range<usize>>,
    new_text: &str,
) {
    let range = editing.input_range(range_utf16);
    editing.field.replace(range, new_text);
    editing.marked = None;
}

pub fn replace_and_mark_text_in_range(
    editing: &mut Editing,
    range_utf16: Option<Range<usize>>,
    new_text: &str,
    new_selected_range: Option<Range<usize>>,
) {
    let range = editing.input_range(range_utf16);
    let landed = editing.field.replace(range.clone(), new_text);
    let marked = range.start..range.start + landed;
    if let Some(selected) = new_selected_range {
        let at = marked.start + title_field::utf16_to_byte(new_text, selected.end);
        editing.field.move_to(at, false);
    }
    editing.marked = Some(marked);
}

/// Where the composition sits on screen, which is what the input method
/// puts its candidate window beside.
pub fn bounds_for_range(
    editing: &Editing,
    layout: &Layout,
    range_utf16: Range<usize>,
    element_bounds: Bounds<Pixels>,
) -> Bounds<Pixels> {
    let text = editing.field.text();
    let start = title_field::utf16_to_byte(text, range_utf16.start);
    let end = title_field::utf16_to_byte(text, range_utf16.end);
    let x0 = element_bounds.origin.x - layout.scroll_x;
    Bounds::from_corners(
        point(x0 + layout.line.x_for_index(start), element_bounds.origin.y),
        point(
            x0 + layout.line.x_for_index(end),
            element_bounds.origin.y + layout.line_height,
        ),
    )
}

// ----- the editing keys ------------------------------------------------------

/// A view with one inline field open at a time.
pub trait Host: Sized + 'static {
    /// The open field, if there is one.
    fn editing(&mut self) -> Option<&mut Editing>;
    /// Enter: the name is taken.
    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// Escape: the name is left as it was.
    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>);
}

/// Binds the crate's field keys to the host's open field. They are the
/// same actions [`crate::component::text_input`] declares under the same key context,
/// so a field edited in place and one edited in a box take the same keys.
///
/// Attach this to the element that tracks the field's focus handle, and
/// give that element `key_context("TextInput")`.
pub fn bind_keys<T: Host, E: InteractiveElement>(el: E, cx: &mut Context<T>) -> E {
    el.on_action(
        cx.listener(|this, _: &text_input::Left, _, cx| apply(this, cx, |f| f.step(false, false))),
    )
    .on_action(
        cx.listener(|this, _: &text_input::Right, _, cx| apply(this, cx, |f| f.step(true, false))),
    )
    .on_action(cx.listener(|this, _: &text_input::SelectLeft, _, cx| {
        apply(this, cx, |f| f.step(false, true))
    }))
    .on_action(cx.listener(|this, _: &text_input::SelectRight, _, cx| {
        apply(this, cx, |f| f.step(true, true))
    }))
    .on_action(cx.listener(|this, _: &text_input::WordLeft, _, cx| {
        apply(this, cx, |f| f.step_word(false, false))
    }))
    .on_action(cx.listener(|this, _: &text_input::WordRight, _, cx| {
        apply(this, cx, |f| f.step_word(true, false))
    }))
    .on_action(cx.listener(|this, _: &text_input::SelectWordLeft, _, cx| {
        apply(this, cx, |f| f.step_word(false, true))
    }))
    .on_action(cx.listener(|this, _: &text_input::SelectWordRight, _, cx| {
        apply(this, cx, |f| f.step_word(true, true))
    }))
    .on_action(cx.listener(|this, _: &text_input::Home, _, cx| {
        apply(this, cx, |f| f.move_to_edge(false, false))
    }))
    .on_action(cx.listener(|this, _: &text_input::End, _, cx| {
        apply(this, cx, |f| f.move_to_edge(true, false))
    }))
    .on_action(cx.listener(|this, _: &text_input::SelectHome, _, cx| {
        apply(this, cx, |f| f.move_to_edge(false, true))
    }))
    .on_action(cx.listener(|this, _: &text_input::SelectEnd, _, cx| {
        apply(this, cx, |f| f.move_to_edge(true, true))
    }))
    .on_action(
        cx.listener(|this, _: &text_input::SelectAll, _, cx| apply(this, cx, |f| f.select_all())),
    )
    .on_action(
        cx.listener(|this, _: &text_input::Backspace, _, cx| apply(this, cx, |f| f.backspace())),
    )
    .on_action(cx.listener(|this, _: &text_input::Delete, _, cx| apply(this, cx, |f| f.delete())))
    .on_action(
        cx.listener(|this, _: &text_input::DeleteWordBackward, _, cx| {
            apply(this, cx, |f| f.delete_word_back())
        }),
    )
    .on_action(cx.listener(|this, _: &text_input::Clear, _, cx| {
        apply(this, cx, |f| {
            f.select_all();
            f.insert("");
        })
    }))
    .on_action(cx.listener(|this, _: &text_input::Copy, _, cx| copy(this, false, cx)))
    .on_action(cx.listener(|this, _: &text_input::Cut, _, cx| copy(this, true, cx)))
    .on_action(cx.listener(|this, _: &text_input::Paste, _, cx| paste(this, cx)))
    .on_action(cx.listener(|this, _: &text_input::Submit, window, cx| this.commit(window, cx)))
    .on_action(cx.listener(|this, _: &text_input::Cancel, window, cx| this.cancel(window, cx)))
    // Ctrl+E in a field is swallowed rather than toggling the mode behind
    // it, as it is in every other field here.
    .on_action(cx.listener(|_, _: &text_input::Swallow, _, _| {}))
}

/// Applies an editing key to the open field. Any edit drops the
/// composition: what the input method was holding is no longer what is
/// there.
pub fn apply<T: Host>(this: &mut T, cx: &mut Context<T>, f: impl FnOnce(&mut TitleField)) {
    if let Some(editing) = this.editing() {
        f(&mut editing.field);
        editing.marked = None;
        cx.notify();
    }
}

fn copy<T: Host>(this: &mut T, cut: bool, cx: &mut Context<T>) {
    let Some(editing) = this.editing() else {
        return;
    };
    let range = editing.field.selection();
    if range.is_empty() {
        return;
    }
    let text = editing.field.text()[range.clone()].to_string();
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    if cut {
        if let Some(editing) = this.editing() {
            editing.field.replace(range, "");
            editing.marked = None;
            cx.notify();
        }
    }
}

fn paste<T: Host>(this: &mut T, cx: &mut Context<T>) {
    let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
        return;
    };
    apply(this, cx, |f| f.insert(&text));
}

/// Draws a view header's inline title and wires its click, focus and input
/// method. The host supplies the title's text, the group and path, its
/// colours and the click transition.
#[allow(
    clippy::too_many_arguments,
    reason = "the call carries the header's shape at this boundary"
)]
pub fn render_title<T: Host + gpui::EntityInputHandler>(
    entity: Entity<T>,
    title_editing: &TitleEditing,
    title: SharedString,
    group: u64,
    path: Option<String>,
    color: Hsla,
    selection_color: Hsla,
    caret_color: Hsla,
    font_size: f32,
    height: f32,
    on_click: impl Fn(&mut T, &str, &MouseDownEvent, &mut Window, &mut Context<T>) + 'static,
    cx: &mut Context<T>,
) -> AnyElement {
    let editing = title_editing
        .editing
        .as_ref()
        .filter(|edit| edit.group == group)
        .map(|edit| edit.editing.clone());
    let is_editing = editing.is_some();
    let focus = title_editing.focus.clone();
    let paint_focus = focus.clone();
    let shape_focus = focus.clone();
    let paint_entity = entity.clone();
    let layouts = title_editing.layouts.clone();
    let scroll_x = layouts
        .borrow()
        .get(&group)
        .map(|layout| layout.scroll_x)
        .unwrap_or(px(0.));
    let paint_editing = editing;
    let body = gpui::canvas(
        move |bounds, window, _cx| {
            let text: SharedString = paint_editing
                .as_ref()
                .map(|editing| editing.field.text().to_owned())
                .unwrap_or_else(|| title.clone().to_string())
                .into();
            shape(
                text,
                paint_editing.as_ref(),
                color,
                shape_focus.is_focused(window),
                bounds,
                scroll_x,
                window,
            )
        },
        move |bounds, prepaint, window, cx| {
            if is_editing {
                window.handle_input(
                    &paint_focus,
                    gpui::ElementInputHandler::new(bounds, paint_entity.clone()),
                    cx,
                );
            }
            let layout = paint(prepaint, bounds, selection_color, caret_color, window, cx);
            layouts.borrow_mut().insert(group, layout);
        },
    )
    .size_full();
    let mut host = div()
        .id(("view-title", group))
        .flex_1()
        .min_w_0()
        .h(px(height))
        .flex()
        .items_center()
        .overflow_hidden()
        .text_size(px(font_size))
        .text_color(color)
        .child(body);
    if let Some(path) = path {
        host = host.cursor_text().on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                on_click(this, &path, event, window, cx)
            }),
        );
    }
    if !is_editing {
        return host.into_any_element();
    }
    let host = host.track_focus(&focus).key_context("TextInput");
    bind_keys(host, cx).into_any_element()
}

/// Implements the field's commit/cancel bridge for a host whose
/// `title_editing: inline_field::TitleEditing` is the open field and which
/// has `commit_title`/`cancel_title` methods.
#[macro_export]
macro_rules! impl_inline_field_host {
    ($host:ty) => {
        impl $crate::component::inline_field::Host for $host {
            fn editing(&mut self) -> Option<&mut $crate::component::inline_field::Editing> {
                self.title_editing
                    .editing
                    .as_mut()
                    .map(|edit| &mut edit.editing)
            }

            fn commit(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
                self.commit_title(window, cx);
            }

            fn cancel(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
                self.cancel_title(window, cx);
            }
        }
    };
}

/// Implements the platform input-method bridge for a host whose
/// `title_editing: inline_field::TitleEditing` is the one open field.
/// The host's struct must be the entity that owns that state.
#[macro_export]
macro_rules! impl_inline_field_input_handler {
    ($host:ty) => {
        impl gpui::EntityInputHandler for $host {
            fn text_for_range(
                &mut self,
                range_utf16: std::ops::Range<usize>,
                adjusted_range: &mut Option<std::ops::Range<usize>>,
                _window: &mut gpui::Window,
                _cx: &mut gpui::Context<Self>,
            ) -> Option<String> {
                $crate::component::inline_field::text_for_range(
                    &self.title_editing.editing.as_ref()?.editing,
                    range_utf16,
                    adjusted_range,
                )
            }

            fn selected_text_range(
                &mut self,
                _ignore_disabled_input: bool,
                _window: &mut gpui::Window,
                _cx: &mut gpui::Context<Self>,
            ) -> Option<gpui::UTF16Selection> {
                Some($crate::component::inline_field::selected_text_range(
                    &self.title_editing.editing.as_ref()?.editing,
                ))
            }

            fn marked_text_range(
                &self,
                _window: &mut gpui::Window,
                _cx: &mut gpui::Context<Self>,
            ) -> Option<std::ops::Range<usize>> {
                $crate::component::inline_field::marked_text_range(
                    &self.title_editing.editing.as_ref()?.editing,
                )
            }

            fn unmark_text(&mut self, _window: &mut gpui::Window, _cx: &mut gpui::Context<Self>) {
                if let Some(edit) = self.title_editing.editing.as_mut() {
                    edit.editing.marked = None;
                }
            }

            fn replace_text_in_range(
                &mut self,
                range_utf16: Option<std::ops::Range<usize>>,
                new_text: &str,
                _window: &mut gpui::Window,
                cx: &mut gpui::Context<Self>,
            ) {
                let Some(edit) = self.title_editing.editing.as_mut() else {
                    return;
                };
                $crate::component::inline_field::replace_text_in_range(
                    &mut edit.editing,
                    range_utf16,
                    new_text,
                );
                cx.notify();
            }

            fn replace_and_mark_text_in_range(
                &mut self,
                range_utf16: Option<std::ops::Range<usize>>,
                new_text: &str,
                new_selected_range: Option<std::ops::Range<usize>>,
                _window: &mut gpui::Window,
                cx: &mut gpui::Context<Self>,
            ) {
                let Some(edit) = self.title_editing.editing.as_mut() else {
                    return;
                };
                $crate::component::inline_field::replace_and_mark_text_in_range(
                    &mut edit.editing,
                    range_utf16,
                    new_text,
                    new_selected_range,
                );
                cx.notify();
            }

            fn bounds_for_range(
                &mut self,
                range_utf16: std::ops::Range<usize>,
                element_bounds: gpui::Bounds<gpui::Pixels>,
                _window: &mut gpui::Window,
                _cx: &mut gpui::Context<Self>,
            ) -> Option<gpui::Bounds<gpui::Pixels>> {
                let edit = self.title_editing.editing.as_ref()?;
                let layouts = self.title_editing.layouts.borrow();
                let layout = layouts.get(&edit.group)?;
                Some($crate::component::inline_field::bounds_for_range(
                    &edit.editing,
                    layout,
                    range_utf16,
                    element_bounds,
                ))
            }

            fn character_index_for_point(
                &mut self,
                _point: gpui::Point<gpui::Pixels>,
                _window: &mut gpui::Window,
                _cx: &mut gpui::Context<Self>,
            ) -> Option<usize> {
                None
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F2 on a tree row selects the whole name, so the first keystroke
    /// replaces it: the 2026-10-25 pass read the selection as `Beta` on
    /// `Beta.md` and `cover` on `cover.png` -- the basename, never the
    /// extension.
    #[test]
    fn a_field_opened_on_a_row_has_the_whole_name_selected() {
        let editing = Editing::selected("Beta");
        assert_eq!(editing.field.selection(), 0..4);
        assert!(editing.field.has_selection());
        // A field opened by anything but a click starts at the end with
        // nothing selected, which is the view header's resting state.
        assert_eq!(Editing::new("Beta").field.selection(), 4..4);
    }

    /// Typed text lands on the selection when the platform names no range,
    /// which is how the first keystroke after F2 replaces the name.
    #[test]
    fn typed_text_replaces_what_is_selected() {
        let mut editing = Editing::selected("Beta");
        replace_text_in_range(&mut editing, None, "Gamma");
        assert_eq!(editing.field.text(), "Gamma");
        assert_eq!(editing.marked, None);
    }

    /// An input method's composition is replaced by its next one rather
    /// than appended to, and committing it leaves no composition behind.
    #[test]
    fn a_composition_replaces_the_one_before_it() {
        let mut editing = Editing::new("");
        replace_and_mark_text_in_range(&mut editing, None, "n", None);
        assert_eq!(editing.field.text(), "n");
        assert_eq!(editing.marked, Some(0..1));
        replace_and_mark_text_in_range(&mut editing, None, "ni", None);
        assert_eq!(editing.field.text(), "ni");
        assert_eq!(editing.marked, Some(0..2));
        replace_text_in_range(&mut editing, None, "に");
        assert_eq!(editing.field.text(), "に");
        assert_eq!(editing.marked, None);
    }
}
