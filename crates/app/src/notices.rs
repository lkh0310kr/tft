//! Transient workspace messages and the stable status text beside them.
//!
//! A host decides where a notice draws (Desktop can have several windows;
//! Web has one) and owns the timer that expires it. The ordering, renewal
//! and window routing are shared.

use gpui::SharedString;
use std::time::Duration;

/// How long a notice stays on screen; the observed duration is approximate.
pub const NOTICE_LIFETIME: Duration = Duration::from_secs(5);

/// A transient message and the window in which it should appear.
pub struct Notice {
    pub id: u64,
    pub text: SharedString,
    /// The window it shows in (`None` for the vault window), active when it appeared.
    pub window: Option<u64>,
}

impl Notice {
    /// The window it draws in: its own while open, else the vault window.
    fn home(&self, open: &impl Fn(u64) -> bool) -> Option<u64> {
        self.window.filter(|id| open(*id))
    }
}

/// Transient messages, oldest first. Command outcomes expire independently of status text.
#[derive(Default)]
pub struct Notices {
    live: Vec<Notice>,
    last_id: u64,
}

/// Stable status and expiring notices share the workspace's user-feedback surface.
pub struct FeedbackState {
    status: SharedString,
    pub notices: Notices,
}

impl FeedbackState {
    pub fn new(status: impl Into<SharedString>) -> Self {
        Self {
            status: status.into(),
            notices: Notices::default(),
        }
    }

    pub fn status_text(&self) -> String {
        self.notices
            .latest()
            .map_or_else(|| self.status.to_string(), ToString::to_string)
    }

    pub fn set_status(&mut self, status: impl Into<SharedString>) {
        self.status = status.into();
    }

    pub fn clear_status_text(&mut self) {
        self.status = SharedString::default();
    }

    pub fn clear(&mut self) {
        self.notices.clear();
        self.status = "".into();
    }
}

impl Notices {
    /// Shows `text` in `window` (`None` for the vault) and returns its id.
    /// A repeated message is renewed rather than stacked.
    pub fn push(&mut self, text: SharedString, window: Option<u64>) -> u64 {
        self.live.retain(|notice| notice.text != text);
        self.last_id += 1;
        self.live.push(Notice {
            id: self.last_id,
            text,
            window,
        });
        self.last_id
    }

    /// Notices rendered by `here`, oldest first.
    pub fn in_window<'a>(
        &'a self,
        here: Option<u64>,
        open: &'a impl Fn(u64) -> bool,
    ) -> impl Iterator<Item = &'a Notice> + 'a {
        self.live
            .iter()
            .filter(move |notice| notice.home(open) == here)
    }

    /// The window each message draws in, in the order of `texts`.
    pub fn windows(&self, open: &impl Fn(u64) -> bool) -> Vec<Option<u64>> {
        self.live.iter().map(|notice| notice.home(open)).collect()
    }

    /// Drops the message with this id, if it is still on screen.
    pub fn expire(&mut self, id: u64) {
        self.live.retain(|notice| notice.id != id);
    }

    pub fn clear(&mut self) {
        self.live.clear();
    }

    /// The newest message.
    pub fn latest(&self) -> Option<&SharedString> {
        self.live.last().map(|notice| &notice.text)
    }

    pub fn texts(&self) -> Vec<String> {
        self.live
            .iter()
            .map(|notice| notice.text.to_string())
            .collect()
    }
}

/// Expires a notice after [`NOTICE_LIFETIME`] and repaints. Both hosts run
/// the same timer; only the notice stack they expire differs.
pub fn schedule_expiry<T: 'static>(
    cx: &mut gpui::Context<T>,
    expire: impl Fn(&mut T, &mut gpui::Context<T>) + 'static,
) {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(NOTICE_LIFETIME).await;
        this.update(cx, |this, cx| {
            expire(this, cx);
            cx.notify();
        })
        .ok();
    })
    .detach();
}
