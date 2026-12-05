//! The settings list both hosts draw: headings, a dropdown choice and on/off
//! rows. The host owns the config and says what a click means.

use gpui::{deferred, div, prelude::*, px, AnyElement, App, SharedString, Stateful, Window};
use std::rc::Rc;

use tft_shared_ui::component::controls;
use tft_shared_ui::foundation::theme::Theme;

#[derive(Debug, Clone)]
pub struct SettingsChoice {
    pub key: &'static str,
    pub name: SharedString,
    pub desc: SharedString,
    pub options: Vec<SharedString>,
    pub selected: usize,
    pub open: bool,
}

#[derive(Debug, Clone)]
pub struct SettingsToggle {
    pub key: &'static str,
    pub name: SharedString,
    pub desc: SharedString,
    pub on: bool,
}

#[derive(Debug, Clone)]
pub enum SettingsRow {
    Heading(SharedString),
    Choice(SettingsChoice),
    Toggle(SettingsToggle),
}

/// What a settings row was clicked for. The host applies it to its config.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsEvent {
    OpenChoice(&'static str),
    PickChoice(&'static str, usize),
    Toggle(&'static str, bool),
}

pub type SettingsCallback = Rc<dyn Fn(SettingsEvent, &mut Window, &mut App)>;

/// The shared catalog converted to drawable rows, with the currently open
/// choice keyed by `open`.
pub fn rows_from_settings(
    appearance: &tft_formats::config::AppearanceConfig,
    app: &tft_formats::config::AppConfig,
    preview: &tft_formats::config::PagePreviewConfig,
    open: Option<&str>,
) -> Vec<SettingsRow> {
    let mut rows = vec![SettingsRow::Heading("Appearance".into())];
    rows.extend(
        crate::settings::rows(appearance, app, preview)
            .into_iter()
            .map(|row| match row {
                crate::settings::SettingRow::Choice { choice, selected } => {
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
                        open: open == Some(choice.key),
                    })
                }
                crate::settings::SettingRow::Toggle { toggle, on } => {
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

/// Draws `rows` in order. The caller attaches the returned elements to its
/// own list or panel.
pub fn settings_rows(
    rows: Vec<SettingsRow>,
    on: SettingsCallback,
    theme: &Theme,
) -> Vec<AnyElement> {
    rows.into_iter()
        .map(|row| match row {
            SettingsRow::Heading(name) => heading(name, theme),
            SettingsRow::Choice(choice) => choice_row(choice, on.clone(), theme),
            SettingsRow::Toggle(toggle) => toggle_row(toggle, on.clone(), theme),
        })
        .collect()
}

fn heading(name: SharedString, theme: &Theme) -> AnyElement {
    div()
        .pt_5()
        .pb_1()
        .text_size(px(15.))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(theme.tokens.text_normal)
        .child(name)
        .into_any_element()
}

fn row_shell(
    id: SharedString,
    name: SharedString,
    desc: SharedString,
    control: AnyElement,
    theme: &Theme,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_6()
        .py(px(10.))
        .border_t_1()
        .border_color(theme.tokens.background_modifier_border)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w_0()
                .flex_1()
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(theme.tokens.text_normal)
                        .child(name),
                )
                .when(!desc.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.tokens.text_muted)
                            .child(desc),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_shrink_0()
                .child(control),
        )
        .into_any_element()
}

fn choice_row(choice: SettingsChoice, on: SettingsCallback, theme: &Theme) -> AnyElement {
    let value = choice
        .options
        .get(choice.selected)
        .cloned()
        .unwrap_or_default();
    let shown = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_2()
        .py(px(3.))
        .rounded_sm()
        .bg(theme.tokens.dropdown_background)
        .border_1()
        .border_color(theme.tokens.background_modifier_border)
        .text_size(px(12.))
        .text_color(theme.tokens.text_normal)
        .child(value)
        .child(div().text_color(theme.tokens.text_muted).child("▾"));
    let key = choice.key;
    let trigger = {
        let on = on.clone();
        div()
            .id(SharedString::from(format!("settings-menu-{key}")))
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                (on)(SettingsEvent::OpenChoice(key), window, cx);
            })
            .child(shown)
    };
    let options = if choice.open {
        let rows = choice
            .options
            .iter()
            .enumerate()
            .map(|(index, label)| {
                let on = on.clone();
                div()
                    .id(SharedString::from(format!("settings-option-{key}-{index}")))
                    .px_3()
                    .py_1()
                    .text_size(px(12.))
                    .cursor_pointer()
                    .when(index == choice.selected, |d| {
                        d.bg(theme.tokens.background_modifier_hover)
                    })
                    .hover(|s| s.bg(theme.tokens.background_modifier_hover))
                    .text_color(theme.tokens.text_normal)
                    .child(label.clone())
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        (on)(SettingsEvent::PickChoice(key, index), window, cx);
                    })
            })
            .collect::<Vec<_>>();
        Some(deferred(
            div()
                .absolute()
                .top(px(26.))
                .right(px(0.))
                .min_w(px(200.))
                .flex()
                .flex_col()
                .bg(theme.tokens.background_secondary)
                .border_1()
                .border_color(theme.tokens.background_modifier_border)
                .rounded_md()
                .shadow_lg()
                .py_1()
                .children(rows),
        ))
    } else {
        None
    };
    let control = div()
        .relative()
        .child(trigger)
        .children(options)
        .into_any_element();
    row_shell(
        SharedString::from(format!("settings-row-{key}")),
        choice.name,
        choice.desc,
        control,
        theme,
    )
}

fn toggle_row(toggle: SettingsToggle, on: SettingsCallback, theme: &Theme) -> AnyElement {
    let key = toggle.key;
    let enabled = toggle.on;
    let control = controls::toggle_with_id(
        SharedString::from(format!("settings-toggle-{key}")),
        enabled,
        theme,
    )
    .on_click(move |_, window, cx| {
        cx.stop_propagation();
        (on)(SettingsEvent::Toggle(key, !enabled), window, cx);
    })
    .into_any_element();
    row_shell(
        SharedString::from(format!("settings-row-{key}")),
        toggle.name,
        toggle.desc,
        control,
        theme,
    )
}

/// A compact choice trigger only, for a host that does not draw the full row.
pub fn settings_choice_trigger(
    choice: &SettingsChoice,
    on: SettingsCallback,
    theme: &Theme,
) -> Stateful<gpui::Div> {
    let key = choice.key;
    let value = choice
        .options
        .get(choice.selected)
        .cloned()
        .unwrap_or_default();
    div()
        .id(SharedString::from(format!("settings-menu-{key}")))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            (on)(SettingsEvent::OpenChoice(key), window, cx);
        })
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .px_2()
                .py(px(3.))
                .rounded_sm()
                .bg(theme.tokens.dropdown_background)
                .border_1()
                .border_color(theme.tokens.background_modifier_border)
                .text_size(px(12.))
                .text_color(theme.tokens.text_normal)
                .child(value)
                .child(div().text_color(theme.tokens.text_muted).child("▾")),
        )
}
