#![allow(dead_code)]
#![allow(
    unsafe_code,
    reason = "CEF hands the host raw pointers and shared memory"
)]
//! The CEF browser host: a separate process so Chromium never has to share
//! GPUI's NSApplication. It renders off-screen, publishes frames through a
//! shared-memory file, and takes commands over a Unix socket.

#[cfg(target_os = "macos")]
mod adapter;
#[cfg(target_os = "macos")]
mod frame;
#[cfg(target_os = "macos")]
mod host;
#[cfg(target_os = "macos")]
mod keys;
#[cfg(target_os = "macos")]
mod types;

/// Chromium initializes an NSApplication inside the host. Without this the
/// host is a regular, window-less app under `TFT.app`'s bundle id, so the
/// Dock shows a second "TFT" that macOS reports as not responding. An
/// accessory app keeps the message pump but has no Dock tile or app switcher
/// entry, matching CEF's helper apps (`LSUIElement`).
#[cfg(target_os = "macos")]
fn become_accessory_app() {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;

    const NS_APPLICATION_ACTIVATION_POLICY_ACCESSORY: isize = 1;
    unsafe {
        let class = objc2::class!(NSApplication);
        let app: *mut AnyObject = msg_send![class, sharedApplication];
        if !app.is_null() {
            let _: bool =
                msg_send![app, setActivationPolicy: NS_APPLICATION_ACTIVATION_POLICY_ACCESSORY];
        }
    }
}

#[cfg(target_os = "macos")]
fn main() {
    use std::io::Read;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::time::Duration;

    use cef::{args::Args, library_loader::LibraryLoader};
    use tft_browser::ipc::{Command, Event, ImeKind, MouseKind, State, Target, PROTOCOL_VERSION};

    let socket_path = std::env::var("TFT_CEF_SOCKET")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("tft-cef-default.sock"));
    let frame_path = std::env::var("TFT_CEF_FRAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("tft-cef-default.frame"));
    let popup_frame_path = std::env::var("TFT_CEF_POPUP_FRAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| frame_path.with_extension("popup"));
    let widget_frame_path = std::env::var("TFT_CEF_WIDGET_FRAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| frame_path.with_extension("widget"));
    let initial_url = std::env::var("TFT_CEF_URL").unwrap_or_else(|_| "about:blank".to_string());

    // The same binary is copied into the CEF helper apps under
    // `Contents/Frameworks`; those launch with `--type=…` and find the
    // framework three directories up.
    let as_helper = std::env::args().any(|arg| arg.starts_with("--type="));
    let loader = LibraryLoader::new(
        &std::env::current_exe().expect("host executable"),
        as_helper,
    );
    if !loader.load() {
        eprintln!("cef-host: CEF framework missing");
        std::process::exit(1);
    }
    adapter::verify_api_version();
    let args = Args::new();
    let mut app = host::make_app();
    let (is_browser, code) = adapter::run_subprocess(&args, &mut app);
    if !is_browser {
        std::process::exit(code.max(0));
    }
    if !adapter::initialize(&args, &mut app) {
        eprintln!("cef-host: CEF initialization failed");
        std::process::exit(1);
    }
    become_accessory_app();
    for _ in 0..500 {
        adapter::message_loop_work();
        if adapter::is_ready() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if !adapter::ensure_browser(&initial_url) {
        eprintln!("cef-host: could not create the browser");
        std::process::exit(1);
    }

    let listener = match UnixListener::bind(&socket_path) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("cef-host: socket {}: {error}", socket_path.display());
            std::process::exit(1);
        }
    };
    let _ = listener.set_nonblocking(true);

    let mut frames = frame::FrameWriter::new(frame_path.clone());
    let mut popup_frames = frame::FrameWriter::new(popup_frame_path.clone());
    let mut widget_frames = frame::FrameWriter::new(widget_frame_path.clone());
    let mut client: Option<UnixStream> = None;
    let mut last_popup_generation = 0u64;
    let mut last_widget_generation = 0u64;
    let mut pending = Vec::new();
    let mut last_state = State::default();
    let mut last_generation = 0u64;
    let mut hello = false;

    loop {
        adapter::message_loop_work();

        if client.is_none() {
            if let Ok((stream, _)) = listener.accept() {
                let _ = stream.set_nonblocking(true);
                client = Some(stream);
            }
        }

        let mut disconnected = false;
        if let Some(stream) = client.as_mut() {
            let mut buf = [0u8; 16 * 1024];
            loop {
                match stream.read(&mut buf) {
                    Ok(0) => {
                        disconnected = true;
                        break;
                    }
                    Ok(n) => pending.extend_from_slice(&buf[..n]),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            while let Some(index) = pending.iter().position(|byte| *byte == b'\n') {
                let line = pending.drain(..=index).collect::<Vec<_>>();
                let line = String::from_utf8_lossy(&line[..line.len().saturating_sub(1)]);
                let Ok(command) = serde_json::from_str::<Command>(&line) else {
                    continue;
                };
                match command {
                    Command::Hello => hello = true,
                    Command::Navigate { url } => adapter::navigate(&url),
                    Command::Back => adapter::go_back(),
                    Command::Forward => adapter::go_forward(),
                    Command::Reload => adapter::reload(),
                    Command::Stop => adapter::stop_loading(),
                    Command::Find {
                        query,
                        forward,
                        match_case,
                        find_next,
                    } => adapter::find(&query, forward, match_case, find_next),
                    Command::StopFind => adapter::stop_find(),
                    Command::Zoom { level } => adapter::zoom(level),
                    Command::Edit { kind } => adapter::edit(kind),
                    Command::DismissContextMenu => adapter::dismiss_context_menu(),
                    Command::NewTab { id, url } => adapter::new_tab(id, &url),
                    Command::SelectTab { id } => adapter::select_tab(id),
                    Command::CloseTab { id } => adapter::close_tab(id),
                    Command::HideAll => adapter::hide_all(),
                    Command::Print => adapter::print_page(),
                    Command::SavePdf { path } => adapter::save_pdf(&path),
                    Command::DragEnter {
                        x,
                        y,
                        paths,
                        modifiers,
                    } => adapter::drag_enter(x, y, modifiers, &paths),
                    Command::DragOver { x, y, modifiers } => adapter::drag_over(x, y, modifiers),
                    Command::DragLeave => adapter::drag_leave(),
                    Command::Drop { x, y, modifiers } => adapter::drop_at(x, y, modifiers),
                    Command::CancelDownload { id } => adapter::cancel_download(id),
                    Command::JsDialogResult { id, accept, prompt } => {
                        adapter::js_dialog_result(id, accept, &prompt)
                    }
                    Command::AuthResult {
                        id,
                        username,
                        password,
                    } => adapter::auth_result(id, &username, &password),
                    Command::PermissionResult { id, accept } => {
                        adapter::permission_result(id, accept)
                    }
                    Command::Download { url } => adapter::download(&url),
                    Command::FileDialogResult { id, paths } => {
                        adapter::file_dialog_result(id, paths)
                    }
                    Command::Resize {
                        width,
                        height,
                        scale,
                    } => adapter::resize_main(width, height, scale),
                    Command::Theme { dark } => adapter::set_color_scheme(dark),
                    Command::Mouse {
                        kind,
                        x,
                        y,
                        modifiers,
                        click_count,
                        target,
                    } => {
                        let target = match target {
                            Target::Main => types::BrowserTarget::Main,
                            Target::Popup => types::BrowserTarget::Popup,
                        };
                        match kind {
                            MouseKind::Move => adapter::mouse_move(target, x, y, modifiers),
                            kind => adapter::mouse_button(
                                target,
                                x,
                                y,
                                modifiers,
                                matches!(
                                    kind,
                                    MouseKind::Up | MouseKind::RightUp | MouseKind::MiddleUp
                                ),
                                matches!(kind, MouseKind::RightDown | MouseKind::RightUp),
                                matches!(kind, MouseKind::MiddleDown | MouseKind::MiddleUp),
                                click_count as usize,
                            ),
                        }
                    }
                    Command::Wheel {
                        x,
                        y,
                        dx,
                        dy,
                        modifiers,
                        target,
                    } => adapter::mouse_wheel(
                        match target {
                            Target::Main => types::BrowserTarget::Main,
                            Target::Popup => types::BrowserTarget::Popup,
                        },
                        x,
                        y,
                        modifiers,
                        dx,
                        dy,
                    ),
                    Command::Key {
                        key,
                        platform,
                        shift,
                        control,
                        modifiers,
                        allow_text,
                        target,
                    } => adapter::key_down(
                        match target {
                            Target::Main => types::BrowserTarget::Main,
                            Target::Popup => types::BrowserTarget::Popup,
                        },
                        &key,
                        platform,
                        shift,
                        control,
                        modifiers,
                        allow_text,
                    ),
                    Command::Ime {
                        kind,
                        text,
                        selection,
                        target,
                    } => {
                        let target = match target {
                            Target::Main => types::BrowserTarget::Main,
                            Target::Popup => types::BrowserTarget::Popup,
                        };
                        match kind {
                            ImeKind::Commit => adapter::ime_commit(target, &text),
                            ImeKind::Composition => {
                                adapter::ime_set_composition(target, &text, selection)
                            }
                            ImeKind::Finish => adapter::ime_finish(),
                        }
                    }
                    Command::Focus { focused } => adapter::focus(focused),
                    Command::Shutdown => {
                        adapter::flush_cookies();
                        adapter::shutdown_runtime();
                        let _ = std::fs::remove_file(&socket_path);
                        return;
                    }
                }
            }

            if hello {
                let event = Event::Ready {
                    frame_path: frame_path.to_string_lossy().into_owned(),
                    version: PROTOCOL_VERSION,
                };
                let _ = send(stream, &event);
                hello = false;
            }

            for event in adapter::file_events() {
                let _ = send(stream, &event);
            }
            let runtime = adapter::state();
            let (find_count, find_active) = adapter::find_result();
            let (active_tab, tabs) = adapter::tab_list();
            let state = State {
                url: runtime.url,
                title: runtime.title,
                loading: runtime.loading,
                can_go_back: runtime.can_go_back,
                can_go_forward: runtime.can_go_forward,
                error: runtime.error,
                cursor: runtime.cursor.and_then(|cursor| match cursor {
                    types::CursorIcon::Hand => Some(tft_browser::ipc::CursorKind::Hand),
                    types::CursorIcon::Text => Some(tft_browser::ipc::CursorKind::Text),
                    types::CursorIcon::Crosshair => Some(tft_browser::ipc::CursorKind::Crosshair),
                    types::CursorIcon::Arrow => None,
                }),
                find_count,
                find_active,
                context_menu: runtime.context_menu.map(|(x, y, link_url, image_url)| {
                    tft_browser::ipc::ContextMenu {
                        x,
                        y,
                        link_url,
                        image_url,
                    }
                }),
                active_tab,
                tabs: tabs
                    .into_iter()
                    .map(
                        |(id, url, title, paints, hidden)| tft_browser::ipc::TabInfo {
                            id,
                            url,
                            title,
                            paints,
                            hidden,
                        },
                    )
                    .collect(),
                popup_visible: runtime.popup_visible,
                popup_width: runtime.popup_size.0,
                popup_height: runtime.popup_size.1,
                widget_visible: runtime.widget_visible,
                widget_bounds: runtime.widget_bounds,
                debug_port: host::with(|s| s.debug_port),
                progress: runtime.progress,
            };
            if state != last_state {
                last_state = state.clone();
                let _ = send(stream, &Event::State { state });
            }

            if let Some(snapshot) =
                adapter::surface_snapshot(types::SurfaceTarget::Main, Some(last_generation))
            {
                if let Some(data) = snapshot.data {
                    if frames.write(snapshot.width, snapshot.height, snapshot.generation, &data) {
                        last_generation = snapshot.generation;
                        let _ = send(
                            stream,
                            &Event::Frame {
                                seq: snapshot.generation,
                                width: snapshot.width,
                                height: snapshot.height,
                            },
                        );
                    }
                }
            }

            for (writer, target, last) in [
                (
                    &mut popup_frames,
                    types::SurfaceTarget::Popup,
                    &mut last_popup_generation,
                ),
                (
                    &mut widget_frames,
                    types::SurfaceTarget::Widget,
                    &mut last_widget_generation,
                ),
            ] {
                if let Some(snapshot) = adapter::surface_snapshot(target, Some(*last)) {
                    if let Some(data) = snapshot.data {
                        if writer.write(snapshot.width, snapshot.height, snapshot.generation, &data)
                        {
                            *last = snapshot.generation;
                        }
                    }
                }
            }
        }
        if disconnected {
            // The app is gone (SIGTERM, crash, or a missing Shutdown). Nobody
            // can attach to this host again, so do not leave Chromium behind.
            adapter::flush_cookies();
            adapter::shutdown_runtime();
            let _ = std::fs::remove_file(&socket_path);
            return;
        }

        std::thread::sleep(Duration::from_millis(4));
    }
}

#[cfg(target_os = "macos")]
fn send(stream: &mut std::os::unix::net::UnixStream, event: &tft_browser::ipc::Event) -> bool {
    use std::io::Write;
    let Ok(mut line) = serde_json::to_string(event) else {
        return false;
    };
    line.push('\n');
    stream.write_all(line.as_bytes()).is_ok()
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("cef-host is only implemented on macOS");
    std::process::exit(1);
}
