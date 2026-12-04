use cef::{
    api_hash, args::Args, cookie_manager_get_global_manager, do_message_loop_work,
    drag_data_create, execute_process, initialize as cef_initialize,
    request_context_get_global_context, request_create, shutdown, sys, App, BrowserHost, CefString,
    CefStringList, ColorVariant, CompositionUnderline, CompositionUnderlineStyle,
    DragOperationsMask, ImplAuthCallback, ImplBrowser, ImplBrowserHost, ImplCommandLine,
    ImplCookieManager, ImplDownloadItemCallback, ImplDragData, ImplFileDialogCallback, ImplFrame,
    ImplJsdialogCallback, ImplMediaAccessCallback, ImplPermissionPromptCallback, ImplRequest,
    ImplRequestContext, LogSeverity, MouseButtonType, MouseEvent, PaintElementType,
    PdfPrintSettings, PermissionRequestResult, Range, Settings,
};

use crate::host::{self, with, Which};
use crate::keys;
use crate::types::{
    BrowserCommand, BrowserTarget, CursorIcon, RuntimeState, SurfaceSnapshot, SurfaceTarget,
};

fn vkey(key: &str) -> Option<i32> {
    Some(match key {
        "backspace" => 8,
        "tab" => 9,
        "enter" => 13,
        "escape" => 27,
        "space" => 32,
        "pageup" => 33,
        "pagedown" => 34,
        "end" => 35,
        "home" => 36,
        "left" => 37,
        "up" => 38,
        "right" => 39,
        "down" => 40,
        "delete" => 46,
        _ => return None,
    })
}

impl BrowserTarget {
    fn which(self) -> Which {
        match self {
            Self::Main => Which::Main,
            Self::Popup => Which::Popup,
        }
    }
}

impl SurfaceTarget {
    fn index(self) -> usize {
        match self {
            Self::Main => 0,
            Self::Popup => 1,
            Self::Widget => 2,
        }
    }
}

#[cfg(target_os = "macos")]
pub fn load_framework() -> cef::library_loader::LibraryLoader {
    let loader = cef::library_loader::LibraryLoader::new(&std::env::current_exe().unwrap(), false);
    assert!(
        loader.load(),
        "CEF framework load failed (run from the bundled .app)"
    );
    loader
}

pub fn args() -> Args {
    Args::new()
}

pub fn make_app() -> App {
    host::make_app()
}

pub fn verify_api_version() {
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
}

pub fn run_subprocess(args: &Args, app: &mut App) -> (bool, i32) {
    let command_line = args.as_cmd_line().unwrap();
    let is_browser = command_line.has_switch(Some(&CefString::from("type"))) != 1;
    let result = execute_process(Some(args.as_main_args()), Some(app), std::ptr::null_mut());
    (is_browser, result)
}

pub fn initialize(args: &Args, app: &mut App) -> bool {
    let data_dir = if let Some(path) = std::env::var_os("TFT_CEF_CACHE") {
        std::path::PathBuf::from(path)
    } else {
        #[cfg(target_os = "windows")]
        {
            std::path::PathBuf::from(
                std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA not set"),
            )
            .join("TFT/browser")
        }

        #[cfg(target_os = "macos")]
        {
            std::path::PathBuf::from(std::env::var_os("HOME").expect("HOME not set"))
                .join("Library/Application Support/TFT/browser")
        }

        #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
        {
            std::path::PathBuf::from(
                std::env::var_os("XDG_DATA_HOME")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| {
                        std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                            .join(".local/share")
                    }),
            )
            .join("tft/browser")
        }
    };

    let cache = data_dir.join("cef-cache");
    let log_dir = data_dir.join("logs");
    if std::fs::create_dir_all(&cache).is_err() || std::fs::create_dir_all(&log_dir).is_err() {
        return false;
    }

    let cache = cache.to_string_lossy().into_owned();
    let log_file = log_dir.join("cef.log");
    let log_file = log_file.to_string_lossy().into_owned();
    let settings = Settings {
        windowless_rendering_enabled: true as _,
        external_message_pump: true as _,
        // The sandbox needs a signed helper with entitlements; P0 uses the
        // unsandboxed embedded browser, as the feasibility spike did.
        no_sandbox: true as _,
        root_cache_path: CefString::from(cache.as_str()),
        cache_path: CefString::from(cache.as_str()),
        log_file: CefString::from(log_file.as_str()),
        log_severity: LogSeverity::INFO,
        ..Default::default()
    };
    if let Ok(path) = std::env::var("TFT_CEF_UPLOAD_PATH") {
        with(|s| s.upload_path = Some(path));
    }
    let initialized = cef_initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(app),
        std::ptr::null_mut(),
    );
    initialized == 1
}

pub fn message_loop_work() {
    do_message_loop_work();
}

pub fn flush_cookies() {
    if let Some(manager) = cookie_manager_get_global_manager(None) {
        manager.flush_store(None);
    }
}

pub fn shutdown_runtime() {
    shutdown();
}

pub fn is_ready() -> bool {
    with(|state| state.ready)
}

pub fn ensure_browser(initial_url: &str) -> bool {
    if with(|state| state.create_requested) {
        return true;
    }
    if !with(|state| state.ready) {
        return false;
    }
    let created = host::create_main_browser(initial_url);
    if created {
        with(|state| state.create_requested = true);
    }
    created
}

pub fn ensure_main_browser(initial_url: &str) {
    let _ = ensure_browser(initial_url);
}

pub fn revision() -> u64 {
    with(|state| {
        state.surf[0].generation
            + state.surf[1].generation
            + state.surf[2].generation
            + state.widget_visible as u64
            + state.ui_gen
    })
}

pub fn has_popup() -> bool {
    with(|state| state.popup.is_some())
}

pub fn popup_size() -> (f32, f32) {
    with(|state| state.size[1])
}

pub fn go_back() {
    if let Some(browser) = host::active_browser() {
        browser.go_back();
    }
}

pub fn go_forward() {
    if let Some(browser) = host::active_browser() {
        browser.go_forward();
    }
}

pub fn reload() {
    if let Some(browser) = host::active_browser() {
        browser.reload();
    }
}

pub fn stop_loading() {
    if let Some(browser) = host::active_browser() {
        browser.stop_load();
    }
}

/// Starts a new find session (`find_next == false`) or advances it.
pub fn find(query: &str, forward: bool, match_case: bool, find_next: bool) {
    if let Some(host) = host(Which::Main) {
        host.find(
            Some(&CefString::from(query)),
            forward as _,
            match_case as _,
            find_next as _,
        );
    }
}

pub fn stop_find() {
    if let Some(host) = host(Which::Main) {
        host.stop_finding(1);
    }
}

pub fn zoom(level: f64) {
    if let Some(host) = host(Which::Main) {
        host.set_zoom_level(level.clamp(-4.0, 4.0));
    }
}

pub fn edit(kind: tft_browser::ipc::EditKind) {
    use tft_browser::ipc::EditKind;
    let Some(frame) = host::active_browser()
        .and_then(|browser| browser.focused_frame().or_else(|| browser.main_frame()))
    else {
        return;
    };
    match kind {
        EditKind::Undo => frame.undo(),
        EditKind::Redo => frame.redo(),
        EditKind::Cut => frame.cut(),
        EditKind::Copy => frame.copy(),
        EditKind::Paste => frame.paste(),
        EditKind::SelectAll => frame.select_all(),
    }
}

pub fn find_result() -> (i32, i32) {
    with(|s| (s.find.0, s.find.1))
}

pub fn tab_list() -> host::TabList {
    host::tab_list()
}

pub fn new_tab(id: u64, url: &str) {
    host::new_tab(id, url);
}

pub fn select_tab(id: u64) {
    host::select_tab(id);
}

pub fn close_tab(id: u64) {
    host::close_tab(id);
}

pub fn hide_all() {
    host::hide_all();
}

pub fn js_dialog_result(id: u64, accept: bool, prompt: &str) {
    let cb = with(|s| s.js_callbacks.remove(&id));
    if let Some((cb, before_unload)) = cb {
        let prompt = CefString::from(prompt);
        cb.cont(
            accept as _,
            if before_unload { None } else { Some(&prompt) },
        );
    }
}

fn base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub fn auth_result(id: u64, username: &str, password: &str) {
    let retry = with(|s| s.auth_retries.remove(&id));
    if let Some((url, origin)) = retry {
        if username.is_empty() && password.is_empty() {
            return;
        }
        if let Some(frame) = host::active_browser().and_then(|browser| browser.main_frame()) {
            if let Some(mut request) = request_create() {
                request.set_url(Some(&CefString::from(url.as_str())));
                request.set_method(Some(&CefString::from("GET")));
                let token = base64(format!("{username}:{password}").as_bytes());
                request.set_header_by_name(
                    Some(&CefString::from("Authorization")),
                    Some(&CefString::from(format!("Basic {token}").as_str())),
                    1,
                );
                frame.load_request(Some(&mut request));
            }
        }
        with(|s| {
            s.auth_cache.insert(
                format!("{origin}|HTTP authentication"),
                (username.into(), password.into()),
            );
        });
        return;
    }
    let cb = with(|s| s.auth_callbacks.remove(&id));
    let Some((cb, key)) = cb else { return };
    if username.is_empty() && password.is_empty() {
        cb.cancel();
        return;
    }
    with(|s| {
        s.auth_cache
            .insert(key, (username.to_string(), password.to_string()));
    });
    cb.cont(
        Some(&CefString::from(username)),
        Some(&CefString::from(password)),
    );
}

pub fn permission_result(id: u64, accept: bool) {
    let prompt = with(|s| s.permission_callbacks.remove(&id));
    if let Some(cb) = prompt {
        cb.cont(if accept {
            PermissionRequestResult::ACCEPT
        } else {
            PermissionRequestResult::DENY
        });
    }
    let media = with(|s| s.media_callbacks.remove(&id));
    if let Some((cb, permissions)) = media {
        cb.cont(if accept { permissions } else { 0 });
    }
}

pub fn cancel_download(id: u32) {
    let cb = with(|s| s.download_callbacks.remove(&id));
    if let Some(cb) = cb {
        cb.cancel();
    }
}

pub fn drag_enter(x: i32, y: i32, modifiers: u32, paths: &[String]) {
    let Some(host) = host(Which::Main) else {
        return;
    };
    let Some(mut data) = drag_data_create() else {
        return;
    };
    for path in paths {
        data.add_file(Some(&CefString::from(path.as_str())), None);
    }
    let event = MouseEvent { x, y, modifiers };
    host.drag_target_drag_enter(
        Some(&mut data),
        Some(&event),
        DragOperationsMask::from(sys::cef_drag_operations_mask_t(1)),
    );
}

pub fn drag_over(x: i32, y: i32, modifiers: u32) {
    if let Some(host) = host(Which::Main) {
        let event = MouseEvent { x, y, modifiers };
        host.drag_target_drag_over(
            Some(&event),
            DragOperationsMask::from(sys::cef_drag_operations_mask_t(1)),
        );
    }
}

pub fn drag_leave() {
    if let Some(host) = host(Which::Main) {
        host.drag_target_drag_leave();
    }
}

pub fn drop_at(x: i32, y: i32, modifiers: u32) {
    if let Some(host) = host(Which::Main) {
        let event = MouseEvent { x, y, modifiers };
        host.drag_target_drop(Some(&event));
    }
}

pub fn save_pdf(path: &str) {
    if let Some(host) = host(Which::Main) {
        let settings = PdfPrintSettings::default();
        let mut callback = host::PDFCB::new();
        host.print_to_pdf(
            Some(&CefString::from(path)),
            Some(&settings),
            Some(&mut callback),
        );
    }
}

pub fn print_page() {
    if let Some(host) = host(Which::Main) {
        host.print();
    }
}

pub fn download(url: &str) {
    if let Some(host) = host(Which::Main) {
        host.start_download(Some(&CefString::from(url)));
    }
}

pub fn file_events() -> Vec<tft_browser::ipc::Event> {
    with(|s| std::mem::take(&mut s.file_events))
}

pub fn file_dialog_result(id: u64, paths: Vec<String>) {
    let callback = with(|s| {
        let index = s
            .file_callbacks
            .iter()
            .position(|(cb_id, _)| *cb_id == id)?;
        Some(s.file_callbacks.remove(index).1)
    });
    let Some(callback) = callback else { return };
    if paths.is_empty() {
        callback.cancel();
        return;
    }
    let mut list = CefStringList::new();
    for path in paths {
        list.append(&path);
    }
    callback.cont(Some(&mut list));
}

pub fn focus(focused: bool) {
    if let Some(host) = host(Which::Main) {
        host.set_focus(focused as _);
    }
}

pub fn frame_ready() -> bool {
    host::active_browser()
        .and_then(|browser| browser.main_frame())
        .is_some()
}

pub fn state() -> RuntimeState {
    with(|s| {
        let cursor = match s.cursor {
            1 => Some(CursorIcon::Hand),
            2 => Some(CursorIcon::Text),
            3 => Some(CursorIcon::Crosshair),
            _ => None,
        };
        RuntimeState {
            url: s.address.clone(),
            title: s.title.clone(),
            loading: s.loading.0,
            can_go_back: s.loading.1,
            can_go_forward: s.loading.2,
            error: s.load_errors.last().cloned(),
            cursor,
            popup_visible: s.popup.is_some(),
            popup_size: s.size[1],
            context_menu: s
                .ctx
                .as_ref()
                .map(|(x, y, link, image)| (*x, *y, link.clone(), image.clone())),
            widget_visible: s.widget_visible,
            widget_bounds: s.widget,
            progress: s.progress,
            revision: s.surf[0].generation
                + s.surf[1].generation
                + s.surf[2].generation
                + s.ui_gen
                + s.load_events
                + s.widget_visible as u64,
        }
    })
}

pub fn navigate(url: &str) {
    if host::handle_external(url) {
        return;
    }
    let browser = host::active_browser();
    if let Some(browser) = browser {
        let frame = browser.main_frame();
        if let Some(frame) = frame {
            frame.load_url(Some(&CefString::from(url)));
        }
    }
}

fn host(which: Which) -> Option<BrowserHost> {
    match which {
        Which::Main => host::active_browser(),
        Which::Popup => with(|s| s.popup.clone()),
        Which::Tab => None,
    }
    .and_then(|browser| browser.host())
}

#[allow(
    clippy::too_many_arguments,
    reason = "mirrors the CEF mouse event's fields"
)]
pub fn mouse_button(
    target: BrowserTarget,
    x: i32,
    y: i32,
    modifiers: u32,
    mouse_up: bool,
    right: bool,
    middle: bool,
    click_count: usize,
) {
    let Some(host) = host(target.which()) else {
        return;
    };

    if right {
        with(|s| s.right_clicks += 1);
    }

    let event = MouseEvent { x, y, modifiers };

    if !mouse_up {
        host.set_focus(1);
    }

    host.send_mouse_click_event(
        Some(&event),
        if right {
            MouseButtonType::RIGHT
        } else if middle {
            MouseButtonType::MIDDLE
        } else {
            MouseButtonType::LEFT
        },
        mouse_up as _,
        click_count.max(1) as _,
    );
}

pub fn mouse_move(target: BrowserTarget, x: i32, y: i32, modifiers: u32) {
    let Some(host) = host(target.which()) else {
        return;
    };

    with(|s| {
        s.moves += 1;
        s.last_move = (x, y, modifiers);
    });

    host.send_mouse_move_event(Some(&MouseEvent { x, y, modifiers }), 0);
}

pub fn mouse_wheel(
    target: BrowserTarget,
    x: i32,
    y: i32,
    modifiers: u32,
    delta_x: i32,
    delta_y: i32,
) {
    if let Some(host) = host(target.which()) {
        host.send_mouse_wheel_event(Some(&MouseEvent { x, y, modifiers }), delta_x, delta_y);
    }
}

pub fn key_down(
    target: BrowserTarget,
    key: &str,
    platform: bool,
    shift: bool,
    control: bool,
    modifiers: u32,
    allow_text_input: bool,
) {
    let target = target.which();

    let Some(h) = host(target) else {
        return;
    };

    let browser = with(|s| {
        if target == Which::Popup {
            s.popup.clone()
        } else {
            s.main.clone()
        }
    });

    if platform {
        if let Some(frame) = browser.and_then(|b| b.focused_frame().or_else(|| b.main_frame())) {
            match key {
                "a" => {
                    frame.select_all();
                    // `CefFrame::SelectAll` can target the top document while
                    // an iframe (Google sign-in) owns the caret. DevTools'
                    // editing command follows the focused frame, iframe
                    // included.
                    let down = serde_json::json!({
                        "id": 9101,
                        "method": "Input.dispatchKeyEvent",
                        "params": {
                            "type": "rawKeyDown",
                            "modifiers": 4,
                            "key": "a",
                            "code": "KeyA",
                            "windowsVirtualKeyCode": 65,
                            "nativeVirtualKeyCode": 0,
                            "commands": ["selectAll"]
                        }
                    });
                    let up = serde_json::json!({
                        "id": 9102,
                        "method": "Input.dispatchKeyEvent",
                        "params": {
                            "type": "keyUp",
                            "modifiers": 4,
                            "key": "a",
                            "code": "KeyA",
                            "windowsVirtualKeyCode": 65,
                            "nativeVirtualKeyCode": 0
                        }
                    });
                    if let Ok(message) = serde_json::to_string(&down) {
                        h.send_dev_tools_message(Some(message.as_bytes()));
                    }
                    if let Ok(message) = serde_json::to_string(&up) {
                        h.send_dev_tools_message(Some(message.as_bytes()));
                    }
                }
                "c" => frame.copy(),
                "x" => frame.cut(),
                "v" => frame.paste(),
                "z" if shift => frame.redo(),
                "z" => frame.undo(),
                _ => {
                    if let Some(vk) = vkey(key) {
                        keys::send_key(&h, vk, modifiers);
                    }
                }
            }
        }

        return;
    }

    let special = matches!(
        key,
        "backspace"
            | "tab"
            | "enter"
            | "escape"
            | "space"
            | "pageup"
            | "pagedown"
            | "end"
            | "home"
            | "left"
            | "up"
            | "right"
            | "down"
            | "delete"
    );

    if special {
        if let Some(vk) = vkey(key) {
            keys::send_key(&h, vk, modifiers);
        }
    } else if allow_text_input && key.chars().count() == 1 && !control {
        let c = key.chars().next().unwrap();

        let vk = if c.is_ascii_alphabetic() {
            Some(c.to_ascii_uppercase() as i32)
        } else if c.is_ascii_digit() {
            Some(c as i32)
        } else {
            None
        };

        if let Some(vk) = vk {
            keys::send_text_key_events(&h, vk, modifiers, c as u16);
        }
    }
}

pub fn ime_finish() {
    if let Some(host) = host(Which::Main) {
        host.ime_finish_composing_text(0);
    }
}

pub fn ime_commit(target: BrowserTarget, text: &str) {
    let target = target.which();

    if let Some(host) = host(target) {
        let invalid = Range {
            from: u32::MAX,
            to: u32::MAX,
        };

        host.ime_commit_text(Some(&CefString::from(text)), Some(&invalid), 0);
    }
}

pub fn ime_set_composition(target: BrowserTarget, text: &str, selection: Option<(usize, usize)>) {
    let target = target.which();

    if let Some(host) = host(target) {
        let n = text.encode_utf16().count();

        let underline = CompositionUnderline {
            size: size_of::<sys::cef_composition_underline_t>(),
            range: Range {
                from: 0,
                to: n as u32,
            },
            color: 0,
            background_color: 0,
            thick: 0,
            style: CompositionUnderlineStyle::default(),
        };

        let invalid = Range {
            from: u32::MAX,
            to: u32::MAX,
        };

        let selection = selection
            .map(|(start, end)| Range {
                from: start as u32,
                to: end as u32,
            })
            .unwrap_or(Range {
                from: n as u32,
                to: n as u32,
            });

        host.ime_set_composition(
            Some(&CefString::from(text)),
            Some(&[underline]),
            Some(&invalid),
            Some(&selection),
        );
    }
}

pub fn execute(command: BrowserCommand) {
    let browser = with(|s| s.main.clone());

    let Some(browser) = browser else {
        return;
    };

    match command {
        BrowserCommand::Reload => browser.reload(),

        BrowserCommand::Copy => {
            if let Some(frame) = browser.focused_frame().or_else(|| browser.main_frame()) {
                frame.copy();
            }
        }

        BrowserCommand::Paste => {
            if let Some(frame) = browser.focused_frame().or_else(|| browser.main_frame()) {
                frame.paste();
            }
        }

        BrowserCommand::SelectAll => {
            if let Some(frame) = browser.focused_frame().or_else(|| browser.main_frame()) {
                frame.select_all();
            }
        }
    }
}

pub fn record_context_command(label: &str) {
    with(|s| s.log.push(format!("ctx_item {label}")));
}

/// Applies the app's resolved light/dark appearance to `prefers-color-scheme`
/// and Chromium's own controls. `Theme` resolves `system` before it gets here.
pub fn set_color_scheme(dark: bool) {
    if let Some(context) = request_context_get_global_context() {
        context.set_chrome_color_scheme(
            if dark {
                ColorVariant::DARK
            } else {
                ColorVariant::LIGHT
            },
            0,
        );
    }
    with(|s| s.theme_dark = Some(dark));
    // SetChromeColorScheme only themes Chromium's own controls. Web pages
    // follow prefers-color-scheme through the DevTools emulation override,
    // which applies immediately without a reload.
    let hosts: Vec<BrowserHost> = with(|s| {
        s.main
            .iter()
            .chain(s.popup.iter())
            .chain(s.tabs.iter())
            .filter_map(|browser| browser.host())
            .collect()
    });
    for host in hosts {
        apply_theme_to_host(&host, dark);
    }
}

pub fn apply_theme_to_host(host: &BrowserHost, dark: bool) {
    let value = if dark { "dark" } else { "light" };
    let message = format!(
        r#"{{"id":9001,"method":"Emulation.setEmulatedMedia","params":{{"features":[{{"name":"prefers-color-scheme","value":"{value}"}}]}}}}"#
    );
    host.send_dev_tools_message(Some(message.as_bytes()));
}

pub fn resize_main(width: f32, height: f32, scale: f32) {
    with(|s| {
        s.size[0] = (width, height);
        s.scale = scale;
    });
    if let Some(host) = host(Which::Main) {
        host.was_resized();
        host.invalidate(PaintElementType::default());
    }
}

pub fn surface_snapshot(target: SurfaceTarget, known_gen: Option<u64>) -> Option<SurfaceSnapshot> {
    with(|s| {
        let surface = s.surf.get(target.index())?;

        if surface.generation == 0 {
            return Some(SurfaceSnapshot {
                generation: 0,
                width: 0,
                height: 0,
                data: None,
            });
        }

        let data = if known_gen == Some(surface.generation) {
            None
        } else {
            Some(surface.data.clone())
        };

        Some(SurfaceSnapshot {
            generation: surface.generation,
            width: surface.w,
            height: surface.h,
            data,
        })
    })
}

pub fn record_foreign_ime() {
    with(|s| s.foreign_ime += 1);
}

pub fn dismiss_context_menu() {
    with(|s| {
        if s.ctx.take().is_some() {
            s.ui_gen += 1;
        }
    });
}
