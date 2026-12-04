//! Radial Focus Tree GPUI view: drawing and input wiring around [`crate::engine`].

use crate::{engine, shot, text, text::TextCtx};
use engine::{Engine, VIS};
use gpui::{
    canvas, div, point, prelude::*, px, quad, size, transparent_black, App, Application,
    BorderStyle, Bounds, Context, Corners, CursorStyle, DispatchPhase, Edges, EventEmitter,
    FocusHandle, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathBuilder, Pixels, Render, ScrollDelta, ScrollWheelEvent, TitlebarOptions, Window,
    WindowAppearance, WindowBounds, WindowOptions,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

const BAR_PAD_Y: f64 = 14.0;
const BAR_PAD_X: f64 = 18.0;

#[derive(Clone, Copy, Debug, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// Inputs that configure a [`RadialTree`] instance.
pub struct TreeViewOptions {
    /// Theme override, or the host window's appearance when set to `System`.
    pub theme: ThemeMode,
    /// Node IDs to navigate to after loading, in order.
    pub initial_path: Vec<usize>,
    /// Outer and inner text halo samples. Lower values reduce paint work.
    pub halo_samples: (usize, usize),
    /// Show the built-in frame and glyph performance display.
    pub show_performance: bool,
}

impl Default for TreeViewOptions {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            initial_path: Vec::new(),
            halo_samples: (12, 4),
            show_performance: false,
        }
    }
}

#[derive(Clone, Copy)]
struct Theme {
    bg: Hsla,
    ink: Hsla,
    mut_: Hsla,
    acc: Hsla,
    rim: Hsla,
}

fn hex(c: u32) -> Hsla {
    gpui::rgb(c).into()
}

fn theme(dark: bool) -> Theme {
    if dark {
        Theme {
            bg: hex(0x101113),
            ink: hex(0xf4f4f4),
            mut_: hex(0x8d9096),
            acc: hex(0x3e6ae1),
            rim: hex(0x26282c),
        }
    } else {
        Theme {
            bg: hex(0xffffff),
            ink: hex(0x171a20),
            mut_: hex(0x5c5e62),
            acc: hex(0x3e6ae1),
            rim: hex(0xe3e4e6),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    None,
    Node(usize),
    Crumb(usize),
}

/// 크럼 항목 하나의 레이아웃(원본 CSS 를 직접 계산)
#[derive(Clone, Debug)]
struct CrumbItem {
    kind: CrumbKind,
    text: String,
    x: f64,
    w: f64,
    text_x: f64,
    shown: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CrumbKind {
    Sep,
    Button(usize),
    Last,
}

struct Shared {
    en: Engine,
    tc: TextCtx,
    start: Instant,
    dark_override: Option<bool>,
    dark_system: bool,
    hover: Option<usize>,
    hover_crumb: Option<usize>,
    focus: Focus,
    focus_visible: bool,
    down_target: Option<usize>,
    size: (f64, f64),
    origin: (f64, f64),
    bench_n: u64,
    show_performance: bool,
}

impl Shared {
    fn local_position(&self, x: f64, y: f64) -> (f64, f64) {
        (x - self.origin.0, y - self.origin.1)
    }

    fn now(&self) -> f64 {
        1000.0 + self.start.elapsed().as_secs_f64() * 1000.0
    }
    fn theme(&self) -> Theme {
        theme(self.dark_override.unwrap_or(self.dark_system))
    }

    // ---- 크럼 레이아웃: `.bar` / `.crumbs` CSS 를 그대로 계산 ----
    fn crumb_layout(&self) -> Vec<CrumbItem> {
        let tc = &self.tc;
        let crumbs = self.en.crumbs();
        let avail = (self.size.0 - 2.0 * BAR_PAD_X + 8.0).max(0.0); // .crumbs margin-left:-8px → 사용 가능 폭 +8
        struct Raw {
            kind: CrumbKind,
            text: String,
            basis: f64,
            pad: f64,
            max: f64,
            weight: f64,
            ls: bool,
        }
        let mut items: Vec<Raw> = vec![];
        for (i, (last, name)) in crumbs.iter().enumerate() {
            if i > 0 {
                items.push(Raw {
                    kind: CrumbKind::Sep,
                    text: "›".into(),
                    basis: 0.0,
                    pad: 1.0,
                    max: f64::MAX,
                    weight: 500.0,
                    ls: true,
                });
            }
            let (kind, weight, ls) = if *last {
                (CrumbKind::Last, 500.0, true)
            } else {
                (CrumbKind::Button(i), 400.0, false)
            };
            items.push(Raw {
                kind,
                text: name.clone(),
                basis: 0.0,
                pad: 8.0,
                max: if *last { f64::MAX } else { 9.0 * 13.0 },
                weight,
                ls,
            });
        }
        for it in items.iter_mut() {
            let tw = tc.width(&it.text, 13.0, it.weight)
                + if it.ls {
                    13.0 * 0.01 * it.text.chars().count() as f64
                } else {
                    0.0
                };
            it.basis = (tw + 2.0 * it.pad).min(it.max);
        }
        // flex-shrink: 모든 항목 flex 0 1 auto(구분자는 none), min-width 0 — 넘치면 basis 비례로 줄임
        let total: f64 = items.iter().map(|i| i.basis).sum();
        let mut widths: Vec<f64> = items.iter().map(|i| i.basis).collect();
        if total > avail {
            let shrinkable: f64 = items
                .iter()
                .filter(|i| i.kind != CrumbKind::Sep)
                .map(|i| i.basis)
                .sum();
            let over = total - avail;
            for (w, it) in widths.iter_mut().zip(&items) {
                if it.kind != CrumbKind::Sep && shrinkable > 0.0 {
                    *w = (it.basis - over * it.basis / shrinkable).max(0.0);
                }
            }
        }
        let mut x = BAR_PAD_X - 8.0;
        let mut out = vec![];
        for (it, w) in items.iter().zip(&widths) {
            let inner = (w - 2.0 * it.pad).max(0.0);
            let shown = tc.ellipsize(
                &it.text,
                13.0,
                it.weight,
                inner,
                if it.ls { 0.01 } else { 0.0 },
            );
            out.push(CrumbItem {
                kind: it.kind,
                text: it.text.clone(),
                x,
                w: *w,
                text_x: x + it.pad,
                shown,
            });
            x += w;
        }
        out
    }

    /// 크럼 요소(버튼·마지막 span·구분자)의 사각형: x, y, w, h  (높이 28 = 16 + 패딩 6*2, 구분자는 16)
    fn crumb_rect(&self, c: &CrumbItem) -> (f64, f64, f64, f64) {
        match c.kind {
            CrumbKind::Sep => (c.x, BAR_PAD_Y + 6.0, c.w, 16.0),
            _ => (c.x, BAR_PAD_Y, c.w, 28.0),
        }
    }

    fn hit_crumb(&self, x: f64, y: f64) -> Option<(usize, CrumbKind)> {
        for (i, c) in self.crumb_layout().iter().enumerate() {
            let (rx, ry, rw, rh) = self.crumb_rect(c);
            if x >= rx && x < rx + rw && y >= ry && y < ry + rh {
                return Some((i, c.kind));
            }
        }
        None
    }

    /// svg 위에서의 최상단 노드(원본 DOM 역순). pointer-events:none(e.pe=false) 는 제외
    fn hit_node(&self, x: f64, y: f64) -> Option<usize> {
        for &id in self.en.dom.iter().rev() {
            let e = &self.en.e[&id];
            if !e.pe {
                continue;
            }
            let (ex, ey) = e.tf;
            let d = (x - ex).hypot(y - ey);
            if d <= e.r + 0.75 {
                return Some(id);
            }
            if let Some(r) = e.ring {
                if (d - r.r).abs() <= 1.25 {
                    return Some(id);
                }
            }
            if !e.t1.txt.is_empty() {
                if let (Some(tx), Some(ty), Some(an), Some(fs)) =
                    (e.t1.x, e.t1.y, e.t1.anchor, e.t1.fs)
                {
                    let wt = if e
                        .cls
                        .as_deref()
                        .map(|c| c.starts_with("node g"))
                        .unwrap_or(false)
                    {
                        400.0
                    } else {
                        500.0
                    };
                    let (x0, w, asc, desc) = self.tc.text_box(&e.t1.txt, fs, wt, an, ex + tx);
                    let base = ey + ty;
                    if x >= x0 && x <= x0 + w && y >= base - asc && y <= base + desc {
                        return Some(id);
                    }
                }
            }
        }
        None
    }

    fn tab_stops(&self) -> Vec<Focus> {
        let mut v: Vec<Focus> = self
            .en
            .dom
            .iter()
            .filter(|id| self.en.e[id].tab == 0)
            .map(|&id| Focus::Node(id))
            .collect();
        for (i, c) in self.crumb_layout().iter().enumerate() {
            if let CrumbKind::Button(_) = c.kind {
                v.push(Focus::Crumb(i));
            }
        }
        v
    }
}

pub struct RadialTree {
    sh: Rc<RefCell<Shared>>,
    focus: FocusHandle,
    shot: Option<(String, f64)>,
    shot_done: bool,
    benchmark_secs: Option<f64>,
}

/// Emitted when a visible node is activated by clicking or keyboard input.
#[derive(Clone, Copy, Debug)]
pub struct RadialTreeEvent(pub usize);

impl EventEmitter<RadialTreeEvent> for RadialTree {}

impl RadialTree {
    /// Create the tree view inside a GPUI window.
    ///
    /// `data` is the tree document; `window` and `focus` are host GPUI context
    /// required for text measurement and input handling. Call [`crate::register_fonts`]
    /// once from the host application's startup before creating the view.
    pub fn new(
        data: serde_json::Value,
        window: &Window,
        focus: FocusHandle,
        options: TreeViewOptions,
    ) -> Self {
        let tc = TextCtx::new(window.text_system().clone(), options.halo_samples);
        let measure_tc = tc.clone();
        // Bootstrap the engine with the current window size. Canvas bounds replace
        // this before the first paint and keep the component sized by its parent.
        let viewport = window.viewport_size();
        let size = (f32::from(viewport.width), f32::from(viewport.height));
        let en = Engine::new(
            &data,
            size.0 as f64,
            size.1 as f64,
            1000.0,
            Box::new(move |s, fs, wt| measure_tc.width(s, fs, wt as f64)),
        );
        let dark_override = match options.theme {
            ThemeMode::System => None,
            ThemeMode::Light => Some(false),
            ThemeMode::Dark => Some(true),
        };
        let sh = Rc::new(RefCell::new(Shared {
            en,
            tc,
            start: Instant::now(),
            dark_override,
            dark_system: matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            hover: None,
            hover_crumb: None,
            focus: Focus::None,
            focus_visible: false,
            down_target: None,
            size: (size.0 as f64, size.1 as f64),
            origin: (0.0, 0.0),
            bench_n: 0,
            show_performance: options.show_performance,
        }));
        for id in options.initial_path {
            let now = sh.borrow().now();
            sh.borrow_mut().en.go(id, now);
        }
        Self {
            sh,
            focus,
            shot: None,
            shot_done: false,
            benchmark_secs: None,
        }
    }

    pub fn is_animating(&self) -> bool {
        self.sh.borrow().en.raf
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }
}

fn js_key(k: &str) -> String {
    match k {
        "escape" => "Escape".into(),
        "backspace" => "Backspace".into(),
        "down" => "ArrowDown".into(),
        "up" => "ArrowUp".into(),
        "left" => "ArrowLeft".into(),
        "right" => "ArrowRight".into(),
        "enter" => "Enter".into(),
        "space" => " ".into(),
        "tab" => "Tab".into(),
        o => o.into(),
    }
}

impl RadialTree {
    fn sync_appearance(&self, window: &Window) {
        let mut sh = self.sh.borrow_mut();
        sh.dark_system = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
    }
}

impl Render for RadialTree {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.sync_appearance(window);
        if let Some((path, delay)) = self.shot.clone() {
            let elapsed = self.sh.borrow().start.elapsed().as_secs_f64() * 1000.0;
            if !self.shot_done && elapsed > delay && !self.sh.borrow().en.raf {
                self.shot_done = true;
                match shot::capture(window, &path) {
                    Ok((w, h)) => println!("RTE_SHOT saved {path} {w}x{h}"),
                    Err(e) => println!("RTE_SHOT failed: {e}"),
                }
                cx.quit();
            } else if !self.shot_done {
                window.request_animation_frame();
            }
        }
        if let Some(secs) = self.benchmark_secs {
            let mut sh = self.sh.borrow_mut();
            let t = sh.start.elapsed().as_secs_f64();
            if t > secs {
                drop(sh);
                cx.quit();
                return div();
            }
            let now = sh.now();
            // 1.2초마다 전환: 루트 ↔ 프론트엔드(30) ↔ 뒤로
            if !sh.en.raf && (t * 1000.0) as u64 / 1200 != sh.bench_n {
                sh.bench_n = (t * 1000.0) as u64 / 1200;
                if sh.bench_n % 2 == 1 {
                    sh.en.go(30, now)
                } else {
                    sh.en.back(now)
                }
            }
        }
        {
            let mut sh = self.sh.borrow_mut();
            let now = sh.now();
            sh.en.fire_timers(now);
            if sh.en.raf {
                sh.en.tick(now);
            }
            // 포커스된 노드 요소가 사라지면 DOM 처럼 포커스가 풀린다
            if let Focus::Node(id) = sh.focus {
                if !sh.en.e.contains_key(&id) {
                    sh.focus = Focus::None;
                }
            }
            if sh.en.raf {
                window.request_animation_frame();
            }
        }
        let sh_paint = self.sh.clone();
        let sh_cursor = self.sh.clone();
        let focus = self.focus.clone();
        let _ = &focus;
        let (cursor_style, theme_bg) = {
            let sh = sh_cursor.borrow();
            let mouse_cursor = {
                // 마지막으로 알려진 hover 기준 커서
                if sh.hover_crumb.is_some() {
                    CursorStyle::PointingHand
                } else if let Some(id) = sh.hover {
                    let is_center_root = sh.en.root_flag
                        && sh
                            .en
                            .cur
                            .get(&id)
                            .map(|c| c.role == engine::Role::C)
                            .unwrap_or(false);
                    if is_center_root {
                        CursorStyle::Arrow
                    } else {
                        CursorStyle::PointingHand
                    }
                } else {
                    CursorStyle::Arrow
                }
            };
            (mouse_cursor, sh.theme().bg)
        };
        let sh_down = self.sh.clone();
        let sh_move = self.sh.clone();
        let sh_up = self.sh.clone();
        let sh_wheel = self.sh.clone();
        let sh_key = self.sh.clone();
        let sh_bounds = self.sh.clone();
        div()
            .size_full()
            .overflow_hidden()
            .bg(theme_bg)
            .cursor(cursor_style)
            .track_focus(&self.focus)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, e: &MouseDownEvent, window, cx| {
                    let mut sh = sh_down.borrow_mut();
                    let (x, y) = sh.local_position(
                        f32::from(e.position.x) as f64,
                        f32::from(e.position.y) as f64,
                    );
                    if let Some((i, kind)) = sh.hit_crumb(x, y) {
                        // 크럼 버튼: 포커스만(클릭은 mouseup 에서)
                        if let CrumbKind::Button(_) = kind {
                            sh.focus = Focus::Crumb(i);
                            sh.focus_visible = false;
                        }
                        sh.down_target = None;
                        drop(sh);
                        window.focus(&cx.focus_handle(), cx);
                        cx.notify();
                        return;
                    }
                    sh.down_target = sh.hit_node(x, y);
                    if let Some(id) = sh.down_target {
                        sh.focus = Focus::Node(id);
                        sh.focus_visible = false;
                    }
                    sh.en.pointer_down(x, y);
                    let now = sh.now();
                    sh.en.fire_timers(now);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |_, e: &MouseMoveEvent, _, cx| {
                let mut sh = sh_move.borrow_mut();
                let (x, y) = sh.local_position(
                    f32::from(e.position.x) as f64,
                    f32::from(e.position.y) as f64,
                );
                sh.en.pointer_move(x, y);
                let c = sh.hit_crumb(x, y);
                sh.hover_crumb = c.and_then(|(i, k)| {
                    if let CrumbKind::Button(_) = k {
                        Some(i)
                    } else {
                        None
                    }
                });
                sh.hover = if c.is_some() { None } else { sh.hit_node(x, y) };
                let now = sh.now();
                sh.en.fire_timers(now);
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |_, e: &MouseUpEvent, _, cx| {
                    let mut sh = sh_up.borrow_mut();
                    let (x, y) = sh.local_position(
                        f32::from(e.position.x) as f64,
                        f32::from(e.position.y) as f64,
                    );
                    let now = sh.now();
                    if let Some((i, CrumbKind::Button(depth))) = sh.hit_crumb(x, y) {
                        // 크럼 버튼 click → go(n)
                        if sh.focus == Focus::Crumb(i) {
                            let id = sh.en.stack[depth];
                            sh.en.go(id, now);
                        }
                        cx.notify();
                        return;
                    }
                    sh.en.pointer_up(now);
                    let activated =
                        if let (Some(down), Some(up)) = (sh.down_target, sh.hit_node(x, y)) {
                            if down == up {
                                sh.en.click_node(down, now);
                                Some(down)
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                    sh.down_target = None;
                    sh.en.fire_timers(now);
                    drop(sh);
                    if let Some(id) = activated {
                        cx.emit(RadialTreeEvent(id));
                    }
                    cx.notify();
                }),
            )
            .on_scroll_wheel(cx.listener(move |_, e: &ScrollWheelEvent, _, cx| {
                let mut sh = sh_wheel.borrow_mut();
                let (x, y) = sh.local_position(
                    f32::from(e.position.x) as f64,
                    f32::from(e.position.y) as f64,
                );
                // gpui 델타는 브라우저 deltaY 와 부호가 반대(아래로 스크롤 = deltaY 양수)
                let dy = match e.delta {
                    ScrollDelta::Pixels(p) => -(f32::from(p.y) as f64),
                    ScrollDelta::Lines(l) => -(l.y as f64) * 40.0,
                };
                let now = sh.now();
                sh.en.wheel(x, y, dy, now);
                sh.en.fire_timers(now);
                cx.notify();
            }))
            .on_key_down(cx.listener(move |_, e: &KeyDownEvent, _, cx| {
                let mut sh = sh_key.borrow_mut();
                let key = js_key(e.keystroke.key.as_str());
                let now = sh.now();
                let mut activated = None;
                match (sh.focus, key.as_str()) {
                    (Focus::Node(id), "Enter") | (Focus::Node(id), " ")
                        if sh.en.e.contains_key(&id) =>
                    {
                        sh.en.node_key(id, &key, now);
                        activated = Some(id);
                    }
                    (Focus::Crumb(i), "Enter") | (Focus::Crumb(i), " ") => {
                        sh.en.key(&key, now);
                        let items = sh.crumb_layout();
                        if let Some(CrumbItem {
                            kind: CrumbKind::Button(depth),
                            ..
                        }) = items.get(i)
                        {
                            let id = sh.en.stack[*depth];
                            sh.en.go(id, now);
                        }
                    }
                    _ => sh.en.key(&key, now),
                }
                if key == "Tab" {
                    let stops = sh.tab_stops();
                    if !stops.is_empty() {
                        let cur = stops.iter().position(|s| *s == sh.focus);
                        let n = stops.len();
                        let next = match (cur, e.keystroke.modifiers.shift) {
                            (Some(i), false) => (i + 1) % n,
                            (Some(i), true) => (i + n - 1) % n,
                            (None, false) => 0,
                            (None, true) => n - 1,
                        };
                        sh.focus = stops[next];
                        sh.focus_visible = true;
                    }
                }
                sh.en.fire_timers(now);
                drop(sh);
                if let Some(id) = activated {
                    cx.emit(RadialTreeEvent(id));
                }
                cx.notify();
            }))
            .child(
                canvas(
                    move |bounds, _, _| {
                        let mut sh = sh_bounds.borrow_mut();
                        let (w, h) = (
                            f32::from(bounds.size.width) as f64,
                            f32::from(bounds.size.height) as f64,
                        );
                        if sh.size != (w, h) {
                            sh.size = (w, h);
                            sh.en.resize(w, h);
                        }
                        sh.origin = (
                            f32::from(bounds.origin.x) as f64,
                            f32::from(bounds.origin.y) as f64,
                        );
                    },
                    move |bounds, _, window, cx| {
                        let sh = sh_paint.borrow();
                        let t0 = Instant::now();
                        paint(&sh, bounds, window, cx);
                        perf_record(&sh, t0.elapsed().as_secs_f64() * 1000.0);
                    },
                )
                .size_full(),
            )
    }
}

thread_local! {
    static PERF: RefCell<(Instant, Instant, u32, f64, f64, f64)> = RefCell::new((Instant::now(), Instant::now(), 0, 0.0, 0.0, 0.0));
}

/// RTE_PERF=1: 1초마다 fps, 프레임 간격 평균/최대, paint CPU 시간 평균/최대, 글리프 수 출력
fn perf_record(sh: &Shared, paint_ms: f64) {
    if !sh.show_performance {
        return;
    }
    PERF.with(|p| {
        let mut p = p.borrow_mut();
        let now = Instant::now();
        let dt = now.duration_since(p.1).as_secs_f64() * 1000.0;
        p.1 = now;
        p.2 += 1;
        p.3 += paint_ms;
        p.4 = p.4.max(paint_ms);
        p.5 = p.5.max(dt);
        if now.duration_since(p.0).as_secs_f64() >= 1.0 {
            let secs = now.duration_since(p.0).as_secs_f64();
            println!("PERF fps={:.1} paint avg={:.2}ms max={:.2}ms maxgap={:.1}ms glyphs/frame={} raf={}", p.2 as f64 / secs, p.3 / p.2 as f64, p.4, p.5, sh.tc.glyph_draws.get() / p.2 as u64, sh.en.raf);
            sh.tc.glyph_draws.set(0);
            *p = (now, now, 0, 0.0, 0.0, 0.0);
        }
    });
}

fn with_alpha(c: Hsla, a: f64) -> Hsla {
    Hsla {
        a: (c.a as f64 * a.clamp(0.0, 1.0)) as f32,
        ..c
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "a drawing primitive whose geometry is all arguments"
)]
fn circle(
    window: &mut Window,
    cx_: f64,
    cy: f64,
    r: f64,
    fill: Option<Hsla>,
    bw: f64,
    border: Hsla,
    origin: (f64, f64),
) {
    let (cx_, cy) = (cx_ + origin.0, cy + origin.1);
    let b = Bounds {
        origin: point(px((cx_ - r) as f32), px((cy - r) as f32)),
        size: size(px((2.0 * r) as f32), px((2.0 * r) as f32)),
    };
    window.paint_quad(quad(
        b,
        Corners::all(px(r as f32)),
        fill.unwrap_or_else(transparent_black),
        Edges::all(px(bw as f32)),
        border,
        BorderStyle::Solid,
    ));
}

fn paint(sh: &Shared, _bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let th = sh.theme();
    let en = &sh.en;
    let tc = &sh.tc;
    let origin = sh.origin;
    let (ox, oy) = origin;
    let (cxm, cym, r1, r2) = (en.cx, en.cy, en.r1, en.r2);
    // .rim: 두 개의 원(stroke 1)
    for r in [r1, r2] {
        circle(window, cxm, cym, r + 0.5, None, 1.0, th.rim, origin);
    }
    // 링크(line.link, stroke mut .75, opacity)
    for l in en.pool.iter().filter(|l| l.disp) {
        let mut pb = PathBuilder::stroke(px(0.75));
        pb.move_to(point(px((l.x1 + ox) as f32), px((l.y1 + oy) as f32)));
        pb.line_to(point(px((l.x2 + ox) as f32), px((l.y2 + oy) as f32)));
        if let Ok(p) = pb.build() {
            window.paint_path(p, with_alpha(th.mut_, l.op));
        }
    }
    // 노드: DOM 순서
    for &id in &en.dom {
        let e = &en.e[&id];
        let cls = e.cls.as_deref().unwrap_or("");
        let role = cls.split(' ').nth(1).unwrap_or("k");
        let hk = cls.ends_with(" hk");
        let (x, y) = e.tf;
        let hovered = sh.hover == Some(id) && role != "c" && e.pe;
        let focused = sh.focus == Focus::Node(id) && sh.focus_visible;
        let accent = hovered || focused;
        let (fill, stroke) = if role == "c" || accent {
            (th.acc, th.acc)
        } else if role == "g" {
            (if hk { th.mut_ } else { th.bg }, th.mut_)
        } else {
            (if hk { th.ink } else { th.bg }, th.ink)
        };
        let ga = e.gop;
        circle(
            window,
            x,
            y,
            e.r + 0.75,
            Some(with_alpha(fill, ga)),
            1.5,
            with_alpha(stroke, ga),
            origin,
        );
        if let Some(rg) = e.ring {
            // .pt: 트랙 원(stroke rim 2)
            circle(
                window,
                x,
                y,
                rg.r + 1.0,
                None,
                2.0,
                with_alpha(th.rim, ga),
                origin,
            );
            // .pr: 엄지 호(stroke acc 2.5, round cap). 경로는 위쪽에서 시작해 반시계, dash=THUMB 각도
            let c_len = 2.0 * std::f64::consts::PI * rg.r;
            let u0 = -rg.off / c_len;
            let u1 = u0 + rg.dash / c_len;
            let ang = |u: f64| (-90.0 - u * 360.0) * std::f64::consts::PI / 180.0;
            let (a0, a1) = (ang(u0), ang(u1));
            let p0 = point(
                px((x + rg.r * a0.cos() + ox) as f32),
                px((y + rg.r * a0.sin() + oy) as f32),
            );
            let p1 = point(
                px((x + rg.r * a1.cos() + ox) as f32),
                px((y + rg.r * a1.sin() + oy) as f32),
            );
            let mut pb = PathBuilder::stroke(px(2.5));
            pb.move_to(p0);
            pb.arc_to(
                point(px(rg.r as f32), px(rg.r as f32)),
                px(0.0),
                false,
                false,
                p1,
            );
            if let Ok(p) = pb.build() {
                window.paint_path(p, with_alpha(th.acc, ga));
            }
            for a in [a0, a1] {
                circle(
                    window,
                    x + rg.r * a.cos(),
                    y + rg.r * a.sin(),
                    1.25,
                    Some(with_alpha(th.acc, ga)),
                    0.0,
                    transparent_black(),
                    origin,
                );
            }
        }
        // 텍스트 (.t1): fill ink(g 는 mut, 400), 후광 stroke bg 3px, 불투명도 = gop * top
        if !e.t1.txt.is_empty() {
            if let (Some(tx), Some(ty), Some(an), Some(fs)) = (e.t1.x, e.t1.y, e.t1.anchor, e.t1.fs)
            {
                let g = role == "g";
                let fill = if g { th.mut_ } else { th.ink };
                let wt = if g { 400.0 } else { 500.0 };
                let a = e.gop * e.top;
                tc.paint(
                    window,
                    cx,
                    &e.t1.txt,
                    x + tx + ox,
                    y + ty + oy,
                    an,
                    fs,
                    wt,
                    with_alpha(fill, a),
                    Some(with_alpha(th.bg, a)),
                    0.01,
                    focused,
                );
            }
        }
    }
    // 크럼(.bar > .crumbs)
    let items = sh.crumb_layout();
    for (i, c) in items.iter().enumerate() {
        let base = BAR_PAD_Y + 6.0 + 13.0; // padding 6 + ascent 13
        match c.kind {
            CrumbKind::Sep => {
                tc.paint(
                    window,
                    cx,
                    &c.text,
                    c.text_x + ox,
                    base + oy,
                    "start",
                    13.0,
                    500.0,
                    with_alpha(th.mut_, 0.5),
                    None,
                    0.01,
                    false,
                );
            }
            CrumbKind::Last => {
                tc.paint(
                    window,
                    cx,
                    &c.shown,
                    c.text_x + ox,
                    base + oy,
                    "start",
                    13.0,
                    500.0,
                    th.ink,
                    None,
                    0.01,
                    false,
                );
            }
            CrumbKind::Button(_) => {
                let hov = sh.hover_crumb == Some(i);
                let col = if hov { th.ink } else { th.mut_ };
                tc.paint(
                    window,
                    cx,
                    &c.shown,
                    c.text_x + ox,
                    base + oy,
                    "start",
                    13.0,
                    400.0,
                    col,
                    None,
                    0.0,
                    false,
                );
                if sh.focus == Focus::Crumb(i) && sh.focus_visible {
                    let (rx, ry, rw, rh) = sh.crumb_rect(c);
                    // outline: 2px acc, offset 2px, border-radius 6 → 외곽 반지름 10
                    let b = Bounds {
                        origin: point(px((rx - 4.0 + ox) as f32), px((ry - 4.0 + oy) as f32)),
                        size: size(px((rw + 8.0) as f32), px((rh + 8.0) as f32)),
                    };
                    window.paint_quad(quad(
                        b,
                        Corners::all(px(10.0)),
                        transparent_black(),
                        Edges::all(px(2.0)),
                        th.acc,
                        BorderStyle::Solid,
                    ));
                }
            }
        }
    }
    // 힌트(.hint): 하단 중앙, 13px mut, 좌우 패딩 16, 좁으면 줄바꿈(아래 기준 쌓임)
    let hint = "노드 클릭: 이동 · 중앙 노드 클릭: 뒤로 · 링에서 스크롤·드래그: 회전";
    let lines = tc.wrap(hint, 13.0, 400.0, en.w - 32.0, 0.01);
    let n = lines.len() as f64;
    for (i, ln) in lines.iter().enumerate() {
        let top = en.h - 10.0 - 16.0 * (n - i as f64);
        tc.paint(
            window,
            cx,
            ln,
            en.w / 2.0 + ox,
            top + 13.0 + oy,
            "middle",
            13.0,
            400.0,
            th.mut_,
            None,
            0.01,
            false,
        );
    }
    let _ = VIS;
    let _ = Arc::strong_count(&sh.tc.ts);
}

pub fn run_demo() {
    let window_size = std::env::var("RTE_SIZE")
        .ok()
        .and_then(|v| {
            v.split_once('x')
                .map(|(w, h)| (w.parse().unwrap_or(1100.0), h.parse().unwrap_or(800.0)))
        })
        .unwrap_or((1100.0, 800.0));
    let theme = std::env::var("RTE_THEME")
        .ok()
        .map(|value| {
            if value == "dark" {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            }
        })
        .unwrap_or_default();
    let initial_path = std::env::var("RTE_GO")
        .ok()
        .map(|value| {
            value
                .split(',')
                .filter_map(|id| id.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default();
    let halo_samples = match std::env::var("RTE_HALO").as_deref() {
        Ok("full") => (16, 8),
        Ok("fast") => (8, 0),
        _ => (12, 4),
    };
    let options = TreeViewOptions {
        theme,
        initial_path,
        halo_samples,
        show_performance: std::env::var_os("RTE_PERF").is_some(),
    };
    let shot = std::env::var("RTE_SHOT").ok().map(|path| {
        let delay = std::env::var("RTE_SHOT_MS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(2500.0);
        (path, delay)
    });
    let benchmark_secs = std::env::var("RTE_BENCH")
        .ok()
        .and_then(|value| value.parse().ok());

    Application::with_platform(gpui_platform::current_platform(false)).run(move |cx: &mut App| {
        text::register_fonts(&cx.text_system().clone());
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../data/data.json")).unwrap();
        let bounds = Bounds::centered(None, size(px(window_size.0), px(window_size.1)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Radial Focus Tree".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| {
                let focus = cx.focus_handle();
                let mut tree = RadialTree::new(data, window, focus.clone(), options);
                tree.shot = shot;
                tree.benchmark_secs = benchmark_secs;
                window.focus(&focus, cx);
                cx.new(|_| tree)
            },
        )
        .unwrap();
        cx.activate(true);
    });
    let _ = DispatchPhase::Bubble;
}
