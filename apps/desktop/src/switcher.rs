//! The quick switcher (Ctrl+O): fuzzy search over file names, aliases and
//! paths, recent files first while the query is empty. It opens only files
//! that exist; Enter on a query nothing matches does nothing.

use crate::workspace::VaultState;
use gpui::{
    prelude::*, px, uniform_list, App, Context, Entity, EventEmitter, FocusHandle, Focusable,
    ScrollStrategy, SharedString, Subscription, UniformListScrollHandle, Window,
};
use serde_json::{json, Value};
use std::ops::Range;
use std::sync::Arc;
use tft_cache::frontmatter_aliases;
use tft_formats::FileKind;
use tft_shared_ui::component::text_input::{InputEvent, TextInput};
use tft_shared_ui::foundation::theme::Theme;

#[derive(Debug, Clone)]
struct Item {
    candidate: tft_app::file_switcher::QuickSwitcherCandidate,
    ranges: Vec<Range<usize>>,
}

/// The rows for `query`: the recent files while it is empty, otherwise
/// every fuzzy match best first. Excluded files are not among the recent
/// files and come after every other match, as in Obsidian 1.15.1 (observed
/// 2026-11-16, `excluded-files.mjs` steps s03 and s10).
fn rank(
    candidates: &[tft_app::file_switcher::QuickSwitcherCandidate],
    recent: &[String],
    query: &str,
) -> Vec<Item> {
    tft_app::file_switcher::quick_switcher_results(candidates, recent, query)
        .into_iter()
        .map(|ranked| Item {
            candidate: candidates[ranked.candidate_index].clone(),
            ranges: ranked.ranges,
        })
        .collect()
}

pub enum SwitcherEvent {
    Open(String),
    Close,
}

pub struct QuickSwitcher {
    input: Entity<TextInput>,
    state: Option<Arc<VaultState>>,
    candidates: Vec<tft_app::file_switcher::QuickSwitcherCandidate>,
    recent: Vec<String>,
    items: Vec<Item>,
    selected: usize,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SwitcherEvent> for QuickSwitcher {}

impl Focusable for QuickSwitcher {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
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
                    InputEvent::Cancel => cx.emit(SwitcherEvent::Close),
                    InputEvent::Up => this.step_selection(-1, cx),
                    InputEvent::Down => this.step_selection(1, cx),
                }),
            ];
        QuickSwitcher {
            input,
            state: None,
            candidates: Vec::new(),
            recent: Vec::new(),
            items: Vec::new(),
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    pub fn set_state(&mut self, state: Arc<VaultState>, cx: &mut Context<Self>) {
        let mut candidates = Vec::new();
        let show_unsupported = tft_formats::defaults::SHOW_UNSUPPORTED_FILES;
        let switcher = state.switcher().clone();
        let vault = state.vault();
        let cache = state.cache();
        for file in vault.files() {
            if !tft_app::file_switcher::offers(file.kind, show_unsupported, &switcher) {
                continue;
            }
            let label = tft_app::file_switcher::quick_switcher_file_label(&file.path);
            let downranked = state.is_excluded(&file.path);
            candidates.push(tft_app::file_switcher::QuickSwitcherCandidate {
                path: file.path.clone(),
                label,
                alias: false,
                downranked,
            });
            if let Some(meta) = cache.file(&file.path) {
                for alias in frontmatter_aliases(meta) {
                    candidates.push(tft_app::file_switcher::QuickSwitcherCandidate {
                        path: file.path.clone(),
                        label: alias,
                        alias: true,
                        downranked,
                    });
                }
            }
        }
        drop(vault);
        drop(cache);
        self.candidates = candidates;
        self.state = Some(state);
        self.refresh(cx);
    }

    /// Shows the switcher with `recent` (most recent first) and focuses the input.
    pub fn open(
        &mut self,
        recent: Vec<String>,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.recent = recent;
        self.input.update(cx, |i, cx| i.set_text(query, cx));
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
        self.items = rank(&self.candidates, &self.recent, &query);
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
            cx.emit(SwitcherEvent::Open(item.candidate.path.clone()));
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
                let c = &item.candidate;
                let label = tft_shared_ui::component::controls::palette_highlighted_label(
                    SharedString::from(c.label.clone()),
                    &item.ranges,
                );
                let detail = tft_app::file_switcher::quick_switcher_detail(&c.path, c.alias)
                    .map(SharedString::from);
                let recent = self.recent.iter().any(|path| path == &c.path);
                let file_icon = match FileKind::from_path(&c.path) {
                    FileKind::Canvas => "layout-dashboard",
                    FileKind::RadialTree => "git-fork",
                    FileKind::Pdf => "book-open",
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
                        c.downranked,
                        &theme,
                    ))
                    .when(recent, |d| {
                        d.child(tft_shared_ui::foundation::assets::icon(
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
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(SwitcherEvent::Close)))
            .child(
                tft_shared_ui::component::controls::palette_search_slot(&theme)
                    .child(self.input.clone()),
            )
            .when(count > 0, |d| {
                d.child(
                    tft_shared_ui::component::controls::palette_results_slot().child(
                        uniform_list("switcher-list", count, cx.processor(Self::render_rows))
                            .track_scroll(&self.scroll)
                            .h(px(rows)),
                    ),
                )
            })
            .when(count == 0 && !self.input.read(cx).text().is_empty(), |d| {
                d.child(
                    tft_shared_ui::component::controls::palette_results_slot().child(
                        tft_shared_ui::component::controls::palette_empty_state(
                            "No matching files.",
                            &theme,
                        ),
                    ),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tft_formats::config::SwitcherConfig;

    fn config(attachments: bool, all_types: bool) -> SwitcherConfig {
        SwitcherConfig {
            show_attachments: Some(attachments),
            show_all_file_types: Some(all_types),
            ..SwitcherConfig::default()
        }
    }

    /// A vault with no `switcher.json`: notes, canvases and attachments are
    /// offered; unknown extensions are not.
    #[test]
    fn the_defaults_match_a_vault_with_no_switcher_json() {
        let d = SwitcherConfig::default();
        assert!(tft_app::file_switcher::offers(
            FileKind::Markdown,
            false,
            &d
        ));
        assert!(tft_app::file_switcher::offers(FileKind::Canvas, false, &d));
        assert!(tft_app::file_switcher::offers(FileKind::Image, false, &d));
        assert!(tft_app::file_switcher::offers(FileKind::Pdf, false, &d));
        assert!(!tft_app::file_switcher::offers(FileKind::Other, true, &d));
    }

    #[test]
    fn show_attachments_off_hides_the_attachment_kinds_only() {
        let c = config(false, false);
        for kind in [
            FileKind::Image,
            FileKind::Audio,
            FileKind::Video,
            FileKind::Pdf,
        ] {
            assert!(
                !tft_app::file_switcher::offers(kind, true, &c),
                "{kind:?} was still offered"
            );
        }
        assert!(tft_app::file_switcher::offers(FileKind::Markdown, true, &c));
        assert!(tft_app::file_switcher::offers(FileKind::Canvas, true, &c));
    }

    /// The switcher's own "Show all file types" has to be on *and* the
    /// vault has to be listing unsupported files at all.
    #[test]
    fn an_unknown_extension_needs_both_gates() {
        assert!(!tft_app::file_switcher::offers(
            FileKind::Other,
            false,
            &config(true, false)
        ));
        assert!(!tft_app::file_switcher::offers(
            FileKind::Other,
            true,
            &config(true, false)
        ));
        assert!(!tft_app::file_switcher::offers(
            FileKind::Other,
            false,
            &config(true, true)
        ));
        assert!(tft_app::file_switcher::offers(
            FileKind::Other,
            true,
            &config(true, true)
        ));
    }

    fn file(path: &str, downranked: bool) -> tft_app::file_switcher::QuickSwitcherCandidate {
        tft_app::file_switcher::QuickSwitcherCandidate {
            path: path.into(),
            label: tft_app::file_switcher::quick_switcher_file_label(path),
            alias: false,
            downranked,
        }
    }

    /// The probe's `old` and `o` queries: the excluded files are still
    /// offered, after every other match, and the empty query's recent files
    /// leave them out.
    #[test]
    fn excluded_files_come_last_and_are_not_recent() {
        let candidates = vec![
            file("Archive/Old.md", true),
            file("Archive/Older.md", true),
            file("Old twin.md", false),
            file("Other/Archive/Nested.md", false),
            file("Keep.md", false),
        ];
        let paths = |items: Vec<Item>| -> Vec<String> {
            items.into_iter().map(|i| i.candidate.path).collect()
        };
        assert_eq!(
            paths(rank(&candidates, &[], "old")),
            ["Old twin.md", "Archive/Old.md", "Archive/Older.md"]
        );
        let o = paths(rank(&candidates, &[], "o"));
        assert_eq!(&o[o.len() - 2..], ["Archive/Old.md", "Archive/Older.md"]);
        let recent = vec!["Archive/Old.md".to_string(), "Keep.md".to_string()];
        assert_eq!(paths(rank(&candidates, &recent, "")), ["Keep.md"]);
    }
}
