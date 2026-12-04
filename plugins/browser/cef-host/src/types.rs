//! Types shared by the CEF backend and the GPUI browser view.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BrowserTarget {
    Main,
    Popup,
}

#[derive(Clone, Copy)]
pub enum SurfaceTarget {
    Main,
    Popup,
    Widget,
}

pub enum CursorIcon {
    Arrow,
    Hand,
    Text,
    Crosshair,
}

#[derive(Clone, Copy)]
pub enum BrowserCommand {
    Copy,
    Paste,
    SelectAll,
    Reload,
}

pub struct SurfaceSnapshot {
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub data: Option<Vec<u8>>,
}

/// The browser's most recent observable state, polled once per frame.
#[derive(Default)]
pub struct RuntimeState {
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub error: Option<String>,
    pub cursor: Option<CursorIcon>,
    pub popup_visible: bool,
    pub popup_size: (f32, f32),
    pub context_menu: Option<(i32, i32, String, String)>,
    pub widget_visible: bool,
    pub widget_bounds: (i32, i32, i32, i32),
    pub revision: u64,
    pub progress: f64,
}
