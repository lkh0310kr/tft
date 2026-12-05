//! The quick switcher's shared view: query field, ranked rows and keyboard
//! selection. Hosts supply the candidates; opening the chosen path, the
//! overlay around the panel and the recent-file source stay host-owned.

use crate::file_switcher::{self, QuickSwitcherCandidate};
use gpui::{
    div, prelude::*, px, uniform_list, AnyElement, App, Context, Entity, EventEmitter, FocusHandle,
    Focusable, Render, ScrollStrategy, SharedString, Subscription, UniformListScrollHandle, Window,
};
use serde_json::{json, Value};
use std::ops::Range;
use tft_shared_ui::component::text_input::{InputEvent, TextInput};
use tft_shared_ui::foundation::theme::Theme;

#[derive(Debug, Clone)]
struct Item {
    candidate: QuickSwitcherCandidate,
    ranges: Vec<Range<usize>>,
}

/// Whether the switcher is open. Hosts keep the candidates and focus
/// transport; the open state and its exclusivity are shared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QuickSwitcherState {
    open: bool,
}

impl QuickSwitcherState {
    pub fn is_open(self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
    }

    pub fn close(&mut self) {
        self.open = false;
    }
}

/// What the switcher asks its host to do. `Open` carries the chosen vault
/// path; the host maps it to its own node and opens it.
pub enum QuickSwitcherEvent {
    Open(String),
    Close,
}

/// The only host-specific effects around the switcher. Data and state are
/// passed explicitly, so this port stays narrow.
pub trait QuickSwitcherEffects: Sized + 'static {
    fn open_quick_switcher_path(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
    fn focus_after_quick_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>);
}

/// Implements the effects port by delegating to the host's inherent methods
/// of the same names.
#[macro_export]
macro_rules! impl_quick_switcher_effects {
    ($host:ty) => {
        impl $crate::quick_switcher::QuickSwitcherEffects for $host {
            fn open_quick_switcher_path(
                &mut self,
                path: String,
                window: &mut gpui::Window,
                cx: &mut gpui::Context<Self>,
            ) {
                <$host>::open_quick_switcher_path(self, path, window, cx);
            }

            fn focus_after_quick_switcher(
                &mut self,
                window: &mut gpui::Window,
                cx: &mut gpui::Context<Self>,
            ) {
                <$host>::focus_after_quick_switcher(self, window, cx);
            }
        }
    };
}

/// Applies an event to the shared state and runs the host effect.
pub fn handle_event<E: QuickSwitcherEffects>(
    state: &mut QuickSwitcherState,
    event: &QuickSwitcherEvent,
    effects: &mut E,
    window: &mut Window,
    cx: &mut Context<E>,
) {
    state.close();
    match event {
        QuickSwitcherEvent::Open(path) => {
            effects.open_quick_switcher_path(path.clone(), window, cx)
        }
        QuickSwitcherEvent::Close => effects.focus_after_quick_switcher(window, cx),
    }
}

/// Opens the shared switcher with data the host gathered.
pub fn open(
    view: &Entity<QuickSwitcher>,
    state: &mut QuickSwitcherState,
    candidates: Vec<QuickSwitcherCandidate>,
    recent: Vec<String>,
    query: &str,
    window: &mut Window,
    cx: &mut App,
) {
    state.open();
    view.update(cx, |switcher, cx| {
        switcher.set_candidates(candidates, cx);
        switcher.open(recent, query, window, cx);
    });
}

/// The centered overlay both hosts draw around the shared view.
pub fn overlay(view: Entity<QuickSwitcher>) -> AnyElement {
    div()
        .occlude()
        .absolute()
        .inset_0()
        .flex()
        .justify_center()
        .items_start()
        .pt(px(90.))
        .child(view)
        .into_any_element()
}

pub struct QuickSwitcher {
    input: Entity<TextInput>,
    candidates: Vec<QuickSwitcherCandidate>,
    recent: Vec<String>,
    items: Vec<Item>,
    selected: usize,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<QuickSwitcherEvent> for QuickSwitcher {}

impl Focusable for QuickSwitcher {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;

    #[test]
    fn the_open_state_is_one_shared_switch() {
        let mut state = QuickSwitcherState::default();
        assert!(!state.is_open());
        state.open();
        assert!(state.is_open());
        state.close();
        assert!(!state.is_open());
    }
}

impl QuickSwitcher {
    pub fn new(cx: &mut Context<Self>) -> QuickSwitcher {
        let input = cx.new(|cx| {
            let mut input = TextInput::new("Find or create a note…", cx);
            input.set_flat(true);
            input.set_pad_left(px(4.));
            input.set_pad_right(px(4.));
            input
        });
        let subscriptions =
            vec![
                cx.subscribe(&input, |this, _, event: &InputEvent, cx| match event {
                    InputEvent::Changed => this.refresh(cx),
                    InputEvent::Submit => this.open_selected(cx),
                    InputEvent::Cancel => cx.emit(QuickSwitcherEvent::Close),
                    InputEvent::Up => this.step_selection(-1, cx),
                    InputEvent::Down => this.step_selection(1, cx),
                }),
            ];
        QuickSwitcher {
            input,
            candidates: Vec::new(),
            recent: Vec::new(),
            items: Vec::new(),
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    /// Replaces the rows' candidates. Hosts rebuild them when their vault
    /// changes and may call this while the switcher is open.
    pub fn set_candidates(
        &mut self,
        candidates: Vec<QuickSwitcherCandidate>,
        cx: &mut Context<Self>,
    ) {
        self.candidates = candidates;
        self.refresh(cx);
    }

    /// Shows the switcher with `recent` (most recent first) and focuses the
    /// input. Candidates are whatever the host last supplied.
    pub fn open(
        &mut self,
        recent: Vec<String>,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.recent = recent;
        self.input.update(cx, |input, cx| input.set_text(query, cx));
        window.focus(&self.input.focus_handle(cx), cx);
        self.refresh(cx);
    }

    /// What the switcher is showing, for the control socket's state dump. The
    /// switcher has no error line, so `error` is always null; it is in the
    /// dump so that every modal reports the same keys.
    pub fn describe(&self, rows: usize, cx: &App) -> Value {
        let total = self.items.len();
        let shown: Vec<&str> = self
            .items
            .iter()
            .take(rows)
            .map(|item| item.candidate.label.as_str())
            .collect();
        json!({
            "query": self.input.read(cx).text(),
            "selected": self.selected,
            "rows": shown,
            "rows_total": if total > shown.len() { Some(total) } else { None },
            "error": Value::Null,
        })
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).text().to_string();
        self.items = file_switcher::quick_switcher_results(&self.candidates, &self.recent, &query)
            .into_iter()
            .map(|ranked| Item {
                candidate: self.candidates[ranked.candidate_index].clone(),
                ranges: ranked.ranges,
            })
            .collect();
        self.selected = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.items.is_empty() {
            return;
        }
        self.selected = ix.min(self.items.len() - 1);
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Center);
        cx.notify();
    }

    fn step_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(next) = tft_shared_ui::component::selection::selection_step(
            Some(self.selected),
            self.items.len(),
            delta,
            true,
        ) {
            self.select(next, cx);
        }
    }

    fn open_selected(&mut self, cx: &mut Context<Self>) {
        // Files that exist only: a query nothing matches, or an empty list,
        // leaves the switcher as it is. It never creates a note.
        if let Some(item) = self.items.get(self.selected) {
            cx.emit(QuickSwitcherEvent::Open(item.candidate.path.clone()));
        }
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::Stateful<gpui::Div>> {
        let theme = cx.global::<Theme>().clone();
        range
            .filter_map(|ix| {
                let item = self.items.get(ix)?;
                let selected = ix == self.selected;
                let candidate = &item.candidate;
                let label = tft_shared_ui::component::controls::palette_highlighted_label(
                    SharedString::from(candidate.label.clone()),
                    &item.ranges,
                );
                let detail = file_switcher::quick_switcher_detail(&candidate.path, candidate.alias)
                    .map(SharedString::from);
                let recent = self.recent.iter().any(|path| path == &candidate.path);
                let file_icon = match tft_formats::FileKind::from_path(&candidate.path) {
                    tft_formats::FileKind::Canvas => "layout-dashboard",
                    tft_formats::FileKind::RadialTree => "git-fork",
                    tft_formats::FileKind::Pdf => "book-open",
                    _ => "files",
                };
                Some(
                    tft_shared_ui::component::controls::palette_result_row(
                        ("switcher-row", ix),
                        selected,
                        &theme,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected = ix;
                        this.open_selected(cx);
                    }))
                    .child(tft_shared_ui::foundation::assets::icon(
                        file_icon,
                        16.,
                        theme.tokens.text_muted,
                    ))
                    .child(tft_shared_ui::component::controls::palette_result_text(
                        label,
                        detail,
                        candidate.downranked,
                        &theme,
                    ))
                    .when(recent, |row| {
                        row.child(tft_shared_ui::foundation::assets::icon(
                            "clock",
                            14.,
                            theme.tokens.text_muted,
                        ))
                    }),
                )
            })
            .collect()
    }
}

impl Render for QuickSwitcher {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>().clone();
        let count = self.items.len();
        let rows = (count.min(12) as f32) * 38.;
        tft_shared_ui::component::controls::palette_panel("quick-switcher", 620., &theme)
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(QuickSwitcherEvent::Close)))
            .child(
                tft_shared_ui::component::controls::palette_search_slot(&theme)
                    .child(self.input.clone()),
            )
            .when(count > 0, |panel| {
                panel.child(
                    tft_shared_ui::component::controls::palette_results_slot().child(
                        uniform_list("switcher-list", count, cx.processor(Self::render_rows))
                            .track_scroll(&self.scroll)
                            .h(px(rows)),
                    ),
                )
            })
            .when(
                count == 0 && !self.input.read(cx).text().is_empty(),
                |panel| {
                    panel.child(
                        tft_shared_ui::component::controls::palette_results_slot().child(
                            tft_shared_ui::component::controls::palette_empty_state(
                                "No matching files.",
                                &theme,
                            ),
                        ),
                    )
                },
            )
    }
}
