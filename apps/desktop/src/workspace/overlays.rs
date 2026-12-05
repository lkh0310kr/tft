//! Desktop notices, modal overlays, menu focus handoff, and pane visibility.

use super::{ChooserPurpose, PendingOp, Workspace};
use gpui::{div, prelude::*, px, Context, Pixels, SharedString, Window};
use tft_app::prompt::PromptSpec;
use tft_shared_ui::foundation::theme::Theme;

/// The modal overlay currently shown by the Desktop workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Modal {
    None,
    Prompt,
    Chooser(ChooserPurpose),
}

/// Modal selection and the window it is anchored to share one overlay lifecycle.
pub(super) struct OverlayState {
    pub(super) modal: Modal,
    /// `None` while no modal/menu is up; `Some(None)` anchors to the vault window.
    pub(super) window: Option<Option<u64>>,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self {
            modal: Modal::None,
            window: None,
        }
    }
}

impl Workspace {
    pub(super) fn open_prompt(
        &mut self,
        op: PendingOp,
        spec: PromptSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prompt.pending = Some(op);
        self.close_editor_suggest(cx);
        self.switcher_state.close();
        self.overlay.modal = Modal::Prompt;
        self.prompt
            .view
            .update(cx, |p, cx| p.open(spec, window, cx));
        cx.notify();
    }

    /// Shows a message that expires on its own, the way Obsidian's Notice does; the
    /// status text keeps only what stays true.
    pub(super) fn report(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        let home = self.window_of_group(self.active_group_id());
        let id = self.feedback.notices.push(message.into(), home);
        tft_app::notices::schedule_expiry(cx, move |ws, _| {
            ws.feedback.notices.expire(id);
        });
        cx.notify();
    }

    /// The window the modal or file menu that is up draws in, latching it
    /// on the first ask: the active group's window, which is where the keys
    /// or the click that raised it were. A window closed since reads as the
    /// vault window, so an overlay never goes undrawn. A window counts as
    /// there while it has a node and a handle: reading the handle would
    /// fail inside that window's own render, where its root is leased.
    pub(super) fn overlay_home(&mut self) -> Option<u64> {
        if !self.modal_open() && self.file_menu_state.menu.is_none() {
            self.overlay.window = None;
            return None;
        }
        let home = match self.overlay.window {
            Some(home) => home,
            None => {
                let home = self.window_of_group(self.active_group_id());
                self.overlay.window = Some(home);
                home
            }
        };
        home.filter(|id| self.popout_open(*id))
    }

    /// Whether popout `id` is open: it has a node and a handle. Reading
    /// the handle would fail inside that window's own render, where its
    /// root is leased, so the handle stands for the window.
    pub(super) fn popout_open(&self, id: u64) -> bool {
        self.windows
            .iter()
            .any(|w| w.id == id && w.handle.is_some())
    }

    /// The notices window `here` draws, stacked in its bottom-right corner
    /// (`bottom` above the edge: the vault window clears its status text).
    /// Obsidian reports an outcome with a Notice in the corner rather
    /// than in the status text, and the probe notes put it bottom right.
    pub(super) fn render_notices(
        &self,
        here: Option<u64>,
        bottom: Pixels,
        theme: &Theme,
        _cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let open = |id| self.popout_open(id);
        let mut shown = self.feedback.notices.in_window(here, &open).peekable();
        shown.peek()?;
        Some(
            div()
                .absolute()
                .bottom(bottom)
                .right(px(16.))
                .flex()
                .flex_col()
                .items_end()
                .gap_1()
                .children(shown.map(|notice| {
                    tft_shared_ui::specific::workspace::notice_toast(notice.text.clone(), theme)
                }))
                .into_any_element(),
        )
    }

    /// Hands the keyboard to an open menu, or back from a closed one, in
    /// window `here`: the file menu in the window it draws in, the panes'
    /// sort menus in the vault window, which alone has the panes. A window
    /// the menu is not in leaves the focus alone, or its "closed" would
    /// throw away the other window's place to go back to.
    pub(super) fn sync_menu_focus(
        &mut self,
        here: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let home = self.overlay_home();
        let open = self.file_menu_state.menu.is_some() && home == here;
        if open {
            self.file_menu_state.window = here;
            self.file_menu_state.focus.sync(true, window, cx);
        } else if self.file_menu_state.window == here {
            self.file_menu_state.focus.sync(false, window, cx);
        }
    }

    /// The modal that is up, centred near the top of window `here` when it
    /// is the window the modal belongs to.
    ///
    /// Every overlay occludes: a modal in Obsidian owns the pointer as
    /// well as the keyboard, and without this the editor's raw window
    /// listeners take the mouse-down that landed on the modal and focus
    /// the note behind it, leaving the modal visible but keyboard-dead.
    /// Occluding costs nothing a modal wants — a click outside still
    /// reaches each list modal's `on_mouse_down_out`, which is bounds
    /// based rather than hitbox based, and Settings closes on its own
    /// backdrop click.
    pub(super) fn render_modal_overlay(&mut self, here: Option<u64>) -> Option<gpui::AnyElement> {
        if self.overlay_home() != here {
            return None;
        }
        if !self.modal_open() {
            return None;
        }
        let child: gpui::AnyElement = if self.switcher_state.is_open() {
            self.switcher.clone().into_any_element()
        } else {
            match self.overlay.modal {
                Modal::None => return None,
                Modal::Chooser(_) => self.chooser.clone().into_any_element(),
                Modal::Prompt => self.prompt.view.clone().into_any_element(),
            }
        };
        Some(
            div()
                .occlude()
                .absolute()
                .inset_0()
                .flex()
                .flex_row()
                .justify_center()
                .items_start()
                .pt(px(90.))
                .child(child)
                .into_any_element(),
        )
    }

    /// A modal going up takes the autocompletion popup down with it: the
    /// popup would otherwise stay painted under the modal, still holding
    /// the keys it binds.
    pub(super) fn close_editor_suggest(&mut self, cx: &mut Context<Self>) {
        self.active_editor().update(cx, |e, cx| e.close_suggest(cx));
    }

    pub(super) fn close_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let had_switcher = self.switcher_state.is_open();
        self.switcher_state.close();
        self.switcher_state.take_restore_focus();
        if self.overlay.modal != Modal::None || had_switcher {
            self.overlay.modal = Modal::None;
            let mode = self.mode();
            self.set_mode(mode, window, cx);
        }
    }

    /// Any modal or the quick switcher owns the keyboard.
    pub(super) fn modal_open(&self) -> bool {
        self.overlay.modal != Modal::None || self.switcher_state.is_open()
    }
}
