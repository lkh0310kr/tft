//! Spawns and talks to the separate CEF host process.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tft_browser::ipc::{Command as HostCommand, Event, State};

static SESSIONS: AtomicU64 = AtomicU64::new(0);

pub struct BrowserClient {
    stream: Arc<Mutex<UnixStream>>,
    state: Arc<Mutex<State>>,
    frame_path: Arc<Mutex<PathBuf>>,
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
        let _ = std::fs::remove_file(&socket_path);
        let _ = std::fs::remove_file(&frame_hint);

        let mut child = Command::new(&host)
            .env("TFT_CEF_SOCKET", &socket_path)
            .env("TFT_CEF_FRAME", &frame_hint)
            .env("TFT_CEF_URL", initial_url)
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|error| format!("could not start {}: {error}", host.display()))?;

        let deadline = Instant::now() + Duration::from_secs(8);
        let stream = loop {
            match UnixStream::connect(&socket_path) {
                Ok(stream) => break stream,
                Err(error) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        return Err(format!(
                            "CEF host did not answer on {}: {error}",
                            socket_path.display()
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
        let reader_state = state.clone();
        let reader_frame = frame_path.clone();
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
                        }
                    }
                }
            }
        });

        Ok(Self {
            stream: Arc::new(Mutex::new(writer)),
            state,
            frame_path,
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

fn host_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let dir = exe
        .parent()
        .ok_or_else(|| "the executable has no parent directory".to_string())?;
    let sibling = dir.join("tft-cef-host");
    if sibling.is_file() {
        return Ok(sibling);
    }
    // The host lives flat in the same Contents/MacOS as TFT, so its helper
    // apps and CEF framework resolve from the same bundle. A bundle with a
    // missing host is a packaging error, not a reason to fall back to an
    // installed app.
    Err(format!("tft-cef-host is missing next to {}", exe.display()))
}
