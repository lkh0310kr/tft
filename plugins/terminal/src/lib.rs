//! The Terminal feature plugin: one pane, its shell session, and the commands
//! that open, toggle, close and rename terminal tabs.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    prelude::*, px, App, Context, Edges, Entity, EventEmitter, FocusHandle, Focusable, Hsla,
    IntoElement, Render, Subscription, Window,
};
use tft_app::theme::Theme;
use tft_plugin_api::{
    CommandContribution, CommandRun, PaneContribution, PaneEvent, PaneFactory, PaneFactoryContext,
    PaneHost, PaneInstance, PaneKind, PaneLeaf, PaneScope, PaneSpec, Plugin, PluginManifest,
    ShellHost,
};
use tft_terminal::{ColorPalette, TerminalConfig, TerminalLink, TerminalSession, TerminalTitle};

fn open_terminal(host: &mut dyn ShellHost) {
    host.open_pane(PaneKind::TERMINAL);
}

fn toggle_terminal(host: &mut dyn ShellHost) {
    host.toggle_pane(PaneKind::TERMINAL);
}

fn close_terminal(host: &mut dyn ShellHost) {
    host.close_pane(PaneKind::TERMINAL);
}

fn rename_terminal(host: &mut dyn ShellHost) {
    host.rename_pane(PaneKind::TERMINAL);
}

pub const PLUGIN: Plugin<PaneFactory> = Plugin {
    id: "terminal",
    manifest: PluginManifest {
        panes: &[PaneContribution {
            kind: PaneKind::TERMINAL,
            spec: PaneSpec::new(PaneScope::PerTab)
                .leaf(PaneLeaf::Empty)
                .missing("The terminal is not running"),
            factory: Some(create_pane),
        }],
        commands: &[
            CommandContribution {
                id: "terminal:open",
                run: CommandRun::Shell(open_terminal),
            },
            CommandContribution {
                id: "terminal:new",
                run: CommandRun::Shell(open_terminal),
            },
            CommandContribution {
                id: "terminal:toggle",
                run: CommandRun::Shell(toggle_terminal),
            },
            CommandContribution {
                id: "terminal:close",
                run: CommandRun::Shell(close_terminal),
            },
            CommandContribution {
                id: "terminal:rename",
                run: CommandRun::Shell(rename_terminal),
            },
        ],
        bind_keys: None,
    },
};

fn create_pane(cx: &mut App, context: &PaneFactoryContext) -> Option<Box<dyn PaneInstance>> {
    let cwd = context
        .vault_root
        .clone()
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default();
    let theme = cx.global::<Theme>().clone();
    let session = TerminalSession::spawn(&cwd, None, terminal_config(&theme), cx).ok()?;
    let pane = cx.new(|cx| TerminalPane::new(session, context.tab_id, cx));
    Some(Box::new(TerminalInstance::new(pane, cx)))
}

struct TerminalPane {
    session: TerminalSession,
    _subscriptions: Vec<Subscription>,
}

impl TerminalPane {
    fn new(session: TerminalSession, tab_id: Option<u64>, cx: &mut Context<Self>) -> Self {
        let view = session.view().clone();
        let title = cx.subscribe(&view, move |_, _, event: &TerminalTitle, cx| {
            if let Some(tab) = tab_id {
                cx.emit(PaneEvent::TabTitle {
                    tab,
                    title: event.0.clone(),
                });
            }
        });
        let link = cx.subscribe(&view, |_, _, event: &TerminalLink, cx| {
            cx.emit(PaneEvent::OpenLink {
                target: event.target.clone(),
                cwd: event.cwd.clone(),
            });
        });
        Self {
            session,
            _subscriptions: vec![title, link],
        }
    }
}

impl EventEmitter<PaneEvent> for TerminalPane {}

impl Focusable for TerminalPane {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.session.view().read(cx).focus_handle().clone()
    }
}

impl Render for TerminalPane {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.session.view().clone().into_any_element()
    }
}

struct TerminalInstance {
    pane: Entity<TerminalPane>,
    events: Rc<RefCell<Vec<PaneEvent>>>,
    _subscription: Subscription,
}

impl TerminalInstance {
    fn new(pane: Entity<TerminalPane>, cx: &mut App) -> Self {
        let events = Rc::new(RefCell::new(Vec::new()));
        let queued = events.clone();
        let subscription = cx.subscribe(&pane, move |_, event: &PaneEvent, _| {
            queued.borrow_mut().push(event.clone());
        });
        Self {
            pane,
            events,
            _subscription: subscription,
        }
    }
}

impl PaneInstance for TerminalInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::TERMINAL
    }

    fn view(&self) -> gpui::AnyView {
        self.pane.clone().into()
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        self.pane.read(cx).focus_handle(cx)
    }

    fn refresh(&mut self, _host: &PaneHost<'_>, _cx: &mut App) {}

    fn alive(&self, cx: &App) -> bool {
        !self.pane.read(cx).session.has_exited()
    }

    fn type_input(&mut self, text: &str, window: &mut Window, cx: &mut App) -> bool {
        self.pane
            .update(cx, |pane, cx| pane.session.write(text, window, cx));
        true
    }

    fn theme_changed(&mut self, cx: &mut App) {
        let theme = cx.global::<Theme>().clone();
        self.pane.update(cx, |pane, cx| {
            let mut config = pane.session.config(cx).clone();
            config.font_family = theme.mono_font.to_string();
            config.colors = terminal_colors(&theme);
            pane.session.update_config(config, cx);
        });
    }

    fn take_events(&mut self, _cx: &mut App) -> Vec<PaneEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }
}

fn terminal_colors(theme: &Theme) -> ColorPalette {
    let to_rgb = |c: Hsla| {
        let c = gpui::Rgba::from(c);
        let b = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
        (b(c.r), b(c.g), b(c.b))
    };
    let t = &theme.tokens;
    let (bg_r, bg_g, bg_b) = to_rgb(t.background_primary);
    let (fg_r, fg_g, fg_b) = to_rgb(t.text_normal);
    let (muted_r, muted_g, muted_b) = to_rgb(t.text_muted);
    let (red_r, red_g, red_b) = to_rgb(t.color_red);
    let (green_r, green_g, green_b) = to_rgb(t.color_green);
    let (yellow_r, yellow_g, yellow_b) = to_rgb(t.color_yellow);
    let (blue_r, blue_g, blue_b) = to_rgb(t.color_blue);
    let (magenta_r, magenta_g, magenta_b) = to_rgb(t.color_purple);
    let (cyan_r, cyan_g, cyan_b) = to_rgb(t.color_cyan);
    let (cursor_r, cursor_g, cursor_b) = to_rgb(t.interactive_accent);
    ColorPalette::builder()
        .background(bg_r, bg_g, bg_b)
        .foreground(fg_r, fg_g, fg_b)
        .cursor(cursor_r, cursor_g, cursor_b)
        .black(bg_r, bg_g, bg_b)
        .red(red_r, red_g, red_b)
        .green(green_r, green_g, green_b)
        .yellow(yellow_r, yellow_g, yellow_b)
        .blue(blue_r, blue_g, blue_b)
        .magenta(magenta_r, magenta_g, magenta_b)
        .cyan(cyan_r, cyan_g, cyan_b)
        .white(muted_r, muted_g, muted_b)
        .bright_black(muted_r, muted_g, muted_b)
        .bright_red(red_r, red_g, red_b)
        .bright_green(green_r, green_g, green_b)
        .bright_yellow(yellow_r, yellow_g, yellow_b)
        .bright_blue(blue_r, blue_g, blue_b)
        .bright_magenta(magenta_r, magenta_g, magenta_b)
        .bright_cyan(cyan_r, cyan_g, cyan_b)
        .bright_white(fg_r, fg_g, fg_b)
        .build()
}

fn terminal_config(theme: &Theme) -> TerminalConfig {
    TerminalConfig {
        cols: 80,
        rows: 24,
        font_family: theme.mono_font.to_string(),
        font_size: px(theme.base_font_size),
        scrollback: 10_000,
        line_height_multiplier: 1.2,
        padding: Edges::all(px(8.)),
        colors: terminal_colors(theme),
        shell: None,
        env: Vec::new(),
        login_shell: true,
        cursor_blink: true,
        copy_on_select: false,
        option_as_meta: true,
        bell: true,
    }
}
