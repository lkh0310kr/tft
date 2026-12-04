//! Spawns and talks to the separate CEF host process.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tft_browser::ipc::{Command as HostCommand, Event, State};

static SESSIONS: AtomicU64 = AtomicU64::new(0);

/// id, title, multiple, save, suggested path.
type FileRequest = (u64, String, bool, bool, String);
/// id, name, path, received, total, complete, canceled.
type DownloadUpdate = (u32, String, String, i64, i64, bool, bool);

pub struct BrowserClient {
    stream: Arc<Mutex<UnixStream>>,
    state: Arc<Mutex<State>>,
    frame_path: Arc<Mutex<PathBuf>>,
    file_requests: Arc<Mutex<Vec<FileRequest>>>,
    open_tabs: Arc<Mutex<Vec<(String, bool)>>>,
    external_urls: Arc<Mutex<Vec<String>>>,
    downloads: Arc<Mutex<Vec<DownloadUpdate>>>,
    ui_events: Arc<Mutex<Vec<Event>>>,
    child: Mutex<Child>,
    socket_path: PathBuf,
    frame_hint: PathBuf,
}

impl BrowserClient {
    /// Starts the host next to this executable, connects, and waits for CEF
    /// to answer. The host owns Chromium; GPUI never initializes it.
    pub fn spawn(initial_url: &str) -> Result<Self, String> {
        let host = host_path()?;
        let id = SESSIONS.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!("tft-cef-{}-{id}", std::process::id()));
        let socket_path = base.with_extension("sock");
        let frame_hint = base.with_extension("frame");
        let popup_frame = base.with_extension("popup");
        let widget_frame = base.with_extension("widget");
        let log_path = base.with_extension("log");
        let _ = std::fs::remove_file(&socket_path);
        let _ = std::fs::remove_file(&frame_hint);
        let _ = std::fs::remove_file(&log_path);

        let mut child = Command::new(&host)
            .env("TFT_CEF_SOCKET", &socket_path)
            .env("TFT_CEF_FRAME", &frame_hint)
            .env("TFT_CEF_POPUP_FRAME", &popup_frame)
            .env("TFT_CEF_WIDGET_FRAME", &widget_frame)
            .env("TFT_CEF_URL", initial_url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(host_stderr(&log_path))
            .spawn()
            .map_err(|error| format!("could not start {}: {error}", host.display()))?;

        let deadline = Instant::now() + Duration::from_secs(8);
        let stream = loop {
            match UnixStream::connect(&socket_path) {
                Ok(stream) => break stream,
                Err(error) => {
                    let exited = child.try_wait().ok().flatten();
                    if exited.is_some() || Instant::now() >= deadline {
                        let _ = child.kill();
                        let reason = match exited {
                            Some(status) => format!("CEF host exited ({status})"),
                            None => "CEF host did not answer".to_string(),
                        };
                        return Err(format!(
                            "{reason}: {}: {error}{}",
                            socket_path.display(),
                            log_tail(&log_path)
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        let _ = stream.set_nonblocking(false);
        let writer = stream
            .try_clone()
            .map_err(|error| format!("CEF host socket: {error}"))?;
        let _ = write_command(&writer, &HostCommand::Hello);

        let state = Arc::new(Mutex::new(State::default()));
        let frame_path = Arc::new(Mutex::new(frame_hint.clone()));
        let file_requests = Arc::new(Mutex::new(Vec::new()));
        let open_tabs = Arc::new(Mutex::new(Vec::new()));
        let external_urls = Arc::new(Mutex::new(Vec::new()));
        let downloads = Arc::new(Mutex::new(Vec::new()));
        let ui_events = Arc::new(Mutex::new(Vec::new()));
        let reader_state = state.clone();
        let reader_frame = frame_path.clone();
        let reader_files = file_requests.clone();
        let reader_tabs = open_tabs.clone();
        let reader_external = external_urls.clone();
        let reader_downloads = downloads.clone();
        let reader_ui = ui_events.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let Ok(event) = serde_json::from_str::<Event>(line.trim()) else {
                            continue;
                        };
                        match event {
                            Event::Ready { frame_path, .. } => {
                                if let Ok(mut path) = reader_frame.lock() {
                                    *path = PathBuf::from(frame_path);
                                }
                            }
                            Event::State { state } => {
                                if let Ok(mut current) = reader_state.lock() {
                                    *current = state;
                                }
                            }
                            Event::Error { message } => {
                                if let Ok(mut current) = reader_state.lock() {
                                    current.error = Some(message);
                                }
                            }
                            Event::Frame { .. } => {}
                            Event::FileDialog {
                                id,
                                title,
                                multiple,
                                save,
                                suggested,
                            } => {
                                if let Ok(mut requests) = reader_files.lock() {
                                    requests.push((id, title, multiple, save, suggested));
                                }
                            }
                            Event::OpenTab { url, foreground } => {
                                if let Ok(mut tabs) = reader_tabs.lock() {
                                    tabs.push((url, foreground));
                                }
                            }
                            Event::OpenExternal { url } => {
                                if let Ok(mut urls) = reader_external.lock() {
                                    urls.push(url);
                                }
                            }
                            Event::JsDialog { .. }
                            | Event::AuthRequest { .. }
                            | Event::PermissionRequest { .. }
                            | Event::PdfSaved { .. } => {
                                if let Ok(mut events) = reader_ui.lock() {
                                    use std::io::Write as _;
                                    if let Ok(mut file) = std::fs::OpenOptions::new()
                                        .create(true)
                                        .append(true)
                                        .open("/tmp/tft-ui-push.log")
                                    {
                                        let _ = writeln!(file, "push");
                                    }
                                    events.push(event);
                                }
                            }
                            Event::Download {
                                id,
                                name,
                                path,
                                received,
                                total,
                                complete,
                                canceled,
                            } => {
                                if let Ok(mut items) = reader_downloads.lock() {
                                    items.push((
                                        id, name, path, received, total, complete, canceled,
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        });

        Ok(Self {
            stream: Arc::new(Mutex::new(writer)),
            state,
            frame_path,
            file_requests,
            open_tabs,
            external_urls,
            downloads,
            ui_events,
            child: Mutex::new(child),
            socket_path,
            frame_hint,
        })
    }

    pub fn send(&self, command: HostCommand) {
        if let Ok(stream) = self.stream.lock() {
            let _ = write_command(&stream, &command);
        }
    }

    pub fn state(&self) -> State {
        self.state
            .lock()
            .map(|state| state.clone())
            .unwrap_or_default()
    }

    pub fn frame_path(&self) -> PathBuf {
        self.frame_path
            .lock()
            .map(|path| path.clone())
            .unwrap_or_else(|_| self.frame_hint.clone())
    }

    pub fn take_file_requests(&self) -> Vec<FileRequest> {
        self.file_requests
            .lock()
            .map(|mut requests| std::mem::take(&mut *requests))
            .unwrap_or_default()
    }

    pub fn take_open_tabs(&self) -> Vec<(String, bool)> {
        self.open_tabs
            .lock()
            .map(|mut requests| std::mem::take(&mut *requests))
            .unwrap_or_default()
    }

    pub fn take_ui_events(&self) -> Vec<Event> {
        self.ui_events
            .lock()
            .map(|mut events| {
                if !events.is_empty() {
                    use std::io::Write as _;
                    if let Ok(mut file) = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open("/tmp/tft-ui-take.log")
                    {
                        let _ = writeln!(file, "take {}", events.len());
                    }
                }
                std::mem::take(&mut *events)
            })
            .unwrap_or_default()
    }

    pub fn take_downloads(&self) -> Vec<DownloadUpdate> {
        self.downloads
            .lock()
            .map(|mut items| std::mem::take(&mut *items))
            .unwrap_or_default()
    }

    pub fn take_external_urls(&self) -> Vec<String> {
        self.external_urls
            .lock()
            .map(|mut requests| std::mem::take(&mut *requests))
            .unwrap_or_default()
    }

    pub fn popup_frame_path(&self) -> PathBuf {
        self.frame_hint.with_extension("popup")
    }

    pub fn widget_frame_path(&self) -> PathBuf {
        self.frame_hint.with_extension("widget")
    }
}

impl Drop for BrowserClient {
    fn drop(&mut self) {
        self.send(HostCommand::Shutdown);
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_file(&self.socket_path);
        let _ = std::fs::remove_file(&self.frame_hint);
        if let Ok(path) = self.frame_path.lock() {
            let _ = std::fs::remove_file(&*path);
        }
    }
}

fn write_command(mut stream: &UnixStream, command: &HostCommand) -> std::io::Result<()> {
    let mut line = serde_json::to_string(command).map_err(std::io::Error::other)?;
    line.push('\n');
    stream.write_all(line.as_bytes())
}

fn host_stderr(path: &Path) -> Stdio {
    match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        Ok(file) => Stdio::from(file),
        Err(_) => Stdio::inherit(),
    }
}

/// The last few host stderr lines, for the error the pane shows when the host
/// never binds its socket (usually a packaging or signing problem).
fn log_tail(path: &Path) -> String {
    let Ok(text) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let text = text.trim();
    if text.is_empty() {
        return format!("\n(host log {} is empty)", path.display());
    }
    let tail: Vec<&str> = text.lines().rev().take(6).collect();
    let tail = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
    format!("\nhost log {}:\n{tail}", path.display())
}

fn host_path() -> Result<PathBuf, String> {
    if let Ok(path) = std::env::var("TFT_CEF_HOST") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Ok(path);
        }
    }
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let dir = exe
        .parent()
        .ok_or_else(|| "the executable has no parent directory".to_string())?;
    let sibling = dir.join("tft-cef-host");
    // A packaged TFT has the framework next to `Contents/MacOS`. An
    // unbundled `cargo run` sibling has no framework, so use the host from
    // the last `tools/macos-install.sh` bundle when there is one.
    let framework = dir
        .parent()
        .map(|contents| contents.join("Frameworks/Chromium Embedded Framework.framework"));
    if sibling.is_file() && framework.is_some_and(|framework| framework.is_dir()) {
        return Ok(sibling);
    }
    if let Some(staged) = dir
        .parent()
        .map(|target| target.join("macos/TFT.app/Contents/MacOS/tft-cef-host"))
        .filter(|staged| staged.is_file())
    {
        return Ok(staged);
    }
    if sibling.is_file() {
        return Ok(sibling);
    }
    // The host lives flat in the same Contents/MacOS as TFT, so its helper
    // apps and CEF framework resolve from the same bundle. A bundle with a
    // missing host is a packaging error, not a reason to fall back to an
    // installed app.
    Err(format!("tft-cef-host is missing next to {}", exe.display()))
}
