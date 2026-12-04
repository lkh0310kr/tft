//! CEF(Chromium) off-screen rendering 호스트.
//! 모든 콜백은 메인(UI) 스레드에서 불린다(external_message_pump + do_message_loop_work) → thread_local 로 상태 공유.

use cef::{rc::Rc, *};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    Main = 0,
    Popup = 1,
    Tab = 2,
}

#[derive(Clone, Default)]
pub struct Surf {
    pub data: Vec<u8>, // BGRA
    pub w: u32,
    pub h: u32,
    pub generation: u64,
}

#[derive(Clone, Default)]
pub struct TabSnap {
    pub url: String,
    pub title: String,
    pub loading: (bool, bool, bool),
    pub errors: Vec<String>,
    pub error_url: Option<String>,
}

pub struct St {
    pub main: Option<Browser>,
    pub popup: Option<Browser>,
    pub surf: [Surf; 3],
    /// <select> 등 popup widget (surf[2]) 의 위치/표시 상태 (논리 좌표, 메인 뷰 기준)
    pub widget: (i32, i32, i32, i32),
    pub widget_visible: bool,
    /// 논리 크기(DIP)
    pub size: [(f32, f32); 2],
    pub scale: f32,
    pub log: Vec<String>,
    pub popups_opened: u32,
    pub popups_closed: u32,
    pub ready: bool,
    pub paint_count: u64,
    pub paint_copy_us: u128,
    pub create_requested: bool,
    /// 0=arrow 1=hand 2=ibeam 3=cross (CEF cursor type → gpui CursorStyle)
    pub cursor: u8,
    /// 컨텍스트 메뉴 요청(논리 좌표, 메인 뷰 기준) + 링크 URL
    pub ctx: Option<(i32, i32, String, String)>,
    pub ui_gen: u64,
    pub progress: f64,
    pub auth_requests: Vec<String>,
    pub auth_credentials: Option<(String, String)>,
    pub tabs: Vec<Browser>,
    pub tab_closed: u32,
    /// Logical ids are the browser pane's tabs; CEF browsers are mapped to them.
    pub active_tab: u64,
    pub next_anon_tab: u64,
    pub logical_browser: HashMap<u64, i32>,
    pub tab_logical: HashMap<i32, u64>,
    pub pending_tab_ids: VecDeque<u64>,
    pub pending_select: Option<u64>,
    pub tab_snap: HashMap<u64, TabSnap>,
    pub tab_surf: HashMap<i32, Surf>,
    pub tab_hidden: HashMap<u64, bool>,
    pub tab_paints: HashMap<i32, u64>,
    pub block_no_gesture: bool,
    pub popup_log: Vec<String>,
    // ---- 브라우저 기능 검증용 이벤트 상태 ----
    pub loading: (bool, bool, bool), // (is_loading, can_go_back, can_go_forward)
    pub load_events: u64,
    pub load_errors: Vec<String>,
    pub error_url: Option<String>,
    pub find: (i32, i32, bool), // (count, active_ordinal, final)
    pub dialogs: Vec<String>,
    pub favicons: Vec<String>,
    pub address: String,
    pub terminated: u32,
    /// 하니스가 쓰지 않는 입력 경로(조합 입력)로 들어온 횟수 = 사용자 간섭 감지용
    pub foreign_ime: u64,
    pub title: String,
    /// Resolved app appearance; new browsers get the same emulation.
    pub theme_dark: Option<bool>,
    /// 입력 계측: gpui→CEF 로 전달한 이벤트 수 / 마지막 위치
    pub moves: u64,
    pub last_move: (i32, i32, u32),
    pub right_clicks: u64,
    pub downloads: Vec<String>,
    pub upload_path: Option<String>,
    pub next_file_dialog: u64,
    pub file_callbacks: Vec<(u64, FileDialogCallback)>,
    pub file_events: Vec<tft_browser::ipc::Event>,
    pub debug_port: Option<u16>,
    pub download_callbacks: HashMap<u32, DownloadItemCallback>,
    pub next_dialog: u64,
    pub js_callbacks: HashMap<u64, (JsdialogCallback, bool)>,
    pub auth_callbacks: HashMap<u64, (AuthCallback, String)>,
    pub auth_cache: HashMap<String, (String, String)>,
    pub permission_callbacks: HashMap<u64, PermissionPromptCallback>,
    pub media_callbacks: HashMap<u64, (MediaAccessCallback, u32)>,
    pub auth_retries: HashMap<u64, (String, String)>,
}

impl Default for St {
    fn default() -> Self {
        St {
            main: None,
            popup: None,
            surf: [Surf::default(), Surf::default(), Surf::default()],
            widget: (0, 0, 0, 0),
            widget_visible: false,
            size: [(800.0, 600.0), (480.0, 600.0)],
            scale: 2.0,
            log: vec![],
            popups_opened: 0,
            popups_closed: 0,
            ready: false,
            paint_count: 0,
            paint_copy_us: 0,
            create_requested: false,
            cursor: 0,
            ctx: None,
            ui_gen: 0,
            progress: 0.0,
            auth_requests: vec![],
            auth_credentials: None,
            tabs: vec![],
            tab_closed: 0,
            active_tab: 0,
            next_anon_tab: 1,
            logical_browser: Default::default(),
            tab_logical: Default::default(),
            pending_tab_ids: Default::default(),
            pending_select: None,
            tab_snap: Default::default(),
            tab_surf: Default::default(),
            tab_hidden: Default::default(),
            tab_paints: Default::default(),
            block_no_gesture: false,
            popup_log: vec![],
            loading: (false, false, false),
            load_events: 0,
            load_errors: vec![],
            error_url: None,
            find: (0, 0, false),
            dialogs: vec![],
            favicons: vec![],
            address: String::new(),
            terminated: 0,
            foreign_ime: 0,
            title: String::new(),
            theme_dark: None,
            moves: 0,
            last_move: (0, 0, 0),
            right_clicks: 0,
            downloads: vec![],
            upload_path: None,
            next_file_dialog: 1,
            file_callbacks: vec![],
            file_events: vec![],
            debug_port: None,
            download_callbacks: Default::default(),
            next_dialog: 1,
            js_callbacks: Default::default(),
            auth_callbacks: Default::default(),
            auth_cache: Default::default(),
            permission_callbacks: Default::default(),
            media_callbacks: Default::default(),
            auth_retries: Default::default(),
        }
    }
}

thread_local! {
    pub static ST: RefCell<St> = RefCell::new(St::default());
}

/// 일부 콜백(HTTP 인증 등)은 UI 가 아닌 IO 스레드에서 불린다 → thread_local 대신 프로세스 전역으로 공유
pub static AUTH_CREDENTIALS: std::sync::Mutex<Option<(String, String)>> =
    std::sync::Mutex::new(None);
pub static AUTH_REQUESTS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn with<R>(f: impl FnOnce(&mut St) -> R) -> R {
    ST.with(|s| f(&mut s.borrow_mut()))
}

fn logical_of(browser: &Browser) -> Option<u64> {
    with(|s| s.tab_logical.get(&browser.identifier()).copied())
}

pub fn active_browser() -> Option<Browser> {
    with(|s| {
        let logical = s.active_tab;
        s.logical_browser
            .get(&logical)
            .and_then(|id| s.tabs.iter().find(|t| t.identifier() == *id).cloned())
            .or_else(|| if logical == 0 { s.main.clone() } else { None })
    })
}

fn browser_of(logical: u64) -> Option<Browser> {
    with(|s| {
        s.logical_browser
            .get(&logical)
            .and_then(|id| s.tabs.iter().find(|t| t.identifier() == *id).cloned())
            .or_else(|| s.main.as_ref().filter(|_| logical == 0).cloned())
    })
}

fn update_snap(logical: u64, f: impl FnOnce(&mut TabSnap)) {
    with(|s| f(s.tab_snap.entry(logical).or_default()));
}

fn active(logical: u64) -> bool {
    with(|s| s.active_tab == logical)
}

fn restore_active(logical: u64) {
    with(|s| {
        if let Some(snap) = s.tab_snap.get(&logical).cloned() {
            s.address = snap.url;
            s.title = snap.title;
            s.loading = snap.loading;
            s.load_errors = snap.errors;
            s.error_url = snap.error_url;
        }
        if let Some(id) = s.logical_browser.get(&logical).copied() {
            if let Some(surface) = s.tab_surf.get(&id).cloned() {
                let generation = s.surf[0].generation.max(surface.generation).wrapping_add(1);
                s.surf[0] = surface;
                s.surf[0].generation = generation;
            }
        }
    });
}

/// Switches the client to a logical tab, restoring its last URL/title/surface.
pub fn select_tab(logical: u64) {
    let old = with(|s| s.active_tab);
    if old == logical {
        restore_active(logical);
        if let Some(browser) = browser_of(logical) {
            if let Some(host) = browser.host() {
                host.was_hidden(0);
            }
        }
        return;
    }
    if !with(|s| s.logical_browser.contains_key(&logical)) {
        with(|s| s.pending_select = Some(logical));
        return;
    }
    with(|s| {
        s.tab_hidden.insert(old, true);
        s.tab_hidden.insert(logical, false);
    });
    if let Some(browser) = browser_of(old) {
        if let Some(host) = browser.host() {
            host.was_hidden(1);
        }
    }
    with(|s| s.active_tab = logical);
    restore_active(logical);
    if let Some(browser) = browser_of(logical) {
        if let Some(host) = browser.host() {
            host.was_hidden(0);
            host.was_resized();
            host.invalidate(PaintElementType::default());
        }
    }
}

pub fn new_tab(logical: u64, url: &str) {
    if with(|s| s.logical_browser.contains_key(&logical)) {
        select_tab(logical);
        return;
    }
    with(|s| s.pending_tab_ids.push_back(logical));
    if create_tab(url, None) != 1 {
        with(|s| s.pending_tab_ids.retain(|id| *id != logical));
    }
}

pub fn close_tab(logical: u64) {
    let id = with(|s| s.logical_browser.remove(&logical));
    let Some(id) = id else { return };
    let browser = with(|s| s.tabs.iter().find(|b| b.identifier() == id).cloned());
    with(|s| {
        s.tab_logical.remove(&id);
        s.tab_snap.remove(&logical);
        s.tab_surf.remove(&id);
        s.tab_closed += 1;
        if s.active_tab == logical {
            s.active_tab = s.logical_browser.keys().min().copied().unwrap_or(0);
        }
    });
    if let Some(browser) = browser {
        if let Some(host) = browser.host() {
            host.close_browser(1);
        }
    }
    let active_tab = with(|s| s.active_tab);
    restore_active(active_tab);
}

/// Routes a non-web scheme to the OS. A harness can point
/// `TFT_CEF_EXTERNAL_LOG` at a file to observe it without launching an app.
pub fn handle_external(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else {
        return false;
    };
    if !matches!(
        scheme.to_ascii_lowercase().as_str(),
        "mailto" | "tel" | "sms" | "facetime" | "maps"
    ) {
        return false;
    }
    if let Ok(path) = std::env::var("TFT_CEF_EXTERNAL_LOG") {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(file, "{url}");
        }
    } else {
        with(|s| {
            s.file_events
                .push(tft_browser::ipc::Event::OpenExternal { url: url.into() })
        });
    }
    true
}

pub fn hide_all() {
    with(|s| {
        for id in s.logical_browser.keys().copied().collect::<Vec<_>>() {
            s.tab_hidden.insert(id, true);
        }
        for browser in std::iter::once(s.main.clone())
            .flatten()
            .chain(s.tabs.iter().cloned())
        {
            if let Some(host) = browser.host() {
                host.was_hidden(1);
            }
        }
    });
}

/// The active tab and each tab's id, title, url, browser id and hover state.
pub type TabList = (u64, Vec<(u64, String, String, u64, bool)>);

pub fn tab_list() -> TabList {
    with(|s| {
        let mut tabs: Vec<(u64, String, String, u64, bool)> = s
            .tab_snap
            .iter()
            .map(|(id, snap)| {
                let paints = s
                    .logical_browser
                    .get(id)
                    .and_then(|browser| s.tab_paints.get(browser).copied())
                    .unwrap_or(0);
                let hidden = s.tab_hidden.get(id).copied().unwrap_or(false);
                (*id, snap.url.clone(), snap.title.clone(), paints, hidden)
            })
            .collect();
        tabs.sort_by_key(|(id, _, _, _, _)| *id);
        (s.active_tab, tabs)
    })
}

// ---------------------------------------------------------------- render handler
wrap_render_handler! {
    pub struct RH {
        which: Which,
    }
    impl RenderHandler {
        fn view_rect(&self, _b: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                // Tabs share the main pane's viewport. Only the popup uses the
                // separate popup size; treating a tab like a popup rendered it
                // at 480x600 and stretched it across the pane.
                let (w, h) = with(|s| match self.which {
                    Which::Popup => s.size[1],
                    Which::Main | Which::Tab => s.size[0],
                });
                rect.x = 0;
                rect.y = 0;
                rect.width = (w as i32).max(1);
                rect.height = (h as i32).max(1);
            }
        }

        fn on_popup_show(&self, _b: Option<&mut Browser>, show: ::std::os::raw::c_int) {
            with(|s| {
                s.widget_visible = show != 0;
                if show == 0 {
                    s.surf[2] = Surf::default();
                }
                s.log.push(format!("on_popup_show {show}"));
            });
        }

        fn on_popup_size(&self, _b: Option<&mut Browser>, rect: Option<&Rect>) {
            if let Some(r) = rect {
                with(|s| {
                    s.widget = (r.x, r.y, r.width, r.height);
                    s.log.push(format!("on_popup_size {},{} {}x{}", r.x, r.y, r.width, r.height));
                });
            }
        }

        fn screen_info(&self, _b: Option<&mut Browser>, info: Option<&mut ScreenInfo>) -> ::std::os::raw::c_int {
            if let Some(info) = info {
                info.device_scale_factor = with(|s| s.scale);
                return true as _;
            }
            false as _
        }

        fn on_paint(
            &self,
            browser: Option<&mut Browser>,
            type_: PaintElementType,
            _dirty: Option<&[Rect]>,
            buffer: *const u8,
            width: ::std::os::raw::c_int,
            height: ::std::os::raw::c_int,
        ) {
            if buffer.is_null() || width <= 0 || height <= 0 {
                return;
            }
            if self.which == Which::Tab {
                let id = browser.map(|b| b.identifier()).unwrap_or(-1);
                let len = (width * height * 4) as usize;
                let src = unsafe { std::slice::from_raw_parts(buffer, len) };
                with(|s| {
                    *s.tab_paints.entry(id).or_insert(0) += 1;
                    let generation = s.tab_surf.get(&id).map_or(1, |s| s.generation + 1);
                    s.tab_surf.insert(
                        id,
                        Surf {
                            data: src.to_vec(),
                            w: width as u32,
                            h: height as u32,
                            generation,
                        },
                    );
                    if s.tab_logical.get(&id) == Some(&s.active_tab) {
                        s.surf[0].data.clear();
                        s.surf[0].data.extend_from_slice(src);
                        s.surf[0].w = width as u32;
                        s.surf[0].h = height as u32;
                        s.surf[0].generation = s.surf[0].generation.wrapping_add(1);
                    }
                });
                return;
            }
            let is_widget = type_ == PaintElementType::POPUP;
            if !is_widget && type_ != PaintElementType::default() {
                return;
            }
            let t = Instant::now();
            let len = (width * height * 4) as usize;
            let src = unsafe { std::slice::from_raw_parts(buffer, len) };
            with(|s| {
                let f = &mut s.surf[if is_widget { 2 } else { self.which as usize }];
                f.data.clear();
                f.data.extend_from_slice(src);
                f.w = width as u32;
                f.h = height as u32;
                f.generation += 1;
                s.paint_count += 1;
                s.paint_copy_us += t.elapsed().as_micros();
            });
        }
    }
}

// ---------------------------------------------------------------- life span (popup 포함)
wrap_life_span_handler! {
    pub struct LSH {
        which: Which,
    }
    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            disposition: WindowOpenDisposition,
            user_gesture: ::std::os::raw::c_int,
            features: Option<&PopupFeatures>,
            window_info: Option<&mut WindowInfo>,
            client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_js_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            // Cmd+click, middle click, and target=_blank open workspace tabs,
            // not a windowless popup overlay.
            if matches!(
                disposition,
                WindowOpenDisposition::NEW_FOREGROUND_TAB
                    | WindowOpenDisposition::NEW_BACKGROUND_TAB
                    | WindowOpenDisposition::SINGLETON_TAB
                    | WindowOpenDisposition::SWITCH_TO_TAB
            ) {
                let foreground = disposition != WindowOpenDisposition::NEW_BACKGROUND_TAB;
                with(|s| {
                    s.file_events.push(tft_browser::ipc::Event::OpenTab {
                        url: url.clone(),
                        foreground,
                    })
                });
                return 1;
            }
            let (pw, ph) = features.map(|f| (f.width, f.height)).unwrap_or((0, 0));
            let blocked = with(|s| {
                s.popup_log.push(format!("popup url={url} gesture={user_gesture} features={pw}x{ph}"));
                s.block_no_gesture && user_gesture == 0
            });
            if blocked {
                return 1; // 1 = 팝업 취소 (사용자 제스처 없는 팝업 차단 정책)
            }
            with(|s| {
                s.log.push(format!("on_before_popup url={url} features={pw}x{ph}"));
                s.popups_opened += 1;
                let (w, h) = if pw > 0 && ph > 0 { (pw as f32, ph as f32) } else { (480.0, 600.0) };
                s.size[1] = (w, h);
            });
            // 팝업도 windowless 로 만들어 gpui 가 그리게 한다. window.opener 관계는 CEF 가 유지한다.
            if let Some(wi) = window_info {
                wi.windowless_rendering_enabled = 1;
            }
            if let Some(c) = client {
                *c = Some(make_client(Which::Popup));
            }
            0 // 0 = 팝업 허용
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(b) = browser else { return };
            let is_popup = b.is_popup() == 1;
            let b = b.clone();
            with(|s| s.log.push(format!("created browser id={} which={:?} popup={is_popup} url={}", b.identifier(), self.which, b.main_frame().map(|f| CefString::from(&f.url()).to_string()).unwrap_or_default())));
            let id = b.identifier();
            let browser_host = b.host();
            let mut selected = None;
            with(|s| {
                if is_popup {
                    s.popup = Some(b);
                } else if self.which == Which::Tab {
                    let logical = s.pending_tab_ids.pop_front().unwrap_or_else(|| {
                        let id = s.next_anon_tab;
                        s.next_anon_tab += 1;
                        id
                    });
                    s.logical_browser.insert(logical, id);
                    s.tab_logical.insert(id, logical);
                    s.tab_snap.entry(logical).or_default();
                    s.tab_hidden.insert(logical, true);
                    s.tabs.push(b.clone());
                    if let Some(host) = b.host() {
                        host.was_hidden(1);
                    }
                    if s.pending_select == Some(logical) {
                        s.pending_select = None;
                        selected = Some(logical);
                    }
                } else {
                    s.logical_browser.insert(0, id);
                    s.tab_logical.insert(id, 0);
                    s.tab_snap.entry(0).or_default();
                    s.tab_hidden.insert(0, false);
                    s.main = Some(b);
                }
            });
            if let Some(dark) = with(|s| s.theme_dark) {
                if let Some(host) = browser_host {
                    crate::adapter::apply_theme_to_host(&host, dark);
                }
            }
            if let Some(logical) = selected {
                select_tab(logical);
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            let Some(b) = browser else { return };
            if self.which == Which::Tab {
                let id = b.identifier();
                with(|s| {
                    s.tabs.retain(|t| t.identifier() != id);
                    if let Some(logical) = s.tab_logical.remove(&id) {
                        s.logical_browser.remove(&logical);
                        s.tab_snap.remove(&logical);
                        s.tab_surf.remove(&id);
                        s.tab_hidden.remove(&logical);
                        s.tab_closed += 1;
                        if s.active_tab == logical {
                            s.active_tab =
                                s.logical_browser.keys().min().copied().unwrap_or(0);
                        }
                    }
                });
                return;
            }
            if b.is_popup() == 1 {
                with(|s| {
                    s.popup = None;
                    s.popups_closed += 1;
                    s.surf[1] = Surf::default();
                    s.log.push("popup closed".into());
                });
            }
        }
    }
}

// ---------------------------------------------------------------- display (콘솔 로그)
wrap_display_handler! {
    pub struct DH {
        which: Which,
    }
    impl DisplayHandler {
        fn on_console_message(
            &self,
            _b: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            source: Option<&CefString>,
            line: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let m = message.map(|m| m.to_string()).unwrap_or_default();
            let s = source.map(|m| m.to_string()).unwrap_or_default();
            with(|st| st.log.push(format!("[console:{:?}] {m} ({s}:{line})", self.which)));
            0
        }

        fn on_loading_progress_change(&self, _b: Option<&mut Browser>, progress: f64) {
            with(|s| s.progress = progress);
        }

        fn on_address_change(&self, b: Option<&mut Browser>, _f: Option<&mut Frame>, url: Option<&CefString>) {
            let u = url.map(|u| u.to_string()).unwrap_or_default();
            let Some(logical) = b.and_then(|b| logical_of(b)) else { return };
            update_snap(logical, |snap| snap.url = u.clone());
            if active(logical) {
                with(|s| s.address = u);
            }
        }

        fn on_favicon_urlchange(&self, _b: Option<&mut Browser>, icon_urls: Option<&mut CefStringList>) {
            let _ = icon_urls;
            with(|s| s.favicons.push("favicon_urlchange".into()));
        }

        fn on_title_change(&self, b: Option<&mut Browser>, title: Option<&CefString>) {
            let t = title.map(|t| t.to_string()).unwrap_or_default();
            let Some(logical) = b.and_then(|b| logical_of(b)) else { return };
            update_snap(logical, |snap| snap.title = t.clone());
            if active(logical) {
                with(|s| s.title = t);
            }
        }

        fn on_cursor_change(
            &self,
            _b: Option<&mut Browser>,
            _cursor: *mut u8,
            type_: CursorType,
            _info: Option<&CursorInfo>,
        ) -> ::std::os::raw::c_int {
            let k = if type_ == CursorType::HAND { 1 } else if type_ == CursorType::IBEAM { 2 } else if type_ == CursorType::CROSS { 3 } else { 0 };
            with(|st| {
                st.log.push(format!("cursor_change {:?} -> {k}", type_));
                if st.cursor != k {
                    st.cursor = k;
                    st.ui_gen += 1;
                }
            });
            0
        }
    }
}

// ---------------------------------------------------------------- context menu: 네이티브 메뉴 대신 gpui 가 그린다
wrap_context_menu_handler! {
    pub struct CMH {}
    impl ContextMenuHandler {
        fn on_before_context_menu(
            &self,
            _b: Option<&mut Browser>,
            _f: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            model: Option<&mut MenuModel>,
        ) {
            if let Some(m) = model {
                m.clear(); // CEF 기본 메뉴 항목 제거
            }
            if let Some(p) = params {
                let link = CefString::from(&p.link_url()).to_string();
                let image = if p.media_type() == ContextMenuMediaType::IMAGE {
                    CefString::from(&p.source_url()).to_string()
                } else {
                    String::new()
                };
                let (x, y) = (p.xcoord(), p.ycoord());
                with(|s| {
                    s.ctx = Some((x, y, link, image));
                    s.ui_gen += 1;
                    s.log.push(format!("context_menu at {x},{y}"));
                });
            }
        }
    }
}

// ---------------------------------------------------------------- download
wrap_download_handler! {
    pub struct DLH {}
    impl DownloadHandler {
        fn can_download(&self, _b: Option<&mut Browser>, _url: Option<&CefString>, _m: Option<&CefString>) -> ::std::os::raw::c_int {
            1
        }

        fn on_before_download(
            &self,
            _b: Option<&mut Browser>,
            _item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> ::std::os::raw::c_int {
            let name = suggested_name.map(|n| n.to_string()).unwrap_or_else(|| "download".into());
            // By default Chromium shows the platform save dialog. Harnesses
            // set TFT_CEF_DOWNLOAD_AUTO=1 to keep the fixed download path.
            if std::env::var("TFT_CEF_DOWNLOAD_AUTO").ok().as_deref() != Some("1") {
                if let Some(cb) = callback {
                    cb.cont(None, 1);
                }
                with(|s| s.downloads.push(format!("dialog {name}")));
                return 1;
            }
            // Save where a browser normally does; collisions get " (1)".
            let dir = std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from("."))
                .join("Downloads");
            let _ = std::fs::create_dir_all(&dir);
            let mut path = dir.join(&name);
            if path.exists() {
                let path_name = std::path::Path::new(&name);
                let stem = path_name
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| name.clone());
                let ext = path_name
                    .extension()
                    .map(|e| format!(".{}", e.to_string_lossy()))
                    .unwrap_or_default();
                let mut n = 1;
                while path.exists() {
                    path = dir.join(format!("{stem} ({n}){ext}"));
                    n += 1;
                }
            }
            with(|s| s.downloads.push(format!("start {name}")));
            if let Some(cb) = callback {
                // show_dialog=0: the app chooses the path (a save dialog is P1).
                cb.cont(Some(&CefString::from(path.to_string_lossy().as_ref())), 0);
            }
            1
        }

        fn on_download_updated(&self, _b: Option<&mut Browser>, item: Option<&mut DownloadItem>, cb: Option<&mut DownloadItemCallback>) {
            let Some(item) = item else { return };
            let id = item.id();
            let path = CefString::from(&item.full_path()).to_string();
            let mut name = CefString::from(&item.suggested_file_name()).to_string();
            if name.is_empty() {
                name = std::path::Path::new(&path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "download".into());
            }
            let received = item.received_bytes();
            let total = item.total_bytes();
            let complete = item.is_complete() == 1;
            let canceled = item.is_canceled() == 1;
            with(|s| {
                if let Some(cb) = cb {
                    if !complete && !canceled {
                        s.download_callbacks.insert(id, cb.clone());
                    } else {
                        s.download_callbacks.remove(&id);
                    }
                }
                if complete {
                    s.downloads.push(format!("complete {received} bytes"));
                }
                s.file_events.push(tft_browser::ipc::Event::Download {
                    id,
                    name,
                    path,
                    received,
                    total,
                    complete,
                    canceled,
                });
            });
        }
    }
}

// ---------------------------------------------------------------- file chooser (<input type=file>)
wrap_dialog_handler! {
    pub struct DGH {}
    impl DialogHandler {
        fn on_file_dialog(
            &self,
            _b: Option<&mut Browser>,
            mode: FileDialogMode,
            title: Option<&CefString>,
            default: Option<&CefString>,
            _filters: Option<&mut CefStringList>,
            _exts: Option<&mut CefStringList>,
            _descs: Option<&mut CefStringList>,
            callback: Option<&mut FileDialogCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(cb) = callback else { return 0 };
            // A harness can pin one path; normal runs ask the GPUI client to
            // show the platform dialog.
            let fixed = with(|s| {
                s.log.push("on_file_dialog".into());
                s.upload_path.clone()
            });
            if let Some(path) = fixed {
                let mut list = CefStringList::new();
                list.append(&path);
                cb.cont(Some(&mut list));
                return 1;
            }
            let title = title.map(|t| t.to_string()).unwrap_or_else(|| "Open File".into());
            let multiple = mode == FileDialogMode::OPEN_MULTIPLE;
            let save = mode == FileDialogMode::SAVE;
            let suggested = default.map(|d| d.to_string()).unwrap_or_default();
            let id = with(|s| {
                let id = s.next_file_dialog;
                s.next_file_dialog += 1;
                s.file_callbacks.push((id, cb.clone()));
                s.file_events.push(tft_browser::ipc::Event::FileDialog {
                    id,
                    title,
                    multiple,
                    save,
                    suggested,
                });
                id
            });
            let _ = id;
            1
        }
    }
}

// ---------------------------------------------------------------- load / find / jsdialog / request
wrap_load_handler! {
    pub struct LDH {}
    impl LoadHandler {
        fn on_loading_state_change(&self, b: Option<&mut Browser>, is_loading: ::std::os::raw::c_int, back: ::std::os::raw::c_int, fwd: ::std::os::raw::c_int) {
            let state = (is_loading == 1, back == 1, fwd == 1);
            let Some(logical) = b.and_then(|b| logical_of(b)) else { return };
            update_snap(logical, |snap| snap.loading = state);
            with(|s| {
                s.load_events += 1;
                if s.active_tab == logical {
                    s.loading = state;
                }
            });
        }
        fn on_load_start(&self, b: Option<&mut Browser>, frame: Option<&mut Frame>, _t: TransitionType) {
            // Navigating the page dismisses any popup it opened; OAuth stays
            // open because its own browser is the one loading.
            let is_popup = b.as_ref().map(|b| b.is_popup() == 1).unwrap_or(false);
            if !is_popup {
                if let Some(popup) = with(|s| s.popup.take()) {
                    if let Some(host) = popup.host() {
                        host.close_browser(1);
                    }
                }
            }
            let (Some(frame), Some(logical)) = (frame, b.and_then(|b| logical_of(b))) else { return };
            if frame.is_main() != 1 {
                return;
            }
            let url = CefString::from(&frame.url()).to_string();
            if url.starts_with("chrome-error") {
                return;
            }
            // A new main-frame document supersedes an earlier error, but the
            // error page CEF loads for a failed URL must keep its message.
            let clear = with(|s| s.tab_snap.get(&logical).and_then(|snap| snap.error_url.clone())
                .as_deref() != Some(url.as_str()));
            if clear {
                update_snap(logical, |snap| { snap.errors.clear(); snap.error_url = None; });
                if active(logical) {
                    with(|s| { s.load_errors.clear(); s.error_url = None; });
                }
            }
        }
        fn on_load_error(&self, _b: Option<&mut Browser>, _f: Option<&mut Frame>, code: Errorcode, text: Option<&CefString>, url: Option<&CefString>) {
            // CEF follows a failed load with an aborted event for the same
            // URL; keeping it would replace the useful error.
            if code == Errorcode::ABORTED {
                return;
            }
            let t = text.map(|t| t.to_string()).unwrap_or_default();
            let u = url.map(|t| t.to_string()).unwrap_or_default();
            if code == Errorcode::INVALID_AUTH_CREDENTIALS && !u.is_empty() {
                let origin = u
                    .split_once("://")
                    .map(|(_, rest)| rest.split('/').next().unwrap_or(rest))
                    .unwrap_or(&u)
                    .to_string();
                let id = with(|s| {
                    let id = s.next_dialog;
                    s.next_dialog += 1;
                    s.auth_retries.insert(id, (u.clone(), origin.clone()));
                    s.file_events.push(tft_browser::ipc::Event::AuthRequest {
                        id,
                        origin,
                        realm: "HTTP authentication".into(),
                        is_proxy: false,
                    });
                    id
                });
                let _ = id;
            }
            let Some(logical) = _b.and_then(|b| logical_of(b)) else { return };
            update_snap(logical, |snap| {
                snap.error_url = Some(u.clone());
                snap.errors.push(format!("{code:?} {t} {u}"));
            });
            if active(logical) {
                with(|s| {
                    s.error_url = Some(u.clone());
                    s.load_errors.push(format!("{code:?} {t} {u}"));
                });
            }
        }
    }
}

wrap_find_handler! {
    pub struct FDH {}
    impl FindHandler {
        fn on_find_result(&self, _b: Option<&mut Browser>, _id: ::std::os::raw::c_int, count: ::std::os::raw::c_int, _rect: Option<&Rect>, active: ::std::os::raw::c_int, final_update: ::std::os::raw::c_int) {
            with(|s| s.find = (count, active, final_update == 1));
        }
    }
}

wrap_jsdialog_handler! {
    pub struct JDH {}
    impl JsdialogHandler {
        fn on_jsdialog(
            &self,
            _b: Option<&mut Browser>,
            _origin: Option<&CefString>,
            dialog_type: JsdialogType,
            message: Option<&CefString>,
            _default_prompt: Option<&CefString>,
            callback: Option<&mut JsdialogCallback>,
            _suppress: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let m = message.map(|m| m.to_string()).unwrap_or_default();
            let kind = match dialog_type {
                JsdialogType::ALERT => "alert",
                JsdialogType::CONFIRM => "confirm",
                JsdialogType::PROMPT => "prompt",
                _ => "dialog",
            }
            .to_string();
            let default_prompt = _default_prompt.map(|p| p.to_string()).unwrap_or_default();
            with(|s| s.dialogs.push(format!("{kind}:{m}")));
            if let Some(cb) = callback {
                let id = with(|s| {
                    let id = s.next_dialog;
                    s.next_dialog += 1;
                    s.js_callbacks.insert(id, (cb.clone(), false));
                    s.file_events.push(tft_browser::ipc::Event::JsDialog {
                        id,
                        kind,
                        message: m,
                        default_prompt,
                    });
                    id
                });
                let _ = id;
            }
            1
        }
        fn on_before_unload_dialog(&self, _b: Option<&mut Browser>, message: Option<&CefString>, _is_reload: ::std::os::raw::c_int, callback: Option<&mut JsdialogCallback>) -> ::std::os::raw::c_int {
            let m = message.map(|m| m.to_string()).unwrap_or_default();
            with(|s| s.dialogs.push(format!("beforeunload:{m}")));
            if let Some(cb) = callback {
                with(|s| {
                    let id = s.next_dialog;
                    s.next_dialog += 1;
                    s.js_callbacks.insert(id, (cb.clone(), true));
                    s.file_events.push(tft_browser::ipc::Event::JsDialog {
                        id,
                        kind: "beforeunload".into(),
                        message: m,
                        default_prompt: String::new(),
                    });
                });
            }
            1
        }
    }
}

wrap_request_handler! {
    pub struct RQH {}
    impl RequestHandler {
        fn on_before_browse(
            &self,
            _b: Option<&mut Browser>,
            _f: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: ::std::os::raw::c_int,
            _is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let Some(request) = request else { return 0 };
            let url = CefString::from(&request.url()).to_string();
            if handle_external(&url) {
                1
            } else {
                0
            }
        }

        fn on_open_urlfrom_tab(
            &self,
            _b: Option<&mut Browser>,
            _f: Option<&mut Frame>,
            target_url: Option<&CefString>,
            disposition: WindowOpenDisposition,
            _user_gesture: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            if matches!(
                disposition,
                WindowOpenDisposition::NEW_FOREGROUND_TAB
                    | WindowOpenDisposition::NEW_BACKGROUND_TAB
                    | WindowOpenDisposition::SINGLETON_TAB
                    | WindowOpenDisposition::SWITCH_TO_TAB
            ) {
                let foreground = disposition != WindowOpenDisposition::NEW_BACKGROUND_TAB;
                with(|s| {
                    s.file_events.push(tft_browser::ipc::Event::OpenTab {
                        url: url.clone(),
                        foreground,
                    })
                });
                1
            } else {
                0
            }
        }

        fn auth_credentials(
            &self,
            _b: Option<&mut Browser>,
            origin_url: Option<&CefString>,
            is_proxy: ::std::os::raw::c_int,
            host: Option<&CefString>,
            port: ::std::os::raw::c_int,
            realm: Option<&CefString>,
            _scheme: Option<&CefString>,
            callback: Option<&mut AuthCallback>,
        ) -> ::std::os::raw::c_int {
            let o = origin_url.map(|s| s.to_string()).unwrap_or_default();
            let h = host.map(|s| s.to_string()).unwrap_or_default();
            let r = realm.map(|s| s.to_string()).unwrap_or_default();
            AUTH_REQUESTS.lock().unwrap().push(format!("auth origin={o} host={h}:{port} realm={r} proxy={is_proxy} thread={:?}", std::thread::current().name()));
            let creds = AUTH_CREDENTIALS.lock().unwrap().clone();
            if let (Some(cb), Some((u, p))) = (callback.as_ref(), creds) {
                cb.cont(Some(&CefString::from(u.as_str())), Some(&CefString::from(p.as_str())));
                return 1;
            }
            let key = format!("{o}|{r}");
            if let Some((u, p)) = with(|s| s.auth_cache.get(&key).cloned()) {
                if let Some(cb) = callback {
                    cb.cont(Some(&CefString::from(u.as_str())), Some(&CefString::from(p.as_str())));
                }
                return 1;
            }
            let Some(cb) = callback else { return 0 };
            with(|s| {
                let id = s.next_dialog;
                s.next_dialog += 1;
                s.auth_callbacks.insert(id, (cb.clone(), key.clone()));
                s.file_events.push(tft_browser::ipc::Event::AuthRequest {
                    id,
                    origin: o,
                    realm: r,
                    is_proxy: is_proxy != 0,
                });
            });
            1
        }

        fn on_render_process_terminated(&self, _b: Option<&mut Browser>, status: TerminationStatus, code: ::std::os::raw::c_int, text: Option<&CefString>) {
            let t = text.map(|t| t.to_string()).unwrap_or_default();
            with(|s| {
                s.terminated += 1;
                s.log.push(format!("render_process_terminated {status:?} code={code} {t}"));
            });
        }
    }
}

wrap_pdf_print_callback! {
    pub struct PDFCB {}
    impl PdfPrintCallback {
        fn on_pdf_print_finished(&self, path: Option<&CefString>, ok: ::std::os::raw::c_int) {
            let path = path.map(|p| p.to_string()).unwrap_or_default();
            with(|s| {
                s.file_events.push(tft_browser::ipc::Event::PdfSaved {
                    path,
                    ok: ok == 1,
                })
            });
        }
    }
}

wrap_permission_handler! {
    pub struct PH {}
    impl PermissionHandler {
        fn on_show_permission_prompt(
            &self,
            _b: Option<&mut Browser>,
            _prompt_id: u64,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(cb) = callback else { return 0 };
            let origin = requesting_origin.map(|o| o.to_string()).unwrap_or_default();
            with(|s| {
                let id = s.next_dialog;
                s.next_dialog += 1;
                s.permission_callbacks.insert(id, cb.clone());
                s.file_events.push(tft_browser::ipc::Event::PermissionRequest {
                    id,
                    origin,
                    permissions: requested_permissions,
                    media: false,
                });
            });
            1
        }

        fn on_request_media_access_permission(
            &self,
            _b: Option<&mut Browser>,
            _f: Option<&mut Frame>,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(cb) = callback else { return 0 };
            let origin = requesting_origin.map(|o| o.to_string()).unwrap_or_default();
            with(|s| {
                let id = s.next_dialog;
                s.next_dialog += 1;
                s.media_callbacks.insert(id, (cb.clone(), requested_permissions));
                s.file_events.push(tft_browser::ipc::Event::PermissionRequest {
                    id,
                    origin,
                    permissions: requested_permissions,
                    media: true,
                });
            });
            1
        }
    }
}

wrap_client! {
    pub struct CB {
        which: Which,
    }
    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(RH::new(self.which))
        }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(LSH::new(self.which))
        }
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(DH::new(self.which))
        }
        fn load_handler(&self) -> Option<LoadHandler> {
            Some(LDH::new())
        }
        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(PH::new())
        }
        fn find_handler(&self) -> Option<FindHandler> {
            Some(FDH::new())
        }
        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(JDH::new())
        }
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(RQH::new())
        }
        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(CMH::new())
        }
        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(DLH::new())
        }
        fn dialog_handler(&self) -> Option<DialogHandler> {
            Some(DGH::new())
        }
        fn on_process_message_received(
            &self,
            _b: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _src: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> ::std::os::raw::c_int {
            let _ = (frame, message);
            0
        }
    }
}

pub fn make_client(which: Which) -> Client {
    CB::new(which)
}

// ---------------------------------------------------------------- app / browser process handler
wrap_browser_process_handler! {
    pub struct BPH {}
    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            with(|s| s.ready = true);
        }

    }
}

/// CEF has no WebAuthn UI for OSR. A pending `navigator.credentials.get`
/// opens a browser-side modal that is never painted, blocks page hit testing,
/// and only clears when the request times out. Report passkeys as unavailable
/// so sites fall back to password/other sign-in methods.
const WEBAUTHN_GUARD: &str = r#"
(() => {
  if (window.__tftWebAuthnGuard) return;
  window.__tftWebAuthnGuard = true;
  const unavailable = () =>
    Promise.reject(new DOMException('Passkeys are unavailable in TFT', 'NotAllowedError'));
  const wrap = (target, name, rejectPublicKey) => {
    const original = target && target[name];
    if (typeof original !== 'function') return;
    const wrapped = function (options) {
      if (options && options.publicKey && rejectPublicKey) return unavailable();
      return original.apply(this, arguments);
    };
    try { Object.defineProperty(target, name, { value: wrapped, configurable: true }); }
    catch (_) { try { target[name] = wrapped; } catch (_) {} }
  };
  const credentials = navigator.credentials;
  if (credentials) {
    wrap(Object.getPrototypeOf(credentials), 'get', true);
    wrap(Object.getPrototypeOf(credentials), 'create', true);
  }
  if (window.PublicKeyCredential) {
    const falseFn = () => Promise.resolve(false);
    try {
      Object.defineProperty(PublicKeyCredential, 'isUserVerifyingPlatformAuthenticatorAvailable',
        { value: falseFn, configurable: true });
    } catch (_) {}
    try {
      Object.defineProperty(PublicKeyCredential, 'isConditionalMediationAvailable',
        { value: falseFn, configurable: true });
    } catch (_) {}
  }
})();
"#;

wrap_render_process_handler! {
    pub struct RPH {}
    impl RenderProcessHandler {
        fn on_context_created(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            let Some(context) = context else { return };
            context.enter();
            let code = CefString::from(WEBAUTHN_GUARD);
            let url = CefString::from("tft://webauthn-guard.js");
            let mut retval: Option<V8Value> = None;
            let mut exception: Option<V8Exception> = None;
            let _ = context.eval(
                Some(&code),
                Some(&url),
                0,
                Some(&mut retval),
                Some(&mut exception),
            );
            context.exit();
        }
    }
}

wrap_app! {
    pub struct AppB {}
    impl App {
        fn on_before_command_line_processing(
            &self,
            _process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            let Some(cl) = command_line else { return };
            // 개발 중 키체인 프롬프트 방지 (Electron 개발 모드와 동일한 관행)
            cl.append_switch(Some(&"use-mock-keychain".into()));
            cl.append_switch(Some(&"no-startup-window".into()));
            // DevTools needs its loopback endpoint while the app is running.
            // The port comes from the harness when set, else a pid-derived
            // loopback port that is stored for `browser:devtools`.
            let port = std::env::var("TFT_CEF_DEBUG_PORT")
                .ok()
                .and_then(|port| port.parse::<u16>().ok())
                .or_else(|| {
                    let candidate = 39000 + (std::process::id() % 1000) as u16;
                    std::net::TcpListener::bind(("127.0.0.1", candidate))
                        .ok()
                        .map(|_| candidate)
                });
            if let Some(port) = port {
                with(|s| s.debug_port = Some(port));
                let value = CefString::from(port.to_string().as_str());
                cl.append_switch_with_value(Some(&"remote-debugging-port".into()), Some(&value));
                // Only the locally served DevTools frontend may attach; a
                // page loaded in this browser must not be able to drive it.
                let origin = CefString::from(format!("http://127.0.0.1:{port}").as_str());
                cl.append_switch_with_value(Some(&"remote-allow-origins".into()), Some(&origin));
            }
            // Google 로그인(비밀번호 단계)에서 passkey/iCloud 키체인 인증이 시작되며 OSR(네이티브 anchor 없음)에서 크래시하는 문제의 가설 검증:
            // iCloud 키체인 passkey 경로를 끈다. 되돌려 재현하려면 SPIKE_ENABLE_ICLOUD_PASSKEY=1
            cl.append_switch_with_value(
                Some(&"disable-features".into()),
                Some(&"WebAuthenticationICloudKeychainForActiveWithDrive,WebAuthenticationICloudKeychainForActiveWithoutDrive,WebAuthenticationICloudKeychainForInactiveWithDrive,WebAuthenticationICloudKeychainForInactiveWithoutDrive,WebAuthenticationICloudKeychainForGoogle".into()),
            );
            // 로그인 크래시 조사용: WebAuthn/passkey/키체인 관련 상세 로그
            cl.append_switch(Some(&"enable-logging".into()));
            cl.append_switch_with_value(Some(&"vmodule".into()), Some(&"*webauthn*=2,*authenticator*=2,*touch_id*=2,*keychain*=2,*fido*=2".into()));
        }
        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(BPH::new())
        }

        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(RPH::new())
        }
    }
}

wrap_app! {
    pub struct HelperApp {}
    impl App {
        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(RPH::new())
        }
    }
}

pub fn make_helper_app() -> App {
    HelperApp::new()
}

pub fn make_app() -> App {
    AppB::new()
}

pub fn create_main_browser(url: &str) -> bool {
    let style = RuntimeStyle::ALLOY;
    let wi = WindowInfo {
        windowless_rendering_enabled: 1,
        runtime_style: style,
        ..Default::default()
    };
    let mut client = make_client(Which::Main);
    let bs = BrowserSettings {
        windowless_frame_rate: 60,
        // OSR 기본 배경은 투명 → 배경 미지정 페이지에서 gpui 뒷면이 비친다. 불투명 흰색으로 지정.
        background_color: 0xFFFF_FFFF,
        ..Default::default()
    };
    let created = browser_host_create_browser(
        Some(&wi),
        Some(&mut client),
        Some(&CefString::from(url)),
        Some(&bs),
        None,
        None,
    );
    created == 1
}

/// 프로필 prefs 로 비밀번호 관리자/자동완성을 끈다. (passkey 조건부 요청은 이 기능들이 입력칸의 autocomplete=webauthn 을 보고 시작한다)
/// SPIKE_PREFS=off 일 때 적용. 반드시 UI 스레드에서, 컨텍스트 초기화 이후에 호출.
pub fn apply_prefs_off() -> Vec<String> {
    let mut out = vec![];
    let Some(ctx) = request_context_get_global_context() else {
        return vec!["no global context".into()];
    };
    for name in [
        "credentials_enable_service",
        "credentials_enable_autosignin",
        "profile.password_manager_enabled",
        "autofill.profile_enabled",
        "autofill.credit_card_enabled",
        "autofill.enabled",
    ] {
        let n = CefString::from(name);
        if ctx.has_preference(Some(&n)) != 1 {
            out.push(format!("{name}: not registered"));
            continue;
        }
        let Some(mut v) = value_create() else {
            continue;
        };
        v.set_bool(0);
        let mut err = CefString::default();
        let ok = ctx.set_preference(Some(&n), Some(&mut v), Some(&mut err));
        out.push(format!("{name}: set false -> {ok} {err}"));
    }
    out
}

/// 탭(추가 브라우저) 생성. ctx 를 주면 별도 프로필(캐시 경로)로 격리된다.
pub fn create_tab(url: &str, ctx: Option<&mut RequestContext>) -> i32 {
    let wi = WindowInfo {
        windowless_rendering_enabled: 1,
        ..Default::default()
    };
    let mut client = make_client(Which::Tab);
    let bs = BrowserSettings {
        windowless_frame_rate: 60,
        background_color: 0xFFFF_FFFF,
        ..Default::default()
    };
    browser_host_create_browser(
        Some(&wi),
        Some(&mut client),
        Some(&CefString::from(url)),
        Some(&bs),
        None,
        ctx,
    )
}

/// 별도 프로필 컨텍스트 생성. cache_path 가 비어 있으면 메모리 전용(시크릿).
pub fn make_context(cache_path: &str) -> Option<RequestContext> {
    let st = RequestContextSettings {
        size: size_of::<sys::cef_request_context_settings_t>(),
        cache_path: CefString::from(cache_path),
        ..Default::default()
    };
    request_context_create_context(Some(&st), None)
}
