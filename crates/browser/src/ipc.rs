//! The line protocol between the GPUI browser client and the CEF host
//! process, and the shared-memory frame layout they both read.

use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;
pub const FRAME_MAGIC: u32 = 0x5446_5446; // "TFTF"
pub const FRAME_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    #[default]
    Main,
    Popup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseKind {
    Down,
    Up,
    MiddleDown,
    MiddleUp,
    RightDown,
    RightUp,
    Move,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorKind {
    Hand,
    Text,
    Crosshair,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImeKind {
    Commit,
    Composition,
    Finish,
}

/// A right-click the host saw. `x`/`y` are in page pixels from the top-left
/// of the web view; `link_url` is empty when the click was not on a link.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextMenu {
    pub x: i32,
    pub y: i32,
    pub link_url: String,
    #[serde(default)]
    pub image_url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditKind {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    Hello,
    Navigate {
        url: String,
    },
    Back,
    Forward,
    Reload,
    Stop,
    Find {
        query: String,
        forward: bool,
        match_case: bool,
        find_next: bool,
    },
    StopFind,
    Zoom {
        level: f64,
    },
    Edit {
        kind: EditKind,
    },
    DismissContextMenu,
    Resize {
        width: f32,
        height: f32,
        scale: f32,
    },
    /// Match the app's resolved light/dark appearance in the page.
    Theme {
        dark: bool,
    },
    Mouse {
        kind: MouseKind,
        x: i32,
        y: i32,
        modifiers: u32,
        click_count: u32,
        #[serde(default)]
        target: Target,
    },
    Wheel {
        x: i32,
        y: i32,
        dx: i32,
        dy: i32,
        modifiers: u32,
        #[serde(default)]
        target: Target,
    },
    Key {
        key: String,
        platform: bool,
        shift: bool,
        control: bool,
        modifiers: u32,
        allow_text: bool,
        #[serde(default)]
        target: Target,
    },
    Ime {
        kind: ImeKind,
        text: String,
        selection: Option<(usize, usize)>,
        #[serde(default)]
        target: Target,
    },
    Focus {
        focused: bool,
    },
    NewTab {
        id: u64,
        url: String,
    },
    SelectTab {
        id: u64,
    },
    CloseTab {
        id: u64,
    },
    HideAll,
    Print,
    SavePdf {
        path: String,
    },
    DragEnter {
        x: i32,
        y: i32,
        paths: Vec<String>,
        modifiers: u32,
    },
    DragOver {
        x: i32,
        y: i32,
        modifiers: u32,
    },
    DragLeave,
    Drop {
        x: i32,
        y: i32,
        modifiers: u32,
    },
    CancelDownload {
        id: u32,
    },
    JsDialogResult {
        id: u64,
        accept: bool,
        prompt: String,
    },
    AuthResult {
        id: u64,
        username: String,
        password: String,
    },
    PermissionResult {
        id: u64,
        accept: bool,
    },
    Download {
        url: String,
    },
    FileDialogResult {
        id: u64,
        paths: Vec<String>,
    },
    Shutdown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabInfo {
    pub id: u64,
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub paints: u64,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub error: Option<String>,
    #[serde(default)]
    pub cursor: Option<CursorKind>,
    /// `-1` when no find session is active, otherwise the match count.
    #[serde(default)]
    pub find_count: i32,
    /// The 1-based index of the active match, `0` when unknown.
    #[serde(default)]
    pub find_active: i32,
    #[serde(default)]
    pub context_menu: Option<ContextMenu>,
    #[serde(default)]
    pub active_tab: u64,
    #[serde(default)]
    pub tabs: Vec<TabInfo>,
    #[serde(default)]
    pub popup_visible: bool,
    #[serde(default)]
    pub popup_width: f32,
    #[serde(default)]
    pub popup_height: f32,
    #[serde(default)]
    pub widget_visible: bool,
    #[serde(default)]
    pub widget_bounds: (i32, i32, i32, i32),
    #[serde(default)]
    pub debug_port: Option<u16>,
    #[serde(default)]
    pub progress: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Ready {
        frame_path: String,
        version: u32,
    },
    State {
        state: State,
    },
    Frame {
        seq: u64,
        width: u32,
        height: u32,
    },
    Error {
        message: String,
    },
    FileDialog {
        id: u64,
        title: String,
        multiple: bool,
        #[serde(default)]
        save: bool,
        #[serde(default)]
        suggested: String,
    },
    OpenTab {
        url: String,
        foreground: bool,
    },
    OpenExternal {
        url: String,
    },
    JsDialog {
        id: u64,
        kind: String,
        message: String,
        default_prompt: String,
    },
    AuthRequest {
        id: u64,
        origin: String,
        realm: String,
        is_proxy: bool,
    },
    PermissionRequest {
        id: u64,
        origin: String,
        permissions: u32,
        media: bool,
    },
    PdfSaved {
        path: String,
        ok: bool,
    },
    Download {
        id: u32,
        name: String,
        path: String,
        received: i64,
        total: i64,
        complete: bool,
        canceled: bool,
    },
}

/// Fixed header at the start of the shared frame file. Pixels follow it as
/// BGRA rows, `width * height * 4` bytes. `seq` is a seqlock: odd while a
/// frame is being written, even when the buffer is stable.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameHeader {
    pub magic: u32,
    pub version: u32,
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub generation: u64,
    pub reserved: u32,
}

pub const FRAME_HEADER_SIZE: usize = std::mem::size_of::<FrameHeader>();

impl FrameHeader {
    pub fn as_bytes(&self) -> &[u8] {
        unsafe {
            std::slice::from_raw_parts(
                self as *const Self as *const u8,
                std::mem::size_of::<Self>(),
            )
        }
    }
}

pub fn header_from_bytes(bytes: &[u8]) -> Option<FrameHeader> {
    if bytes.len() < FRAME_HEADER_SIZE {
        return None;
    }
    Some(unsafe { std::ptr::read_unaligned(bytes.as_ptr() as *const FrameHeader) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_request_round_trips() {
        let event = Event::AuthRequest {
            id: 7,
            origin: "example.com".into(),
            realm: "HTTP authentication".into(),
            is_proxy: false,
        };
        let line = serde_json::to_string(&event).unwrap();
        let back: Event = serde_json::from_str(&line).unwrap();
        assert!(matches!(back, Event::AuthRequest { id: 7, .. }));
    }
}
