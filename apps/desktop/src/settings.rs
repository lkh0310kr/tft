//! The Settings window: Appearance and Editor, read from `.tft/`.
//! Controls emit [`SettingChange`] and the workspace merges the file.

use crate::workspace::{window_title_row, VaultState, WindowCorners};
use gpui::{
    actions, div, prelude::*, px, App, Context, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyBinding, ScrollHandle, SharedString, Window,
};
use std::rc::Rc;
use std::sync::Arc;
use tft_shared_ui::foundation::theme::Theme;

actions!(settings, [Close]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Close, Some("Settings"))]);
}

/// A dropdown's options: what each row reads and what it writes.
///
/// The labels are Obsidian's, as the Settings tab shows them; the values
/// are what it puts in the file.
type Options = &'static [(&'static str, &'static str)];

/// A setting that is not a toggle: the key it writes and the one pair of
/// accessors its control reads through and writes through, so what a row
/// shows and what it writes cannot drift apart.
#[derive(Clone, Copy)]
struct Typed {
    key: &'static str,
    options: Options,
    /// The value in the file now, as one of `options`' written values.
    read: fn(&VaultState) -> String,
    /// The file with this setting set to `value`.
    write: fn(&VaultState, &str) -> SettingChange,
}

impl Typed {}

impl PartialEq for Typed {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Eq for Typed {}

impl std::fmt::Debug for Typed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Typed").field("key", &self.key).finish()
    }
}

const BASE_COLOR_SCHEME: Typed = Typed {
    key: tft_app::settings::BASE_COLOR_SCHEME.key,
    options: tft_app::settings::BASE_COLOR_SCHEME.options,
    read: |state| {
        state
            .appearance()
            .theme
            .clone()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| tft_app::settings::BASE_COLOR_SCHEME.default.to_string())
    },
    write: |state, value| {
        let mut next = state.appearance().clone();
        next.theme = Some(value.to_string());
        SettingChange::Appearance(next)
    },
};

/// Every dropdown that writes.
const TYPED_ALL: &[Typed] = &[BASE_COLOR_SCHEME];

pub use tft_app::vault_state::SettingChange;

pub use tft_app::settings::toggle_light_dark;

/// The on/off settings the shared catalog names. Values read through the
/// same key they write, so a row cannot show one setting and change another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToggleKey {
    AlwaysUpdateLinks,
    PreviewEditor,
    PreviewFiles,
    PreviewTabHeader,
}

impl ToggleKey {
    const ALL: [ToggleKey; 4] = [
        ToggleKey::AlwaysUpdateLinks,
        ToggleKey::PreviewEditor,
        ToggleKey::PreviewFiles,
        ToggleKey::PreviewTabHeader,
    ];

    fn shared(self) -> tft_app::settings::Toggle {
        match self {
            Self::AlwaysUpdateLinks => tft_app::settings::ALWAYS_UPDATE_LINKS,
            Self::PreviewEditor => tft_app::settings::PAGE_PREVIEW_EDITOR,
            Self::PreviewFiles => tft_app::settings::PAGE_PREVIEW_FILES,
            Self::PreviewTabHeader => tft_app::settings::PAGE_PREVIEW_TAB_HEADER,
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|toggle| toggle.shared().key == key)
    }

    fn write(self, state: &VaultState, on: bool) -> SettingChange {
        match self {
            Self::AlwaysUpdateLinks => {
                let mut app = state.app().clone();
                app.always_update_links = Some(on);
                SettingChange::App(app)
            }
            _ => {
                let mut preview = state.page_preview().clone();
                self.shared().set_preview(&mut preview, on);
                SettingChange::PagePreview(preview)
            }
        }
    }
}

/// Whether an open dropdown swallows this click, which closes it and spends
/// the click: the one gesture does not also do what it landed on. The next
/// click, with nothing open, goes through.
fn popover_swallows_click(menu: &mut Option<&'static str>) -> bool {
    menu.take().is_some()
}

/// What Escape closes, innermost first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Escape {
    /// An open dropdown's option list.
    Popover,
    /// The modal itself, when nothing inside it is open.
    Modal,
}

/// Escape takes the innermost thing open: an open dropdown, then a page,
/// and the modal only when neither is. Obsidian's dropdown is a native
/// `<select>`, so Escape over an open option list closes the list and
/// leaves the dialog where it was.
fn escape_closes(popover_open: bool) -> Escape {
    if popover_open {
        Escape::Popover
    } else {
        Escape::Modal
    }
}

pub enum SettingsEvent {
    Close,
    /// A control changed a setting: the config file to write, with the one
    /// key changed. The workspace writes it and applies what it can. Boxed
    /// because a whole `AppConfig` dwarfs the other events.
    Changed(Box<SettingChange>),
}

pub struct SettingsView {
    focus_handle: FocusHandle,
    state: Option<Arc<VaultState>>,
    /// Where the list was scrolled to.
    items_scroll: ScrollHandle,
    /// The dropdown whose options are showing, by the key it writes.
    menu: Option<&'static str>,
    /// Which window corners the panel rounds, read off the window each
    /// render, under the frame's title row.
    corners: WindowCorners,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

impl Focusable for SettingsView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SettingsView {
    pub fn new(cx: &mut Context<Self>) -> SettingsView {
        SettingsView {
            focus_handle: cx.focus_handle(),
            state: None,
            items_scroll: ScrollHandle::new(),
            menu: None,
            corners: WindowCorners::default(),
        }
    }

    pub fn set_state(&mut self, state: Arc<VaultState>, cx: &mut Context<Self>) {
        self.state = Some(state);
        cx.notify();
    }

    /// What the list has in hand, for the control socket's state dump. A
    /// dropdown and a text field are reported by the config key they write.
    fn close_action(&mut self, _: &Close, _window: &mut Window, cx: &mut Context<Self>) {
        match escape_closes(self.menu.is_some()) {
            Escape::Popover => {
                self.menu = None;
                cx.notify();
            }
            Escape::Modal => {
                self.dismiss_open_controls(cx);
                cx.emit(SettingsEvent::Close);
            }
        }
    }

    fn close_from_frame(&mut self, cx: &mut Context<Self>) {
        self.dismiss_open_controls(cx);
        cx.emit(SettingsEvent::Close);
    }

    fn dismiss_open_controls(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    /// Whether this click was spent closing an open dropdown, and so must
    /// not also do whatever it landed on.
    ///
    /// Obsidian's dropdown is a native `<select>`, whose option list is the
    /// platform's own window: the click that dismisses it never reaches the
    /// page, so the toggle under it does not flip. TFT's popover is part
    /// of the same window, so the rule has to be spelled out — every
    /// clickable in the modal asks this first, the popover's own option rows
    /// excepted, since a click there is the pick.
    fn click_dismissed_a_popover(&mut self, cx: &mut Context<Self>) -> bool {
        if !popover_swallows_click(&mut self.menu) {
            return false;
        }
        cx.notify();
        true
    }

    // ----- the shared settings list --------------------------------------

    /// Every setting, in one list: Appearance heading, then the shared rows.
    fn settings_rows(&self) -> Vec<tft_shared_ui::component::settings::SettingsRow> {
        use tft_shared_ui::component::settings::{SettingsChoice, SettingsRow, SettingsToggle};
        let Some(state) = self.state.as_ref() else {
            return vec![SettingsRow::Heading("No vault is open".into())];
        };
        let mut rows = vec![SettingsRow::Heading("Appearance".into())];
        rows.extend(
            tft_app::settings::rows(&state.appearance(), &state.app(), &state.page_preview())
                .into_iter()
                .map(|row| match row {
                    tft_app::settings::SettingRow::Choice { choice, selected } => {
                        SettingsRow::Choice(SettingsChoice {
                            key: choice.key,
                            name: choice.name.into(),
                            desc: choice.desc.into(),
                            options: choice
                                .options
                                .iter()
                                .map(|(label, _)| SharedString::from(*label))
                                .collect(),
                            selected,
                            open: self.menu == Some(choice.key),
                        })
                    }
                    tft_app::settings::SettingRow::Toggle { toggle, on } => {
                        SettingsRow::Toggle(SettingsToggle {
                            key: toggle.key,
                            name: toggle.name.into(),
                            desc: toggle.desc.into(),
                            on,
                        })
                    }
                }),
        );
        rows
    }

    fn handle_settings_event(
        &mut self,
        event: tft_shared_ui::component::settings::SettingsEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        use tft_shared_ui::component::settings::SettingsEvent;
        match event {
            SettingsEvent::OpenChoice(key) => {
                // A click with a popover open is spent closing it; a second
                // click on the same trigger closes it too.
                if self.click_dismissed_a_popover(cx) {
                    return;
                }
                self.menu = Some(key);
                cx.notify();
            }
            SettingsEvent::PickChoice(key, option) => {
                let Some(typed) = TYPED_ALL.iter().find(|typed| typed.key == key).copied() else {
                    return;
                };
                self.pick(typed, option, window, cx);
            }
            SettingsEvent::Toggle(key, on) => {
                if self.click_dismissed_a_popover(cx) {
                    return;
                }
                let Some(key) = ToggleKey::from_key(key) else {
                    return;
                };
                self.pick_toggle(key, on, window, cx);
            }
        }
    }

    /// Flips one on/off setting through the same key its row reads.
    fn pick_toggle(&mut self, key: ToggleKey, on: bool, _window: &Window, cx: &mut Context<Self>) {
        let Some(state) = self.state.clone() else {
            return;
        };
        let change = key.write(&state, on);
        cx.emit(SettingsEvent::Changed(Box::new(change)));
        cx.notify();
    }

    /// Opens the dropdown that writes `key`, for `--menu`: clicking one is
    /// what does it in the app.
    pub fn open_menu(&mut self, key: &str, cx: &mut Context<Self>) {
        self.menu = TYPED_ALL.iter().find(|t| t.key == key).map(|t| t.key);
        cx.notify();
    }

    /// Writes the option a dropdown's row names. The value comes from the
    /// same table the control reads through, so the two cannot drift.
    fn pick(&mut self, typed: Typed, option: usize, _window: &Window, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(state) = self.state.clone() else {
            return;
        };
        let Some((_, value)) = typed.options.get(option) else {
            return;
        };
        if (typed.read)(&state) != *value {
            cx.emit(SettingsEvent::Changed(Box::new((typed.write)(
                &state, value,
            ))));
        }
        cx.notify();
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>().clone();
        self.corners = WindowCorners::of(window);
        let rows = self.settings_rows();
        let view = cx.entity().downgrade();
        let on: tft_shared_ui::component::settings::SettingsCallback =
            Rc::new(move |event, window, cx| {
                view.update(cx, |this, cx| this.handle_settings_event(event, window, cx))
                    .ok();
            });
        let body = div()
            .id("settings-items")
            .overflow_y_scroll()
            .track_scroll(&self.items_scroll)
            .size_full()
            .children(tft_shared_ui::component::settings::settings_rows(
                rows, on, &theme,
            ))
            .into_any_element();
        // The title row sits over the content column alone, as the vault
        // manager's does over its splash: the nav runs the full height and
        // meets the top-left corner itself. The row is the content's own
        // ground rather than a bar, and its close goes through the panel,
        // so an open field is written first.
        let view = cx.entity().downgrade();
        let title_row = window_title_row(
            "Settings",
            theme.tokens.background_primary,
            &theme,
            window,
            move |_, cx| {
                view.update(cx, |view, cx| view.close_from_frame(cx)).ok();
            },
        );
        div()
            .id("settings")
            .key_context("Settings")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::close_action))
            .on_click(cx.listener(|this, _, _, cx| this.dismiss_open_controls(cx)))
            // The backdrop is outside the panel, and it closes the modal on
            // mouse up; writing on the way down is what keeps a click there
            // from losing what was typed.
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.dismiss_open_controls(cx)))
            .flex()
            .flex_col()
            // The panel fills its window, which the desktop sizes: no
            // border, rounding or shadow of its own, because the frame
            // around it is the real one.
            .size_full()
            .relative()
            .bg(theme.tokens.background_primary)
            .map(|d| self.corners.apply(d))
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .map(|d| self.corners.right().apply(d))
                    .children(title_row)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .px_6()
                            .pb_4()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .pt_2()
                            .pb_2()
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.tokens.text_normal)
                                    .child("Settings"),
                            ),
                    )
                    .child(
                        div()
                            .mb_2()
                            .px_3()
                            .py(px(6.))
                            .rounded_sm()
                            .bg(theme.tokens.background_modifier_hover)
                            .text_size(px(11.))
                            .text_color(theme.tokens.text_muted)
                            .child("Changes are written to the vault's .tft folder as you use them."),
                    )
                    .child(div().flex_1().min_h_0().child(body)),
                    ),
            )
    }
}
