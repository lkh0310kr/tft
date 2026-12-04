use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Entity, FocusHandle, Focusable, Subscription, Window};
use tft_app::vault_state::VaultState;
use tft_pdf_view::selection::quote;
use tft_pdf_view::view::{PdfEvent, PdfView};
use tft_plugin_api::{PaneDocument, PaneEvent, PaneHost, PaneInstance, PaneKind};

struct Shared {
    vault: Option<Arc<VaultState>>,
    path: Option<String>,
    events: Vec<PaneEvent>,
}

pub struct PdfPaneInstance {
    view: Entity<PdfView>,
    shared: Rc<RefCell<Shared>>,
    _subscription: Subscription,
}

impl PdfPaneInstance {
    pub fn new(view: Entity<PdfView>, cx: &mut App) -> Self {
        let shared = Rc::new(RefCell::new(Shared {
            vault: None,
            path: None,
            events: Vec::new(),
        }));
        let queued = shared.clone();
        let subscription = cx.subscribe(&view, move |_, event: &PdfEvent, _cx| {
            let mut shared = queued.borrow_mut();
            match event {
                PdfEvent::Report(message) => {
                    shared.events.push(PaneEvent::Report(message.clone()));
                }
                PdfEvent::CopyLink {
                    subpath,
                    alias,
                    quote: selected,
                } => {
                    let (Some(vault), Some(path)) = (shared.vault.clone(), shared.path.clone())
                    else {
                        return;
                    };
                    let target = tft_cache::links::link_path(
                        vault.cache().resolver(),
                        &path,
                        &path,
                        vault.link_format(),
                    );
                    let link = format!("[[{target}#{subpath}|{alias}]]");
                    let text = selected
                        .as_deref()
                        .map_or(link.clone(), |text| quote(text, &link));
                    shared.events.push(PaneEvent::CopyText(text));
                }
            }
            drop(shared);
        });
        Self {
            view,
            shared,
            _subscription: subscription,
        }
    }
}

impl PaneInstance for PdfPaneInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::PDF
    }

    fn view(&self) -> gpui::AnyView {
        self.view.clone().into()
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus_handle(cx)
    }

    fn describe(&self, cx: &App, _limit: usize) -> serde_json::Value {
        self.view.read(cx).state_json(cx)
    }

    fn refresh(&mut self, host: &PaneHost<'_>, _cx: &mut App) {
        if let Some(vault) = host.vault {
            self.shared.borrow_mut().vault = Some(vault.clone());
        }
    }

    fn load_document(
        &mut self,
        path: &str,
        _text: &str,
        _view_state: Option<&serde_json::Value>,
        host: &PaneHost<'_>,
        cx: &mut App,
    ) {
        let Some(vault) = host.vault else {
            return;
        };
        let absolute = vault.vault().absolute(path);
        self.shared.borrow_mut().vault = Some(vault.clone());
        self.shared.borrow_mut().path = Some(path.to_string());
        self.view
            .update(cx, |view, cx| view.load(path, absolute, cx));
    }

    fn release_document(&mut self, cx: &mut App) {
        self.view.update(cx, |view, cx| view.release(cx));
        let mut shared = self.shared.borrow_mut();
        shared.path = None;
        shared.events.clear();
    }

    fn has_document(&self, cx: &App) -> bool {
        self.view.read(cx).path().is_some()
    }

    fn invalidate_document(&mut self, path: &str, cx: &mut App) {
        if self.view.read(cx).path() == Some(path) {
            if let Some(absolute) = self
                .shared
                .borrow()
                .vault
                .as_ref()
                .map(|v| v.vault().absolute(path))
            {
                tft_pdf_view::documents(cx).invalidate(&absolute, cx);
            }
            self.view.update(cx, |view, cx| view.reload(cx));
        }
    }

    fn open_path(&mut self, target: &str, host: &PaneHost<'_>, cx: &mut App) {
        let (path, subpath) = target.split_once('#').unwrap_or((target, ""));
        if self.view.read(cx).path() != Some(path) {
            self.load_document(path, "", None, host, cx);
        }
        if subpath.is_empty() {
            return;
        }
        let parsed = tft_pdf::parse_subpath(subpath);
        if let Some(page) = parsed.page {
            self.view.update(cx, |view, cx| match parsed.selection {
                Some(selection) => view.go_to_selection(page, selection, cx),
                None => view.go_to_page(page, false, cx),
            });
        }
    }

    fn focused_name(&self, window: &Window, cx: &App) -> Option<&'static str> {
        let view = self.view.read(cx);
        view.focused_field(window, cx)
            .or_else(|| self.focus(cx).is_focused(window).then_some("pdf"))
    }

    fn take_events(&mut self, _cx: &mut App) -> Vec<PaneEvent> {
        std::mem::take(&mut self.shared.borrow_mut().events)
    }

    fn document(&mut self) -> Option<&mut dyn PaneDocument> {
        Some(self)
    }
}

impl PaneDocument for PdfPaneInstance {
    fn path(&self, cx: &App) -> Option<String> {
        self.view.read(cx).path().map(str::to_string)
    }

    fn unchanged(&self, _cx: &App, _on_disk: &str) -> bool {
        true
    }

    fn reload_document(&mut self, _text: &str, cx: &mut App) {
        self.view.update(cx, |view, cx| view.reload(cx));
    }

    fn rename_document(&mut self, from: &str, to: &str, cx: &mut App) {
        if self.view.read(cx).path() == Some(from) {
            self.shared.borrow_mut().path = Some(to.to_string());
            self.view.update(cx, |view, cx| view.reload(cx));
        }
    }

    fn open_document(&mut self, path: String, _text: &str, cx: &mut App) {
        let Some(absolute) = self
            .shared
            .borrow()
            .vault
            .as_ref()
            .map(|vault| vault.vault().absolute(&path))
        else {
            return;
        };
        self.shared.borrow_mut().path = Some(path.clone());
        self.view
            .update(cx, |view, cx| view.load(&path, absolute, cx));
    }
}
