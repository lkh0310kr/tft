//! The read-only preview of an image, audio, video or unsupported file.

use super::VaultState;
use crate::pane::PaneHost;
use crate::pane::{PaneInstance, PaneKind, PaneScope};
use crate::reading::{self, ReadingView};
use gpui::{App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Window};
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) struct PreviewView {
    reading: Entity<ReadingView>,
    path: Option<String>,
}

impl PreviewView {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            reading: cx.new(ReadingView::new),
            path: None,
        }
    }

    fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    fn set_path(&mut self, path: String, cx: &mut Context<Self>) {
        self.path = Some(path);
        cx.notify();
    }

    fn load(&mut self, vault: &Arc<VaultState>, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let model = reading::build_with(
            &path,
            &format!("![[{path}]]"),
            vault.as_ref(),
            vault.build_options(),
        );
        self.reading.update(cx, |reading, cx| {
            reading.set_note(Some(path.clone()), model, cx)
        });
        cx.notify();
    }
}

impl Focusable for PreviewView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.reading.read(cx).focus_handle(cx)
    }
}

impl Render for PreviewView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.reading.clone().into_any_element()
    }
}

pub(super) struct PreviewPaneInstance {
    view: Entity<PreviewView>,
}

impl PreviewPaneInstance {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            view: cx.new(PreviewView::new),
        }
    }
}

impl PaneInstance for PreviewPaneInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::PREVIEW
    }

    fn scope(&self) -> PaneScope {
        PaneScope::PerTab
    }

    fn view(&self) -> gpui::AnyView {
        self.view.clone().into()
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus_handle(cx)
    }

    fn refresh(&mut self, host: &PaneHost<'_>, cx: &mut App) {
        if let Some(vault) = host.vault {
            self.view.update(cx, |view, cx| view.load(vault, cx));
        }
    }

    fn open_path(&mut self, path: &str, host: &PaneHost<'_>, cx: &mut App) {
        self.view
            .update(cx, |view, cx| view.set_path(path.to_string(), cx));
        if let Some(vault) = host.vault {
            self.view.update(cx, |view, cx| view.load(vault, cx));
        }
    }

    fn save_state(&self, cx: &App) -> Value {
        json!({ "path": self.view.read(cx).path() })
    }

    fn restore_state(&mut self, state: &Value, cx: &mut App) {
        if let Some(path) = state.get("path").and_then(Value::as_str) {
            self.view
                .update(cx, |view, cx| view.set_path(path.to_string(), cx));
        }
    }
}
