//! The GPUI browser pane: toolbar, the host's off-screen frame, and input.

use std::ops::Range as StdRange;
use std::sync::Arc;

use gpui::{
    canvas, div, prelude::*, px, size, App, Bounds, Context, Corners, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, RenderImage, ScrollDelta,
    ScrollWheelEvent, SharedString, Subscription, UTF16Selection, Window,
};
use tft_app::text_input::{InputEvent as TextInputEvent, TextInput};
use tft_app::theme::Theme;
use tft_browser::ipc::{Command as HostCommand, ImeKind, MouseKind, State as HostState};
use tft_browser::{normalize_input, BrowserState};

use crate::client::BrowserClient;
use crate::frame::FrameReader;

pub enum BrowserEvent {
    StateChanged(BrowserState),
}

pub struct BrowserView {
    id: u64,
    state: BrowserState,
    focus: FocusHandle,
    address: Entity<TextInput>,
    _address_subscription: Subscription,
    client: Option<Arc<BrowserClient>>,
    frame: FrameReader,
    last_generation: u64,
    image: Option<Arc<RenderImage>>,
    bounds: Option<Bounds<Pixels>>,
    last_size: (f32, f32),
    scale: f32,
    marked: Option<StdRange<usize>>,
    navigation_attempts: u64,
}

impl EventEmitter<BrowserEvent> for BrowserView {}

impl Focusable for BrowserView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn modifiers_bits(modifiers: &gpui::Modifiers, left_down: bool) -> u32 {
    (if modifiers.shift { 2 } else { 0 })
        | (if modifiers.control { 4 } else { 0 })
        | (if modifiers.alt { 8 } else { 0 })
        | (if modifiers.platform { 128 } else { 0 })
        | (if left_down { 16 } else { 0 })
}

impl BrowserView {
    pub fn new(id: u64, initial_url: impl Into<String>, cx: &mut Context<Self>) -> Self {
        let initial_url = initial_url.into();
        let initial_url = if initial_url.trim().is_empty() {
            "about:blank".to_string()
        } else {
            initial_url
        };
        let mut state = BrowserState::new(initial_url.clone());
        let client = match BrowserClient::spawn(&initial_url) {
            Ok(client) => Some(Arc::new(client)),
            Err(error) => {
                state.error = Some(error);
                None
            }
        };
        let frame = FrameReader::new(
            client
                .as_ref()
                .map(|client| client.frame_path())
                .unwrap_or_default(),
        );
        let address = cx.new(|cx| {
            let mut input = TextInput::new("Search or enter address", cx);
            input.set_text(state.url.clone(), cx);
            input
        });
        let subscription = cx.subscribe(
            &address,
            |view, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Submit => {
                    let input = view.address.read(cx).text().trim().to_owned();
                    let url = normalize_input(&input);
                    view.state.begin_navigation(url.clone());
                    view.send(HostCommand::Navigate { url: url.clone() });
                    view.address.update(cx, |input, cx| input.set_text(url, cx));
                    cx.emit(BrowserEvent::StateChanged(view.state.clone()));
                    cx.notify();
                }
                TextInputEvent::Cancel => {
                    let url = view.state.url.clone();
                    view.address.update(cx, |input, cx| input.set_text(url, cx));
                    cx.notify();
                }
                _ => {}
            },
        );
        let focus = cx.focus_handle();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(33))
                .await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        })
        .detach();
        Self {
            id,
            state,
            focus,
            address,
            _address_subscription: subscription,
            client,
            frame,
            last_generation: 0,
            image: None,
            bounds: None,
            last_size: (0., 0.),
            scale: 1.,
            marked: None,
            navigation_attempts: 0,
        }
    }

    pub fn state(&self) -> &BrowserState {
        &self.state
    }

    pub fn set_restored_url(&mut self, url: impl Into<String>, cx: &mut Context<Self>) {
        let url = url.into();
        if url == self.state.url {
            return;
        }
        self.state.begin_navigation(url.clone());
        self.address
            .update(cx, |input, cx| input.set_text(url.clone(), cx));
        self.send(HostCommand::Navigate { url });
        cx.notify();
    }

    pub fn focus_web(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    pub fn focus_address(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.address.update(cx, |input, cx| {
            input.select_all(cx);
            let focus = input.focus_handle(cx);
            window.focus(&focus, cx);
        });
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        self.send(HostCommand::Back);
        self.state.loading = true;
        cx.notify();
    }

    pub fn go_forward(&mut self, cx: &mut Context<Self>) {
        self.send(HostCommand::Forward);
        self.state.loading = true;
        cx.notify();
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.send(HostCommand::Reload);
        self.state.loading = true;
        cx.notify();
    }

    pub fn navigate(&mut self, input: &str, cx: &mut Context<Self>) {
        let url = normalize_input(input);
        self.state.begin_navigation(url.clone());
        self.address
            .update(cx, |input, cx| input.set_text(url.clone(), cx));
        self.send(HostCommand::Navigate { url });
        cx.emit(BrowserEvent::StateChanged(self.state.clone()));
        cx.notify();
    }

    fn send(&self, command: HostCommand) {
        if let Some(client) = &self.client {
            client.send(command);
        }
    }

    fn apply_host_state(
        &mut self,
        host: HostState,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut changed = false;
        if !host.url.is_empty()
            && host.url != self.state.url
            && !(host.url == "about:blank" && self.state.url != "about:blank")
        {
            self.state.url = host.url.clone();
            if !self.address.read(cx).focus_handle(cx).is_focused(window) {
                self.address
                    .update(cx, |input, cx| input.set_text(host.url.clone(), cx));
            }
            changed = true;
        }
        if !host.title.trim().is_empty() && host.title != self.state.title {
            self.state.title = host.title;
            changed = true;
        }
        if host.loading != self.state.loading {
            self.state.loading = host.loading;
            changed = true;
        }
        if host.can_go_back != self.state.can_go_back {
            self.state.can_go_back = host.can_go_back;
            changed = true;
        }
        if host.can_go_forward != self.state.can_go_forward {
            self.state.can_go_forward = host.can_go_forward;
            changed = true;
        }
        if host.error != self.state.error && host.error.is_some() {
            self.state.error = host.error;
            changed = true;
        }
        changed
    }

    fn poll_host(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let host = client.state();
        let changed = self.apply_host_state(host, window, cx);
        self.frame.set_path(client.frame_path());

        if self.state.url != "about:blank"
            && self.state.url != client.state().url
            && client.state().url == "about:blank"
        {
            self.navigation_attempts = self.navigation_attempts.wrapping_add(1);
            if self.navigation_attempts % 30 == 1 {
                self.send(HostCommand::Navigate {
                    url: self.state.url.clone(),
                });
            }
        }

        if let Some(frame) = self.frame.next(self.last_generation) {
            if let Some(buffer) = image::RgbaImage::from_raw(frame.width, frame.height, frame.data)
            {
                self.last_generation = frame.generation;
                self.image = Some(Arc::new(RenderImage::new(smallvec::smallvec![
                    image::Frame::new(buffer)
                ])));
                cx.notify();
            }
        }

        if changed {
            cx.emit(BrowserEvent::StateChanged(self.state.clone()));
            cx.notify();
        }
    }

    fn paint_image(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        if let Some(image) = self.image.clone() {
            let _ = window.paint_image(bounds, Corners::default(), image, 0, false);
        }
    }

    fn mouse_local(&self, position: gpui::Point<Pixels>) -> Option<(i32, i32)> {
        let bounds = self.bounds?;
        if !bounds.contains(&position) {
            return None;
        }
        Some((
            f32::from(position.x - bounds.origin.x) as i32,
            f32::from(position.y - bounds.origin.y) as i32,
        ))
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some((x, y)) = self.mouse_local(event.position) else {
            return;
        };
        let right = event.button == MouseButton::Right;
        self.send(HostCommand::Focus { focused: true });
        self.send(HostCommand::Mouse {
            kind: if right {
                MouseKind::RightDown
            } else {
                MouseKind::Down
            },
            x,
            y,
            modifiers: modifiers_bits(&event.modifiers, true),
            click_count: event.click_count as u32,
        });
    }

    fn mouse_up(&mut self, event: &MouseUpEvent) {
        let Some((x, y)) = self.mouse_local(event.position) else {
            return;
        };
        let right = event.button == MouseButton::Right;
        self.send(HostCommand::Mouse {
            kind: if right {
                MouseKind::RightUp
            } else {
                MouseKind::Up
            },
            x,
            y,
            modifiers: modifiers_bits(&event.modifiers, false),
            click_count: event.click_count as u32,
        });
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent) {
        let Some((x, y)) = self.mouse_local(event.position) else {
            return;
        };
        self.send(HostCommand::Mouse {
            kind: MouseKind::Move,
            x,
            y,
            modifiers: modifiers_bits(&event.modifiers, event.pressed_button.is_some()),
            click_count: 1,
        });
    }

    fn wheel(&mut self, event: &ScrollWheelEvent) {
        let Some((x, y)) = self.mouse_local(event.position) else {
            return;
        };
        let (dx, dy) = match event.delta {
            ScrollDelta::Pixels(p) => (f32::from(p.x) as i32, f32::from(p.y) as i32),
            ScrollDelta::Lines(p) => ((p.x * 40.0) as i32, (p.y * 40.0) as i32),
        };
        self.send(HostCommand::Wheel {
            x,
            y,
            dx,
            dy,
            modifiers: modifiers_bits(&event.modifiers, false),
        });
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.platform || keystroke.modifiers.control {
            match keystroke.key.as_str() {
                "l" => {
                    self.focus_address(window, cx);
                    return;
                }
                "r" if !keystroke.modifiers.shift => {
                    self.reload(cx);
                    return;
                }
                "[" => {
                    self.go_back(cx);
                    return;
                }
                "]" => {
                    self.go_forward(cx);
                    return;
                }
                _ => {}
            }
        }
        self.send(HostCommand::Key {
            key: keystroke.key.clone(),
            platform: keystroke.modifiers.platform,
            shift: keystroke.modifiers.shift,
            control: keystroke.modifiers.control,
            modifiers: modifiers_bits(&keystroke.modifiers, false),
            allow_text: self.marked.is_none(),
        });
    }

    fn toolbar_button(
        &self,
        id: &'static str,
        name: &'static str,
        theme: &Theme,
        disabled: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let button = tft_app::ui::icon_button_with_id(
            SharedString::from(format!("browser-{}-{}", self.id, id)),
            SharedString::from(format!("browser-{}-{}", self.id, id)),
            name,
            theme,
        );
        if disabled {
            button.opacity(0.35)
        } else {
            button
        }
    }
}

impl EntityInputHandler for BrowserView {
    fn text_for_range(
        &mut self,
        _range: StdRange<usize>,
        _adjusted: &mut Option<StdRange<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _ignore_focus: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<StdRange<usize>> {
        self.marked.clone()
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked = None;
        self.send(HostCommand::Ime {
            kind: ImeKind::Finish,
            text: String::new(),
            selection: None,
        });
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<StdRange<usize>>,
        text: &str,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.marked = None;
        self.send(HostCommand::Ime {
            kind: ImeKind::Commit,
            text: text.to_string(),
            selection: None,
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<StdRange<usize>>,
        text: &str,
        selection: Option<StdRange<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let len = text.encode_utf16().count();
        self.marked = Some(0..len);
        self.send(HostCommand::Ime {
            kind: ImeKind::Composition,
            text: text.to_string(),
            selection: selection.map(|selection| (selection.start, selection.end)),
        });
    }

    fn bounds_for_range(
        &mut self,
        _range: StdRange<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(Bounds {
            origin: element_bounds.origin,
            size: size(px(2.), px(20.)),
        })
    }

    fn character_index_for_point(
        &mut self,
        _point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for BrowserView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.poll_host(window, cx);
        let theme = cx.global::<Theme>().clone();
        let tokens = &theme.tokens;
        let address = self.address.clone();
        let error = self.state.error.clone();
        let focus = self.focus.clone();
        let entity = cx.entity();
        let toolbar = div()
            .h(px(38.))
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .bg(tokens.background_secondary)
            .border_b_1()
            .border_color(tokens.background_modifier_border)
            .child(
                self.toolbar_button("back", "arrow-left", &theme, !self.state.can_go_back)
                    .on_click(cx.listener(|view, _, _, cx| view.go_back(cx))),
            )
            .child(
                self.toolbar_button("forward", "arrow-right", &theme, !self.state.can_go_forward)
                    .on_click(cx.listener(|view, _, _, cx| view.go_forward(cx))),
            )
            .child(
                self.toolbar_button(
                    "reload",
                    if self.state.loading {
                        "x"
                    } else {
                        "refresh-cw"
                    },
                    &theme,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    if view.state.loading {
                        view.send(HostCommand::Stop);
                    } else {
                        view.reload(cx);
                    }
                })),
            )
            .child(div().flex_1().min_w_0().overflow_hidden().child(address));
        let web = div()
            .id(SharedString::from(format!("browser-web-{}", self.id)))
            .flex_1()
            .min_h_0()
            .relative()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    view.mouse_down(event, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    view.mouse_down(event, window, cx)
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, event: &MouseUpEvent, _, _| view.mouse_up(event)),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|view, event: &MouseUpEvent, _, _| view.mouse_up(event)),
            )
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, _| view.mouse_move(event)))
            .on_scroll_wheel(cx.listener(|view, event: &ScrollWheelEvent, _, _| view.wheel(event)))
            .child(
                canvas(
                    {
                        let entity = entity.clone();
                        move |bounds, window, cx| {
                            entity.update(cx, |view, _cx| {
                                let size_now =
                                    (f32::from(bounds.size.width), f32::from(bounds.size.height));
                                view.bounds = Some(bounds);
                                let scale = window.scale_factor();
                                if size_now != view.last_size || scale != view.scale {
                                    view.last_size = size_now;
                                    view.scale = scale;
                                    view.send(HostCommand::Resize {
                                        width: size_now.0,
                                        height: size_now.1,
                                        scale,
                                    });
                                }
                            });
                            bounds
                        }
                    },
                    move |_, bounds, window, cx| {
                        window.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, entity.clone()),
                            cx,
                        );
                        entity.update(cx, |view, _| view.paint_image(bounds, window));
                    },
                )
                .size_full(),
            )
            .when_some(error, |web, error| {
                web.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(tokens.background_primary)
                        .text_color(tokens.text_muted)
                        .text_size(px(12.))
                        .child(SharedString::from(error)),
                )
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .key_context("Browser")
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                view.key_down(event, window, cx)
            }))
            .bg(tokens.background_primary)
            .text_color(tokens.text_normal)
            .child(toolbar)
            .child(web)
    }
}
