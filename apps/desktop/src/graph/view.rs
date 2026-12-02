//! The graph element: nodes and edges from the cache, force layout off the UI
//! thread, canvas painting with zoom/pan/drag/hover. Settings live in the
//! `.graph` document that opened the view (`graph.json` still seeds a local
//! graph opened from a note).

use super::layout::{Forces, Layout, LayoutOptions};
use super::timelapse;
use crate::text_input::{InputEvent, TextInput};
use crate::theme::Theme;
use crate::workspace::VaultState;
use gpui::{
    actions, canvas, div, fill, point, prelude::*, px, size, App, Bounds, Context, DispatchPhase,
    Entity, EventEmitter, FocusHandle, Focusable, HitboxBehavior, Hsla, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, ScrollWheelEvent,
    SharedString, Subscription, Task, TextAlign, Window,
};
use serde_json::{json, Value};
#[cfg(test)]
use std::collections::hash_map::Entry;
#[cfg(test)]
use std::collections::VecDeque;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tft_formats::config::{GraphColor, GraphColorGroup, GraphConfig};
use tft_graph::{
    build_graph, layout_options, layout_options_for_degrees, node_radius, GraphDocument,
    GraphNodeKind, LocalGraphOptions,
};

/// How long after the last change the panel waits before writing
/// `graph.json`; Obsidian's writes landed about a third of a second after a
/// click.
const SAVE_DELAY: Duration = Duration::from_millis(300);

/// The colours a new group cycles through; Obsidian offers a picker.
const GROUP_COLORS: &[u32] = &[
    0xe93147, 0xec7500, 0xe0ac00, 0x08b94e, 0x00bfbc, 0x086dff, 0x7852ee, 0xd53984,
];

/// The panel's sections, by the `collapse-*` key each keeps in `graph.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Filters,
    Groups,
    Display,
    Forces,
}

impl Section {
    const ALL: [Section; 4] = [
        Section::Filters,
        Section::Groups,
        Section::Display,
        Section::Forces,
    ];

    fn key(self) -> &'static str {
        match self {
            Section::Filters => "collapse-filter",
            Section::Groups => "collapse-color-groups",
            Section::Display => "collapse-display",
            Section::Forces => "collapse-forces",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Section::Filters => "Filters",
            Section::Groups => "Groups",
            Section::Display => "Display",
            Section::Forces => "Forces",
        }
    }
}

/// The panel's sliders: each owns one `graph.json` number, bar `Depth`,
/// which owns the local graph's `localJumps` (see [`LocalOptions`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slider {
    Depth,
    TextFade,
    NodeSize,
    LineSize,
    Center,
    Repel,
    Link,
    LinkDistance,
}

impl Slider {
    fn label(self) -> &'static str {
        match self {
            Slider::Depth => "Depth",
            Slider::TextFade => "Text fade threshold",
            Slider::NodeSize => "Node size",
            Slider::LineSize => "Link thickness",
            Slider::Center => "Center force",
            Slider::Repel => "Repel force",
            Slider::Link => "Link force",
            Slider::LinkDistance => "Link distance",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Slider::Depth => "localJumps",
            Slider::TextFade => "textFadeMultiplier",
            Slider::NodeSize => "nodeSizeMultiplier",
            Slider::LineSize => "lineSizeMultiplier",
            Slider::Center => "centerStrength",
            Slider::Repel => "repelStrength",
            Slider::Link => "linkStrength",
            Slider::LinkDistance => "linkDistance",
        }
    }

    /// Minimum, maximum and step, as Obsidian's range inputs have them.
    /// The probe that recorded the others did not read Depth's; 1 to 5 is
    /// from memory of the control, not observed.
    fn range(self) -> (f32, f32, f32) {
        match self {
            Slider::Depth => (1.0, 5.0, 1.0),
            Slider::TextFade => (-3.0, 3.0, 0.1),
            Slider::NodeSize => (0.1, 5.0, 0.1),
            Slider::LineSize => (0.1, 5.0, 0.1),
            Slider::Center => (0.0, 1.0, 0.01),
            Slider::Repel => (0.0, 20.0, 0.1),
            Slider::Link => (0.0, 1.0, 0.01),
            Slider::LinkDistance => (30.0, 500.0, 1.0),
        }
    }

    fn is_force(self) -> bool {
        matches!(
            self,
            Slider::Center | Slider::Repel | Slider::Link | Slider::LinkDistance
        )
    }

    /// The slider lives in the leaf's own options, not in `graph.json`.
    fn is_local(self) -> bool {
        matches!(self, Slider::Depth)
    }

    fn get(self, config: &GraphConfig, local: &LocalOptions) -> f32 {
        let d = Forces::default();
        match self {
            Slider::Depth => local.jumps as f32,
            Slider::TextFade => config.text_fade_multiplier.unwrap_or(0.0),
            Slider::NodeSize => config.node_size_multiplier.unwrap_or(1.0),
            Slider::LineSize => config.line_size_multiplier.unwrap_or(1.0),
            Slider::Center => config.center_strength.unwrap_or(d.center),
            Slider::Repel => config.repel_strength.unwrap_or(d.repel),
            Slider::Link => config.link_strength.unwrap_or(d.link),
            Slider::LinkDistance => config.link_distance.unwrap_or(d.link_distance),
        }
    }

    fn set(self, config: &mut GraphConfig, local: &mut LocalOptions, value: f32) {
        let slot = match self {
            Slider::Depth => {
                local.jumps = value.round().max(1.0) as u32;
                return;
            }
            Slider::TextFade => &mut config.text_fade_multiplier,
            Slider::NodeSize => &mut config.node_size_multiplier,
            Slider::LineSize => &mut config.line_size_multiplier,
            Slider::Center => &mut config.center_strength,
            Slider::Repel => &mut config.repel_strength,
            Slider::Link => &mut config.link_strength,
            Slider::LinkDistance => &mut config.link_distance,
        };
        *slot = Some(value);
    }

    /// The value at fraction `t` of the track, snapped to the step and
    /// rounded so that it serializes the way a hand would write it.
    fn value_at(self, t: f32) -> f32 {
        let (min, max, step) = self.range();
        let raw = min + t.clamp(0.0, 1.0) * (max - min);
        let steps = ((raw - min) / step).round();
        let value = (min + steps * step).clamp(min, max);
        (value * 100.0).round() / 100.0
    }

    /// Where on the track the value sits, 0 to 1.
    fn fraction(self, value: f32) -> f32 {
        let (min, max, _) = self.range();
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    }
}

/// `graph.json` as Obsidian creates it: every key, in its order, with the
/// current values. Used when the file does not exist yet, since a file
/// written from the struct alone would be sparse and ordered differently.
pub(crate) fn full_document(config: &GraphConfig) -> Value {
    config.full_document()
}

/// The config as a value to merge into an existing `graph.json`. The
/// struct skips an empty `colorGroups`, and a merge keeps a key the new
/// value lacks, so the last group removed has to be written as `[]`.
fn merge_document(config: &GraphConfig) -> Value {
    config.merge_document()
}

/// The options "Restore default settings" puts back: everything but the
/// panel's own state (which sections are open, whether it is closed) and
/// the camera.
fn restored_defaults(config: &GraphConfig) -> GraphConfig {
    GraphConfig {
        search: Some(String::new()),
        show_tags: Some(false),
        show_attachments: Some(false),
        hide_unresolved: Some(true),
        show_orphans: Some(true),
        color_groups: Vec::new(),
        show_arrow: Some(false),
        text_fade_multiplier: Some(0.0),
        node_size_multiplier: Some(1.0),
        line_size_multiplier: Some(1.0),
        center_strength: Some(0.518_713_26),
        repel_strength: Some(10.0),
        link_strength: Some(1.0),
        link_distance: Some(250.0),
        scale: config.scale,
        close: config.close,
        extra: config.extra.clone(),
    }
}

actions!(graph, [ZoomIn, ZoomOut, ResetView]);

pub fn bind_keys(cx: &mut App) {
    let ctx = Some("GraphView");
    // Mod: Cmd on macOS, Ctrl elsewhere (see `tft_app::keymap`).
    crate::keymap::bind_mod(cx, ctx, "=", ZoomIn);
    crate::keymap::bind_mod(cx, ctx, "-", ZoomOut);
    crate::keymap::bind_mod(cx, ctx, "0", ResetView);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Note,
    Attachment,
    Unresolved,
    Tag,
}

#[derive(Debug, Clone)]
pub struct Node {
    /// Vault path, link text for unresolved targets, `#tag` for tags.
    pub id: String,
    pub label: SharedString,
    pub kind: NodeKind,
    pub degree: usize,
    pub color: Option<Hsla>,
}

/// The options a `localgraph` leaf keeps in its own state and never in
/// `graph.json`: the Depth slider and the three direction toggles at the top
/// of its Filters section, with the values Obsidian opens a local graph at.
/// TFT writes no `localgraph` leaf, so these last the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalOptions {
    /// `localJumps`: how many hops out from the centre the walk goes.
    pub jumps: u32,
    /// `localBacklinks`, "Incoming links": the walk follows links into a node.
    pub backlinks: bool,
    /// `localForelinks`, "Outgoing links": the walk follows links out of a node.
    pub forelinks: bool,
    /// `localInterlinks`, "Neighbor links": edges between two nodes neither
    /// of which the walk reached through the other are drawn too.
    pub interlinks: bool,
}

impl Default for LocalOptions {
    fn default() -> Self {
        LocalOptions {
            jumps: 1,
            backlinks: true,
            forelinks: true,
            interlinks: false,
        }
    }
}

impl LocalOptions {
    /// The options under the keys the leaf state uses, for the control
    /// socket's state dump.
    fn describe(&self) -> Value {
        json!({
            "localJumps": self.jumps,
            "localBacklinks": self.backlinks,
            "localForelinks": self.forelinks,
            "localInterlinks": self.interlinks,
        })
    }
}

/// Nodes and edges ready for layout, built off the UI thread.
struct Built {
    nodes: Vec<Node>,
    edges: Vec<(u32, u32)>,
    neighbors: Vec<Vec<usize>>,
    /// Radii, edge rest lengths/strengths and collision from the same model
    /// both hosts use.
    layout_options: LayoutOptions,
}

pub enum GraphEvent {
    Open(String),
    /// The pointer came onto a note's or an attachment's node (`Some`) or
    /// off the one it was on, for page preview: the node's path, the box it
    /// anchors to, and the modifiers held.
    Hover(Option<GraphHover>),
}

#[derive(Clone, Debug)]
pub struct GraphHover {
    pub path: String,
    /// A box 20 px tall around the node's centre: Obsidian's popover for a
    /// node hovered at its centre went 20.4 px under it, or with its bottom
    /// 19.8 px over it near the window's foot (`s11`), which is a box of
    /// ±10 px with the usual 10 px gap.
    pub anchor: Bounds<Pixels>,
    pub modifiers: gpui::Modifiers,
}

struct Drag {
    node: Option<usize>,
    start: Point<Pixels>,
    last: Point<Pixels>,
    moved: bool,
}

pub struct GraphView {
    focus_handle: FocusHandle,
    state: Option<Arc<VaultState>>,
    config: GraphConfig,
    /// The `.graph` document on screen; its path and settings are written
    /// back when the panel changes them.
    document: Option<String>,
    /// The document's folder scope; empty is the whole vault.
    scope: String,
    /// The current graph's layout options, kept for restarting the layout
    /// without rebuilding the node list.
    layout_options: LayoutOptions,
    /// The Filters section's search box; its text is `config.search`.
    search: Entity<TextInput>,
    /// One field serves whichever group's query is being edited.
    group_field: Entity<TextInput>,
    editing_group: Option<usize>,
    /// The slider the mouse is holding.
    slider_drag: Option<Slider>,
    /// The debounced `graph.json` write.
    save_task: Option<Task<()>>,
    /// The panel changed something the file does not have yet, so a vault
    /// refresh must not reload the config over it.
    config_dirty: bool,
    _subscriptions: Vec<Subscription>,
    nodes: Arc<Vec<Node>>,
    edges: Arc<Vec<(u32, u32)>>,
    neighbors: Arc<Vec<Vec<usize>>>,
    index: HashMap<String, usize>,
    layout: Arc<Mutex<Layout>>,
    running: bool,
    scale: f32,
    /// Pan in screen pixels from the element center.
    offset: Point<f32>,
    bounds: Bounds<Pixels>,
    hovered: Option<usize>,
    drag: Option<Drag>,
    /// Local graph centered on this path, else the global graph.
    local: Option<String>,
    /// The local graph's own Filters rows; untouched by the global graph.
    local_options: LocalOptions,
    current: Option<String>,
    generation: u64,
    building: bool,
    /// The user zoomed or panned; stop auto-fitting the view.
    user_adjusted: bool,
    /// A zoom read from `graph.json`: the auto-fit then only centers the
    /// layout and leaves the scale alone.
    pinned_scale: Option<f32>,
    /// The `graph.json` scale the camera has already acted on, so that a
    /// refresh does not keep reinstating a zoom the user has reset away from.
    adopted_scale: Option<f32>,
    /// The global graph's camera while a local graph is on screen. Obsidian
    /// keeps the two in separate leaves, each with its own zoom, so switching
    /// back has to find the global one where it was left.
    global_camera: Option<(f32, Option<f32>, bool)>,
    /// The timelapse that is running, if one is.
    timelapse: Option<Timelapse>,
    /// Counts timelapse runs, so a run started over stops the old one's
    /// clock.
    timelapse_run: u64,
}

/// A timelapse in progress: the whole graph it is bringing back, the step
/// each node comes in at, and how many steps are on screen.
struct Timelapse {
    nodes: Arc<Vec<Node>>,
    edges: Arc<Vec<(u32, u32)>>,
    steps: Vec<usize>,
    total: usize,
    shown: usize,
}

impl EventEmitter<GraphEvent> for GraphView {}

impl Focusable for GraphView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl GraphView {
    pub fn new(cx: &mut Context<Self>) -> GraphView {
        let search = cx.new(|cx| TextInput::new("Search files...", cx));
        let group_field = cx.new(|cx| TextInput::new("Enter query...", cx));
        let subscriptions = vec![
            cx.subscribe(&search, |this, input, event: &InputEvent, cx| {
                if let InputEvent::Changed = event {
                    let text = input.read(cx).text().to_string();
                    if this.config.search.as_deref().unwrap_or("") != text {
                        this.config.search = Some(text);
                        this.rebuild(cx);
                        this.schedule_save(cx);
                    }
                }
            }),
            cx.subscribe(
                &group_field,
                |this, _, event: &InputEvent, cx| match event {
                    InputEvent::Submit => this.commit_group(cx),
                    InputEvent::Cancel => {
                        this.editing_group = None;
                        cx.notify();
                    }
                    _ => {}
                },
            ),
        ];
        GraphView {
            focus_handle: cx.focus_handle(),
            state: None,
            config: GraphConfig::default(),
            document: None,
            scope: String::new(),
            layout_options: LayoutOptions::default(),
            search,
            group_field,
            editing_group: None,
            slider_drag: None,
            save_task: None,
            config_dirty: false,
            _subscriptions: subscriptions,
            nodes: Arc::new(Vec::new()),
            edges: Arc::new(Vec::new()),
            neighbors: Arc::new(Vec::new()),
            index: HashMap::new(),
            layout: Arc::new(Mutex::new(Layout::new(0, Vec::new(), Forces::default()))),
            running: false,
            scale: 1.0,
            offset: point(0.0, 0.0),
            bounds: Bounds::default(),
            hovered: None,
            drag: None,
            local: None,
            local_options: LocalOptions::default(),
            current: None,
            generation: 0,
            building: false,
            user_adjusted: false,
            pinned_scale: None,
            adopted_scale: None,
            global_camera: None,
            timelapse: None,
            timelapse_run: 0,
        }
    }

    pub fn set_state(&mut self, state: Arc<VaultState>, cx: &mut Context<Self>) {
        // A change the panel has not written yet outranks the file.
        if !self.config_dirty {
            match self.document.clone() {
                // A graph document is its own settings file; `graph.json`
                // does not get a say over it.
                Some(path) => {
                    if let Ok(text) = std::fs::read_to_string(state.vault().absolute(&path)) {
                        if let Ok(document) = GraphDocument::parse(&text) {
                            self.scope = document.scope;
                            self.load_config(document.config, cx);
                        }
                    }
                }
                None => self.load_config(state.vault().graph_config().unwrap_or_default(), cx),
            }
        }
        // A local graph does not start from `graph.json`: against a file
        // holding `scale: 8` the global graph opened at 7.926 and the local
        // one at 1 (see [[Specification#Observed graph.json write behavior]]).
        if !self.is_local()
            && adopts_saved_scale(self.config.scale, self.adopted_scale, self.user_adjusted)
        {
            self.adopted_scale = self.config.scale;
            self.pinned_scale = saved_pin(self.config.scale);
            if let Some(scale) = self.pinned_scale {
                self.scale = scale;
            }
        }
        self.state = Some(state);
        self.rebuild(cx);
    }

    fn load_config(&mut self, config: GraphConfig, cx: &mut Context<Self>) {
        self.config = config;
        let text = self.config.search.clone().unwrap_or_default();
        self.search.update(cx, |input, cx| {
            if input.text() != text {
                input.set_text(text, cx);
            }
        });
    }

    /// Opens a `.graph` document: its settings become the view's, and the
    /// panel writes them back to the same file.
    pub fn open_document(&mut self, path: String, text: &str, cx: &mut Context<Self>) {
        let document = GraphDocument::parse(text).unwrap_or_else(|err| {
            eprintln!("{path} is not a graph document: {err}");
            GraphDocument::default()
        });
        self.document = Some(path);
        self.scope = document.scope;
        self.load_config(document.config, cx);
        self.local = None;
        self.user_adjusted = false;
        self.adopted_scale = None;
        self.pinned_scale = saved_pin(self.config.scale);
        if let Some(scale) = self.pinned_scale {
            self.scale = scale;
        }
        self.config_dirty = false;
        self.rebuild(cx);
    }

    /// The note to highlight, and to center a local graph on.
    pub fn set_current(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        let changed = self.current != path;
        self.current = path.clone();
        if self.local.is_some() && changed {
            self.local = path;
            // A local graph around another note is a new view: frame it.
            self.user_adjusted = false;
            self.rebuild(cx);
        } else if changed {
            cx.notify();
        }
    }

    pub fn set_local(&mut self, local: bool, cx: &mut Context<Self>) {
        let want = if local { self.current.clone() } else { None };
        let was_local = self.is_local();
        // The camera as the outgoing graph leaves it, read before the switch
        // resets the auto-fit.
        let camera = (self.scale, self.pinned_scale, self.user_adjusted);
        if self.local != want || (local && self.current.is_none()) {
            self.local = want;
            self.user_adjusted = false;
            if local {
                // Opened at 1, centred on the note, whatever zoom the global
                // graph was left at and whatever `graph.json` pins. The
                // global camera is put aside rather than thrown away.
                if !was_local {
                    self.global_camera = Some(camera);
                }
                self.pinned_scale = Some(1.0);
                self.scale = 1.0;
            } else if let Some((scale, pinned, adjusted)) = self.global_camera.take() {
                // Back to the global graph, where its own zoom was left.
                self.scale = scale;
                self.pinned_scale = pinned;
                self.user_adjusted = adjusted;
            }
            self.rebuild(cx);
        }
    }

    pub fn is_local(&self) -> bool {
        self.local.is_some()
    }

    /// What the graph is showing, for the control socket's state dump. The
    /// offset is the pan in screen pixels from the element centre, and
    /// `hovered` the label under the pointer, which is the only node the
    /// view names on screen.
    pub fn describe(&self) -> Value {
        let world = {
            let layout = self.layout.lock().unwrap_or_else(|e| e.into_inner());
            let (x0, y0, x1, y1) = layout.bounds();
            (x0, y0, x1, y1)
        };
        json!({
            "local": self.is_local(),
            "local_options": self.local_options.describe(),
            "nodes": self.nodes.len(),
            "document": self.document,
            "scope": self.scope,
            "layout_bounds": world,
            "timelapse": self.timelapse.as_ref().map(|t| json!({
                "step": t.shown,
                "steps": t.total,
                "shown": self.nodes.iter().map(|n| n.label.clone()).collect::<Vec<_>>(),
            })),
            "scale": self.scale,
            "offset": [self.offset.x, self.offset.y],
            "hovered": self
                .hovered
                .and_then(|ix| self.nodes.get(ix))
                .map(|node| node.label.clone()),
            "controls": {
                "open": !self.config.close.unwrap_or(false),
                "sections": Section::ALL
                    .iter()
                    .filter(|s| !self.section_collapsed(**s))
                    .map(|s| s.label())
                    .collect::<Vec<_>>(),
                "editing_group": self.editing_group,
                "slider_drag": self.slider_drag.map(Slider::key),
                "unsaved": self.config_dirty,
            },
            "config": serde_json::to_value(&self.config).unwrap_or(Value::Null),
        })
    }

    fn forces(&self) -> Forces {
        forces_for(&self.config)
    }

    /// Rebuilds nodes and edges from the cache on the background executor,
    /// then restarts the simulation.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.state.clone() else {
            return;
        };
        self.generation += 1;
        let generation = self.generation;
        let config = self.config.clone();
        let scope = self.scope.clone();
        let local = self.local.clone();
        let local_options = self.local_options;
        self.building = true;
        cx.spawn(async move |this, cx| {
            let built = cx
                .background_executor()
                .spawn(async move {
                    build(
                        &state,
                        &config,
                        Some(scope.as_str()),
                        local.as_deref(),
                        &local_options,
                    )
                })
                .await;
            this.update(cx, |view, cx| {
                if view.generation != generation {
                    return;
                }
                view.building = false;
                // The vault changed under a timelapse: the new graph is
                // shown whole.
                view.timelapse = None;
                view.apply(built, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn apply(&mut self, built: Built, cx: &mut Context<Self>) {
        // Keep positions of nodes that survive the rebuild.
        let old: HashMap<String, (f32, f32)> = {
            let layout = self.layout.lock().unwrap_or_else(|e| e.into_inner());
            self.nodes
                .iter()
                .enumerate()
                .filter_map(|(i, n)| layout.bodies.get(i).map(|b| (n.id.clone(), (b.x, b.y))))
                .collect()
        };
        self.layout_options = built.layout_options.clone();
        let mut layout = Layout::configured(
            built.nodes.len(),
            built.edges.clone(),
            self.forces(),
            built.layout_options,
        );
        for (i, node) in built.nodes.iter().enumerate() {
            layout.bodies[i].mass = 1.0 + (node.degree as f32).sqrt() * 0.5;
            if let Some((x, y)) = old.get(&node.id) {
                layout.bodies[i].x = *x;
                layout.bodies[i].y = *y;
            } else if let Some((x, y)) = built.neighbors[i]
                .iter()
                .find_map(|&n| old.get(&built.nodes[n].id))
            {
                // A node new to the graph starts beside a neighbour that
                // was already placed, rather than at the spiral's centre:
                // a timelapse's next node joins the layout where its
                // links are.
                let angle = i as f32 * 2.399_963;
                layout.bodies[i].x = x + 30.0 * angle.cos();
                layout.bodies[i].y = y + 30.0 * angle.sin();
            }
        }
        self.index = built
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.clone(), i))
            .collect();
        self.nodes = Arc::new(built.nodes);
        self.edges = Arc::new(built.edges);
        self.neighbors = Arc::new(built.neighbors);
        self.hovered = None;
        self.layout = Arc::new(Mutex::new(layout));
        // The loop over the old layout breaks on its next tick, when it sees
        // the swap; clearing the flag here is what lets the new layout get a
        // loop of its own, instead of inheriting a `running` that is already
        // nobody's.
        self.running = false;
        self.start_simulation(cx);
        cx.notify();
    }

    /// Scales and centers the view on the whole layout.
    fn fit(&mut self) {
        let world = self
            .layout
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .bounds();
        let w = f32::from(self.bounds.size.width);
        let h = f32::from(self.bounds.size.height);
        if let Some((scale, offset)) = frame(w, h, world, self.pinned_scale) {
            self.scale = scale;
            self.offset = offset;
        }
    }

    fn start_simulation(&mut self, cx: &mut Context<Self>) {
        if self.running {
            return;
        }
        self.running = true;
        let layout = self.layout.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let shared = layout.clone();
                let settled = cx
                    .background_executor()
                    .spawn(async move {
                        let mut l = shared.lock().unwrap_or_else(|e| e.into_inner());
                        for _ in 0..2 {
                            l.step();
                        }
                        l.is_settled()
                    })
                    .await;
                let alive = this
                    .update(cx, |view, cx| {
                        if !view.user_adjusted && view.drag.is_none() {
                            view.fit();
                        }
                        cx.notify();
                        // A rebuild swapped the layout: this loop is stale.
                        Arc::ptr_eq(&view.layout, &layout)
                    })
                    .unwrap_or(false);
                if !alive {
                    break;
                }
                if settled {
                    this.update(cx, |view, _| view.running = false).ok();
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
            }
        })
        .detach();
    }

    fn reheat(&mut self, cx: &mut Context<Self>) {
        self.layout
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reheat();
        self.start_simulation(cx);
    }

    // ----- geometry --------------------------------------------------------------

    fn center(&self) -> Point<f32> {
        point(
            f32::from(self.bounds.origin.x + self.bounds.size.width / 2.) + self.offset.x,
            f32::from(self.bounds.origin.y + self.bounds.size.height / 2.) + self.offset.y,
        )
    }

    fn to_screen(&self, x: f32, y: f32) -> Point<Pixels> {
        let c = self.center();
        point(px(c.x + x * self.scale), px(c.y + y * self.scale))
    }

    fn to_world(&self, p: Point<Pixels>) -> (f32, f32) {
        let c = self.center();
        (
            (f32::from(p.x) - c.x) / self.scale,
            (f32::from(p.y) - c.y) / self.scale,
        )
    }

    fn node_radius(&self, node: &Node) -> f32 {
        node_radius(node.degree, self.config.node_size_multiplier.unwrap_or(1.0))
    }

    /// Zoom level from which labels show: later for bigger graphs, as
    /// `textFadeMultiplier` shifts it.
    fn label_threshold(&self) -> f32 {
        let n = self.nodes.len().max(1) as f32;
        let fade = self.config.text_fade_multiplier.unwrap_or(0.0);
        // A positive Text fade threshold brings labels in sooner, the way
        // Obsidian's slider reads; a negative one holds them back.
        (0.4 + (n / 300.0).ln().max(0.0) * 0.5 - fade * 0.5).max(0.05)
    }

    fn hit_test(&self, p: Point<Pixels>) -> Option<usize> {
        let layout = self.layout.lock().unwrap_or_else(|e| e.into_inner());
        let (wx, wy) = self.to_world(p);
        let mut best: Option<(usize, f32)> = None;
        for (i, b) in layout.bodies.iter().enumerate() {
            let r = (self.node_radius(&self.nodes[i]) + 4.0) / self.scale.max(0.01);
            let d2 = (b.x - wx).powi(2) + (b.y - wy).powi(2);
            if d2 <= r * r && best.is_none_or(|(_, bd)| d2 < bd) {
                best = Some((i, d2));
            }
        }
        best.map(|(i, _)| i)
    }

    fn zoom_at(&mut self, factor: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.user_adjusted = true;
        let (wx, wy) = self.to_world(at);
        self.scale = (self.scale * factor).clamp(0.05, 8.0);
        // Keep the world point under the cursor fixed.
        let c = self.center();
        let target = self.to_screen(wx, wy);
        self.offset.x += f32::from(at.x) - f32::from(target.x);
        self.offset.y += f32::from(at.y) - f32::from(target.y);
        let _ = c;
        cx.notify();
    }

    fn zoom_in(&mut self, _: &ZoomIn, _: &mut Window, cx: &mut Context<Self>) {
        let at = self.bounds.center();
        self.zoom_at(1.25, at, cx);
    }

    fn zoom_out(&mut self, _: &ZoomOut, _: &mut Window, cx: &mut Context<Self>) {
        let at = self.bounds.center();
        self.zoom_at(0.8, at, cx);
    }

    fn reset_view(&mut self, _: &ResetView, _: &mut Window, cx: &mut Context<Self>) {
        self.user_adjusted = false;
        // Fit to the window is what the command promises, so a zoom carried
        // over from graph.json gives way to it. Counting that zoom as adopted
        // is what makes the reset last: the vault refresh behind the next
        // note saved or created would otherwise pin the camera right back.
        self.pinned_scale = None;
        self.adopted_scale = self.config.scale;
        self.fit();
        cx.notify();
    }

    // ----- mouse -----------------------------------------------------------------

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        let node = self.hit_test(event.position);
        if let Some(ix) = node {
            if let Some(b) = self
                .layout
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .bodies
                .get_mut(ix)
            {
                b.pinned = true;
            }
        }
        self.drag = Some(Drag {
            node,
            start: event.position,
            last: event.position,
            moved: false,
        });
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some(drag) = &mut self.drag {
            let dx = event.position.x - drag.last.x;
            let dy = event.position.y - drag.last.y;
            drag.last = event.position;
            let far = (event.position.x - drag.start.x).abs() > px(3.)
                || (event.position.y - drag.start.y).abs() > px(3.);
            if far {
                drag.moved = true;
            }
            match drag.node {
                Some(ix) => {
                    let (wx, wy) = self.to_world(event.position);
                    if let Some(b) = self
                        .layout
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .bodies
                        .get_mut(ix)
                    {
                        b.x = wx;
                        b.y = wy;
                    }
                    self.reheat(cx);
                }
                None => {
                    self.user_adjusted = true;
                    self.offset.x += f32::from(dx);
                    self.offset.y += f32::from(dy);
                }
            }
            cx.notify();
        } else {
            let hit = self.hit_test(event.position);
            if hit != self.hovered {
                self.hovered = hit;
                self.report_hover(event.modifiers, cx);
                cx.notify();
            }
        }
    }

    /// Tells the workspace which node page preview would show, if any.
    fn report_hover(&self, modifiers: gpui::Modifiers, cx: &mut Context<Self>) {
        let hover = self.hovered.and_then(|ix| {
            let node = self.nodes.get(ix)?;
            if !matches!(node.kind, NodeKind::Note | NodeKind::Attachment) {
                return None;
            }
            let (x, y) = {
                let layout = self.layout.lock().unwrap_or_else(|e| e.into_inner());
                let body = layout.bodies.get(ix)?;
                (body.x, body.y)
            };
            let centre = self.to_screen(x, y);
            Some(GraphHover {
                path: node.id.clone(),
                anchor: Bounds::new(centre - point(px(0.), px(10.)), size(px(1.), px(20.))),
                modifiers,
            })
        });
        cx.emit(GraphEvent::Hover(hover));
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        if let Some(ix) = drag.node {
            if let Some(b) = self
                .layout
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .bodies
                .get_mut(ix)
            {
                b.pinned = false;
            }
            if !drag.moved && event.button == MouseButton::Left {
                if let Some(node) = self.nodes.get(ix) {
                    if matches!(node.kind, NodeKind::Note | NodeKind::Attachment) {
                        cx.emit(GraphEvent::Open(node.id.clone()));
                    }
                }
            }
        }
        cx.notify();
    }

    fn scroll(&mut self, event: &ScrollWheelEvent, line_height: Pixels, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(line_height);
        self.zoom_at(wheel_zoom_factor(f32::from(delta.y)), event.position, cx);
    }

    fn toggle_local(&mut self, cx: &mut Context<Self>) {
        let local = !self.is_local();
        self.set_local(local, cx);
    }

    // ----- the controls panel ----------------------------------------------------

    fn section_collapsed(&self, section: Section) -> bool {
        self.config
            .extra
            .get(section.key())
            .and_then(Value::as_bool)
            .unwrap_or(true)
    }

    /// A click on a section header: Obsidian writes the `collapse-*` key.
    fn toggle_section(&mut self, section: Section, cx: &mut Context<Self>) {
        let now = !self.section_collapsed(section);
        self.config
            .extra
            .insert(section.key().to_string(), json!(now));
        self.schedule_save(cx);
        cx.notify();
    }

    /// One of the Filters toggles, or Display's Arrows: the key, flipped.
    /// The local graph's three direction toggles flip its own options and
    /// write nothing, the way Obsidian keeps them out of `graph.json`.
    fn toggle_flag(&mut self, key: &str, cx: &mut Context<Self>) {
        let local_slot = match key {
            "localBacklinks" => Some(&mut self.local_options.backlinks),
            "localForelinks" => Some(&mut self.local_options.forelinks),
            "localInterlinks" => Some(&mut self.local_options.interlinks),
            _ => None,
        };
        if let Some(slot) = local_slot {
            *slot = !*slot;
            self.rebuild(cx);
            cx.notify();
            return;
        }
        let (slot, default): (&mut Option<bool>, bool) = match key {
            "showTags" => (&mut self.config.show_tags, false),
            "showAttachments" => (&mut self.config.show_attachments, false),
            "showOrphans" => (&mut self.config.show_orphans, true),
            "showArrow" => (&mut self.config.show_arrow, false),
            _ => return,
        };
        let now = !slot.unwrap_or(default);
        *slot = Some(now);
        if key != "showArrow" {
            self.rebuild(cx);
        }
        self.schedule_save(cx);
        cx.notify();
    }

    /// The mouse at `x` on a slider's track.
    fn slide_to(
        &mut self,
        slider: Slider,
        track: Bounds<Pixels>,
        x: Pixels,
        cx: &mut Context<Self>,
    ) {
        let width = f32::from(track.size.width).max(1.0);
        let t = (f32::from(x) - f32::from(track.left())) / width;
        let value = slider.value_at(t);
        if slider.get(&self.config, &self.local_options) == value {
            return;
        }
        slider.set(&mut self.config, &mut self.local_options, value);
        if slider.is_local() {
            // Depth changes which nodes there are, and belongs to no file.
            self.rebuild(cx);
            cx.notify();
            return;
        }
        self.config_dirty = true;
        if slider.is_force() {
            self.apply_forces(cx);
        }
        cx.notify();
    }

    /// Gives the running layout the forces the config now names.
    fn apply_forces(&mut self, cx: &mut Context<Self>) {
        let forces = self.forces();
        self.layout.lock().unwrap_or_else(|e| e.into_inner()).forces = forces;
        self.reheat(cx);
    }

    fn set_closed(&mut self, closed: bool, cx: &mut Context<Self>) {
        self.config.close = Some(closed);
        self.schedule_save(cx);
        cx.notify();
    }

    /// "Restore default settings".
    fn restore_defaults(&mut self, cx: &mut Context<Self>) {
        self.config = restored_defaults(&self.config);
        self.local_options = LocalOptions::default();
        self.editing_group = None;
        self.search.update(cx, |input, cx| input.set_text("", cx));
        self.rebuild(cx);
        self.apply_forces(cx);
        self.schedule_save(cx);
    }

    /// `graph:animate`, "Start graph timelapse animation": the graph
    /// empties and its nodes come back a step at a time, files in the order
    /// of their creation time ([`timelapse::schedule`]). Asked again
    /// mid-way, it starts over from one node. A local graph has none.
    pub fn animate(&mut self, cx: &mut Context<Self>) {
        if self.is_local() {
            return;
        }
        let (nodes, edges) = match &self.timelapse {
            Some(t) => (t.nodes.clone(), t.edges.clone()),
            None => (self.nodes.clone(), self.edges.clone()),
        };
        let ctimes: HashMap<String, u64> = self
            .state
            .as_ref()
            .map(|state| {
                state
                    .vault()
                    .files()
                    .iter()
                    .map(|f| (f.path.clone(), f.ctime))
                    .collect()
            })
            .unwrap_or_default();
        let times: Vec<Option<u64>> = nodes
            .iter()
            .map(|n| match n.kind {
                NodeKind::Note | NodeKind::Attachment => {
                    Some(ctimes.get(n.id.as_str()).copied().unwrap_or(0))
                }
                NodeKind::Unresolved | NodeKind::Tag => None,
            })
            .collect();
        let ids: Vec<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
        let (steps, total) = timelapse::schedule(&times, &ids, &edges);
        self.timelapse_run += 1;
        let run = self.timelapse_run;
        self.timelapse = Some(Timelapse {
            nodes,
            edges,
            steps,
            total,
            shown: 0,
        });
        // From nothing: the first node starts at the centre.
        self.nodes = Arc::new(Vec::new());
        self.user_adjusted = false;
        self.show_steps(1, cx);
        let started = std::time::Instant::now();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(timelapse::STEP).await;
            let going = this
                .update(cx, |view, cx| {
                    if view.timelapse_run != run || view.timelapse.is_none() {
                        return false;
                    }
                    view.show_steps(timelapse::shown_at(started.elapsed()), cx);
                    view.timelapse.is_some()
                })
                .unwrap_or(false);
            if !going {
                break;
            }
        })
        .detach();
    }

    /// Puts the timelapse's first `shown` steps on screen; with every step
    /// shown the run is over and the graph is whole again.
    fn show_steps(&mut self, shown: usize, cx: &mut Context<Self>) {
        let Some(t) = &mut self.timelapse else {
            return;
        };
        let shown = shown.min(t.total);
        if shown == t.shown {
            return;
        }
        t.shown = shown;
        let keep: HashSet<usize> = (0..t.nodes.len()).filter(|&i| t.steps[i] < shown).collect();
        let built = finish((*t.nodes).clone(), (*t.edges).clone(), Some(keep), true);
        if shown >= t.total {
            self.timelapse = None;
        }
        self.apply(built, cx);
    }

    /// The open panel's ▶, TFT's own: the layout again from its first
    /// positions, so the graph can be watched settling. Obsidian's open
    /// panel has no such button; its timelapse button shows only while the
    /// panel is closed, and is [`Self::animate`].
    fn restart_layout(&mut self, cx: &mut Context<Self>) {
        let mut layout = Layout::configured(
            self.nodes.len(),
            (*self.edges).clone(),
            self.forces(),
            self.layout_options.clone(),
        );
        for (i, node) in self.nodes.iter().enumerate() {
            layout.bodies[i].mass = 1.0 + (node.degree as f32).sqrt() * 0.5;
        }
        self.layout = Arc::new(Mutex::new(layout));
        self.running = false;
        self.user_adjusted = false;
        self.start_simulation(cx);
        cx.notify();
    }

    fn add_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ix = self.config.color_groups.len();
        let rgb = GROUP_COLORS[ix % GROUP_COLORS.len()];
        self.config.color_groups.push(GraphColorGroup {
            query: String::new(),
            color: GraphColor { a: 1.0, rgb },
            extra: Default::default(),
        });
        self.schedule_save(cx);
        self.start_edit_group(ix, window, cx);
    }

    fn remove_group(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix < self.config.color_groups.len() {
            self.config.color_groups.remove(ix);
            self.editing_group = None;
            self.rebuild(cx);
            self.schedule_save(cx);
        }
    }

    /// The swatch: the next colour of the cycle.
    fn cycle_group_color(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(group) = self.config.color_groups.get_mut(ix) else {
            return;
        };
        let at = GROUP_COLORS
            .iter()
            .position(|c| *c == group.color.rgb)
            .map(|p| (p + 1) % GROUP_COLORS.len())
            .unwrap_or(0);
        group.color.rgb = GROUP_COLORS[at];
        self.rebuild(cx);
        self.schedule_save(cx);
    }

    fn start_edit_group(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(query) = self.config.color_groups.get(ix).map(|g| g.query.clone()) else {
            return;
        };
        self.editing_group = Some(ix);
        self.group_field.update(cx, |input, cx| {
            input.set_text(query, cx);
            input.select_all(cx);
        });
        window.focus(&self.group_field.focus_handle(cx), cx);
        cx.notify();
    }

    fn commit_group(&mut self, cx: &mut Context<Self>) {
        let Some(ix) = self.editing_group.take() else {
            return;
        };
        let text = self.group_field.read(cx).text().to_string();
        if let Some(group) = self.config.color_groups.get_mut(ix) {
            if group.query != text {
                group.query = text;
                self.rebuild(cx);
                self.schedule_save(cx);
            }
        }
        cx.notify();
    }

    /// Writes `graph.json` a beat after the last change, so a slider drag
    /// is one write rather than one per pixel.
    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self.config_dirty = true;
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            this.update(cx, |view, _| view.save_now()).ok();
        }));
    }

    /// The write itself. A graph document is written whole, scope included.
    /// Without one (a local graph from a note) the vault's `graph.json` gets
    /// the changed keys merged in, so the numbers Obsidian wrote keep their
    /// digits.
    fn save_now(&mut self) {
        self.save_task = None;
        let Some(state) = self.state.clone() else {
            return;
        };
        let vault = state.vault();
        let result = if let Some(path) = self.document.clone() {
            let document = GraphDocument {
                scope: self.scope.clone(),
                config: self.config.clone(),
            };
            vault.write_bytes(&path, document.to_json().as_bytes())
        } else {
            let path = vault.absolute(&format!("{}/graph.json", vault.config_dir()));
            if path.is_file() {
                vault.write_config("graph.json", &merge_document(&self.config))
            } else {
                vault.replace_config("graph.json", &full_document(&self.config))
            }
        };
        match result {
            Ok(()) => self.config_dirty = false,
            Err(err) => eprintln!("graph settings could not be written: {err}"),
        }
    }

    // ----- panel elements --------------------------------------------------------

    fn pill(on: bool, theme: &Theme) -> gpui::Div {
        div()
            .relative()
            .flex_shrink_0()
            .w(px(30.))
            .h(px(16.))
            .rounded_full()
            // `.checkbox-container`, as in Settings: the border-hover grey
            // off, the interactive accent on, a white thumb (probe of
            // 2026-11-04, `theme-plugins.mjs`).
            .bg(if on {
                theme.tokens.interactive_accent
            } else {
                theme.tokens.background_modifier_border_hover
            })
            .child(
                div()
                    .absolute()
                    .top(px(2.))
                    .left(px(if on { 16. } else { 2. }))
                    .w(px(12.))
                    .h(px(12.))
                    .rounded_full()
                    .bg(theme.tokens.toggle_thumb_color),
            )
    }

    fn flag_row(
        &self,
        label: &'static str,
        key: &'static str,
        on: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(SharedString::from(format!("graph-flag-{key}")))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2()
            .py(px(3.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_flag(key, cx)))
            .child(
                div()
                    .text_color(theme.tokens.setting_item_name_color)
                    .child(label),
            )
            .child(Self::pill(on, theme))
    }

    /// The graph document's folder scope: the whole vault, or one of the
    /// top-level folders the file tree isolates notes by. Folders filter the
    /// graph; they do not shape its layout.
    fn scope_row(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::AnyElement {
        if self.document.is_none() || self.local.is_some() {
            return div().into_any_element();
        }
        let mut folders: Vec<String> = Vec::new();
        if let Some(state) = &self.state {
            folders.extend(
                state
                    .vault()
                    .folders()
                    .iter()
                    .filter(|folder| !folder.contains('/'))
                    .cloned(),
            );
        }
        let mut chips = div().flex().flex_row().flex_wrap().gap_1();
        for scope in std::iter::once(String::new()).chain(folders) {
            let label = if scope.is_empty() {
                "Vault".to_string()
            } else {
                scope.clone()
            };
            let active = scope == self.scope;
            let id = format!(
                "graph-scope-{}",
                if scope.is_empty() {
                    "vault"
                } else {
                    scope.as_str()
                }
            );
            chips = chips.child(
                div()
                    .id(SharedString::from(id))
                    .px_1()
                    .py(px(1.))
                    .rounded_sm()
                    .cursor_pointer()
                    .when(active, |cell| cell.bg(theme.tokens.interactive_normal))
                    .text_color(if active {
                        theme.tokens.text_normal
                    } else {
                        theme.tokens.text_muted
                    })
                    .hover(|cell| cell.bg(theme.tokens.interactive_hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_scope(scope.clone(), cx)))
                    .child(label),
            );
        }
        div()
            .id("graph-scope")
            .flex()
            .flex_col()
            .gap_1()
            .px_2()
            .py(px(3.))
            .child(
                div()
                    .text_color(theme.tokens.setting_item_name_color)
                    .child("Folder"),
            )
            .child(chips)
            .into_any_element()
    }

    fn set_scope(&mut self, scope: String, cx: &mut Context<Self>) {
        if self.scope == scope {
            return;
        }
        self.scope = scope;
        self.config_dirty = true;
        self.schedule_save(cx);
        self.rebuild(cx);
    }

    fn slider_row(&self, slider: Slider, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let value = slider.get(&self.config, &self.local_options);
        let t = slider.fraction(value);
        let entity = cx.entity();
        let (track_color, fill_color, knob_color) = (
            theme.tokens.slider_track_background,
            theme.tokens.slider_fill_background,
            theme.tokens.slider_thumb_background,
        );
        let track = canvas(
            move |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, _| {
                let y = bounds.center().y;
                let line = Bounds::new(
                    point(bounds.left(), y - px(2.)),
                    size(bounds.size.width, px(4.)),
                );
                let mut quad = fill(line, track_color);
                quad.corner_radii = gpui::Corners::all(px(2.));
                window.paint_quad(quad);
                let filled = bounds.size.width * t;
                let mut quad = fill(Bounds::new(line.origin, size(filled, px(4.))), fill_color);
                quad.corner_radii = gpui::Corners::all(px(2.));
                window.paint_quad(quad);
                let knob = Bounds::new(
                    point(bounds.left() + filled - px(6.), y - px(6.)),
                    size(px(12.), px(12.)),
                );
                let mut quad = fill(knob, knob_color);
                quad.corner_radii = gpui::Corners::all(px(6.));
                window.paint_quad(quad);

                let e = entity.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        cx.stop_propagation();
                        e.update(cx, |view, cx| {
                            view.slider_drag = Some(slider);
                            view.slide_to(slider, bounds, event.position.x, cx);
                        });
                    }
                });
                let e = entity.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && e.read(cx).slider_drag == Some(slider) {
                        e.update(cx, |view, cx| {
                            view.slide_to(slider, bounds, event.position.x, cx)
                        });
                    }
                });
                let e = entity.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && e.read(cx).slider_drag == Some(slider) {
                        e.update(cx, |view, cx| {
                            view.slider_drag = None;
                            if !slider.is_local() {
                                view.schedule_save(cx);
                            }
                        });
                    }
                });
            },
        )
        .w(px(100.))
        .h(px(16.));
        let shown = if slider.range().2 >= 1.0 {
            format!("{value:.0}")
        } else {
            format!("{value:.2}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2()
            .py(px(3.))
            .child(
                div()
                    .text_color(theme.tokens.setting_item_name_color)
                    .child(slider.label()),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .child(track)
                    .child(
                        div()
                            .w(px(30.))
                            .text_right()
                            .text_color(theme.tokens.text_muted)
                            .child(SharedString::from(shown)),
                    ),
            )
    }

    fn icon_button(
        name: &'static str,
        glyph: &'static str,
        theme: &Theme,
    ) -> gpui::Stateful<gpui::Div> {
        crate::ui::glyph_button(name, glyph, 22., 13., theme)
    }

    fn section(
        &self,
        section: Section,
        body: Vec<gpui::AnyElement>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let collapsed = self.section_collapsed(section);
        div()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(theme.tokens.background_modifier_border)
            .child(
                div()
                    .id(SharedString::from(format!(
                        "graph-section-{}",
                        section.label()
                    )))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py(px(5.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.tokens.nav_item_background_hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_section(section, cx)))
                    .child(
                        div()
                            .w(px(12.))
                            .text_color(theme.tokens.nav_collapse_icon_color)
                            .child(if collapsed { "▸" } else { "▾" }),
                    )
                    .child(
                        div()
                            .text_color(theme.tokens.text_normal)
                            .child(section.label()),
                    ),
            )
            .when(!collapsed, |d| {
                d.child(div().flex().flex_col().pb_1().children(body))
            })
    }

    fn render_controls(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::AnyElement {
        if self.config.close.unwrap_or(false) {
            // `.graph-controls.is-close`: the cog on the view's own ground,
            // its border transparent, and under it in the global graph
            // `mod-animate`, "Start timelapse animation" (`lucide-wand-2`),
            // which Obsidian shows only while the panel is closed.
            let animate = (!self.is_local()).then(|| {
                div()
                    .id("graph-controls-animate-timelapse")
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.tokens.background_modifier_hover))
                    .child(crate::assets::icon("wand-2", 16., theme.tokens.icon_color))
                    .on_click(cx.listener(|this, _, _, cx| this.animate(cx)))
            });
            return div()
                .absolute()
                .top_2()
                .left_2()
                .flex()
                .flex_col()
                .gap_1()
                .occlude()
                .child(
                    Self::icon_button("graph-controls-open", "⚙", theme)
                        .bg(theme.tokens.background_primary)
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .on_click(cx.listener(|this, _, _, cx| this.set_closed(false, cx))),
                )
                .children(animate)
                .into_any_element();
        }
        let c = &self.config;
        let local = self.is_local();
        let mut filters: Vec<gpui::AnyElement> = vec![div()
            .px_2()
            .py(px(3.))
            .child(self.search.clone())
            .into_any_element()];
        // The local graph's panel is the global one plus Depth and the three
        // direction toggles under the search box, and without Orphans, whose
        // key its option set drops (every node it shows hangs off the centre).
        if local {
            let o = &self.local_options;
            filters.extend([
                self.slider_row(Slider::Depth, theme, cx).into_any_element(),
                self.flag_row("Incoming links", "localBacklinks", o.backlinks, theme, cx)
                    .into_any_element(),
                self.flag_row("Outgoing links", "localForelinks", o.forelinks, theme, cx)
                    .into_any_element(),
                self.flag_row("Neighbor links", "localInterlinks", o.interlinks, theme, cx)
                    .into_any_element(),
            ]);
        }
        filters.extend([
            self.flag_row("Tags", "showTags", c.show_tags.unwrap_or(false), theme, cx)
                .into_any_element(),
            self.flag_row(
                "Attachments",
                "showAttachments",
                c.show_attachments.unwrap_or(false),
                theme,
                cx,
            )
            .into_any_element(),
        ]);
        if !local {
            filters.push(
                self.flag_row(
                    "Orphans",
                    "showOrphans",
                    c.show_orphans.unwrap_or(true),
                    theme,
                    cx,
                )
                .into_any_element(),
            );
        }
        let mut groups: Vec<gpui::AnyElement> = c
            .color_groups
            .iter()
            .enumerate()
            .map(|(ix, group)| {
                let mut color: Hsla = gpui::rgb(group.color.rgb).into();
                color.a = group.color.a.clamp(0.0, 1.0);
                let editing = self.editing_group == Some(ix);
                let query: gpui::AnyElement = if editing {
                    self.group_field.clone().into_any_element()
                } else {
                    div()
                        .id(SharedString::from(format!("graph-group-query-{ix}")))
                        .flex_1()
                        .min_w_0()
                        .px_1()
                        .rounded_sm()
                        .cursor_pointer()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_color(if group.query.is_empty() {
                            theme.tokens.text_faint
                        } else {
                            theme.tokens.text_normal
                        })
                        .hover(|s| s.bg(theme.tokens.background_modifier_hover))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.start_edit_group(ix, window, cx)
                        }))
                        .child(SharedString::from(if group.query.is_empty() {
                            "Enter query...".to_string()
                        } else {
                            group.query.clone()
                        }))
                        .into_any_element()
                };
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py(px(2.))
                    .child(
                        div()
                            .id(SharedString::from(format!("graph-group-color-{ix}")))
                            .flex_shrink_0()
                            .w(px(16.))
                            .h(px(16.))
                            .rounded_sm()
                            .cursor_pointer()
                            .bg(color)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.cycle_group_color(ix, cx)),
                            ),
                    )
                    .child(query)
                    .child(
                        Self::icon_button_dyn(format!("graph-group-remove-{ix}"), "×", theme)
                            .on_click(cx.listener(move |this, _, _, cx| this.remove_group(ix, cx))),
                    )
                    .into_any_element()
            })
            .collect();
        groups.push(
            div()
                .px_2()
                .py(px(3.))
                .child(
                    div()
                        .id("graph-group-add")
                        .px_2()
                        .py(px(2.))
                        .rounded_sm()
                        .cursor_pointer()
                        .bg(theme.tokens.interactive_normal)
                        .border_1()
                        .border_color(theme.tokens.background_modifier_border)
                        .text_color(theme.tokens.text_normal)
                        .hover(|s| s.bg(theme.tokens.interactive_hover))
                        .on_click(cx.listener(|this, _, window, cx| this.add_group(window, cx)))
                        .child("New group"),
                )
                .into_any_element(),
        );
        let display: Vec<gpui::AnyElement> = vec![
            self.scope_row(theme, cx),
            self.flag_row(
                "Arrows",
                "showArrow",
                c.show_arrow.unwrap_or(false),
                theme,
                cx,
            )
            .into_any_element(),
            self.slider_row(Slider::TextFade, theme, cx)
                .into_any_element(),
            self.slider_row(Slider::NodeSize, theme, cx)
                .into_any_element(),
            self.slider_row(Slider::LineSize, theme, cx)
                .into_any_element(),
        ];
        let forces: Vec<gpui::AnyElement> = vec![
            self.slider_row(Slider::Center, theme, cx)
                .into_any_element(),
            self.slider_row(Slider::Repel, theme, cx).into_any_element(),
            self.slider_row(Slider::Link, theme, cx).into_any_element(),
            self.slider_row(Slider::LinkDistance, theme, cx)
                .into_any_element(),
        ];
        div()
            .id("graph-controls")
            .occlude()
            .absolute()
            .top_2()
            .left_2()
            .w(px(260.))
            .max_h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            // `.graph-controls`: a menu's ground and border.
            .bg(theme.tokens.menu_background)
            .border_1()
            .border_color(theme.tokens.menu_border_color)
            .rounded_md()
            .text_size(px(12.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap_1()
                    .px_1()
                    .py(px(3.))
                    .child(
                        Self::icon_button("graph-controls-animate", "▶", theme)
                            .on_click(cx.listener(|this, _, _, cx| this.restart_layout(cx))),
                    )
                    .child(
                        Self::icon_button("graph-controls-reset", "↺", theme)
                            .on_click(cx.listener(|this, _, _, cx| this.restore_defaults(cx))),
                    )
                    .child(
                        Self::icon_button("graph-controls-close", "×", theme)
                            .on_click(cx.listener(|this, _, _, cx| this.set_closed(true, cx))),
                    ),
            )
            .child(self.section(Section::Filters, filters, theme, cx))
            .child(self.section(Section::Groups, groups, theme, cx))
            .child(self.section(Section::Display, display, theme, cx))
            .child(self.section(Section::Forces, forces, theme, cx))
            .into_any_element()
    }

    fn icon_button_dyn(
        name: String,
        glyph: &'static str,
        theme: &Theme,
    ) -> gpui::Stateful<gpui::Div> {
        crate::ui::glyph_button(SharedString::from(name), glyph, 18., 13., theme)
    }
}

/// The scale and pan that frame the world rectangle `(x0, y0, x1, y1)` in an
/// element `w` by `h` pixels, or `None` while the element has no size yet. A
/// `pinned` zoom is kept as it is and only the centering is computed.
/// The zoom a `graph.json` `scale` pins the camera to. Obsidian writes
/// `scale: 1` into every graph.json it creates, so only a value away from
/// that default is a zoom the user chose; honoring 1 would pin a big vault at
/// a scale that leaves most of it off screen.
fn saved_pin(saved: Option<f32>) -> Option<f32> {
    saved
        .map(|scale| scale.clamp(0.1, 8.0))
        .filter(|scale| (scale - 1.0).abs() > 0.001)
}

/// The zoom factor a wheel event multiplies the scale by. A wheel-up event,
/// `dy` positive in the same convention that scrolls the editor up, zooms the
/// graph in, like `Ctrl+=` and like Obsidian.
fn wheel_zoom_factor(dy: f32) -> f32 {
    (dy * 0.004).exp()
}

/// Whether a refresh takes its zoom from `graph.json`. The vault refresh runs
/// on every change, so the saved zoom is adopted once — the first refresh
/// that sees that value — and a camera the user has taken over, or reset with
/// `Ctrl+0`, is left alone afterwards. A value that has since changed on disk
/// is a fresh intention and is adopted again.
fn adopts_saved_scale(saved: Option<f32>, adopted: Option<f32>, user_adjusted: bool) -> bool {
    !user_adjusted && saved != adopted
}

fn frame(
    w: f32,
    h: f32,
    (x0, y0, x1, y1): (f32, f32, f32, f32),
    pinned: Option<f32>,
) -> Option<(f32, Point<f32>)> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let bw = (x1 - x0).max(1.0) + 120.0;
    let bh = (y1 - y0).max(1.0) + 120.0;
    let scale = pinned.unwrap_or_else(|| (w / bw).min(h / bh).clamp(0.05, 1.5));
    let cx = (x0 + x1) / 2.0;
    let cy = (y0 + y1) / 2.0;
    Some((scale, point(-cx * scale, -cy * scale)))
}

/// The forces the document's settings ask for.
fn forces_for(config: &GraphConfig) -> Forces {
    let d = Forces::default();
    Forces {
        center: config.center_strength.unwrap_or(d.center),
        repel: config.repel_strength.unwrap_or(d.repel),
        link: config.link_strength.unwrap_or(d.link),
        link_distance: config.link_distance.unwrap_or(d.link_distance),
    }
}

/// Builds the node and edge lists through the shared graph data model.
fn build(
    state: &VaultState,
    config: &GraphConfig,
    scope: Option<&str>,
    local: Option<&str>,
    local_options: &LocalOptions,
) -> Built {
    let cache = state.cache();
    let vault = state.data();
    let excluded = state.excluded();
    let data = build_graph(
        &vault,
        &cache,
        &excluded,
        config,
        // A local graph around a note is already scoped by its centre.
        if local.is_some() { None } else { scope },
        local,
        LocalGraphOptions {
            jumps: local_options.jumps,
            backlinks: local_options.backlinks,
            forelinks: local_options.forelinks,
            interlinks: local_options.interlinks,
        },
    );
    let layout_options = layout_options(
        &data,
        &forces_for(config),
        config.node_size_multiplier.unwrap_or(1.0),
    );
    Built {
        nodes: data
            .nodes
            .into_iter()
            .map(|node| Node {
                id: node.id,
                label: node.label.into(),
                kind: match node.kind {
                    GraphNodeKind::Note => NodeKind::Note,
                    GraphNodeKind::Attachment => NodeKind::Attachment,
                    GraphNodeKind::Unresolved => NodeKind::Unresolved,
                    GraphNodeKind::Tag => NodeKind::Tag,
                },
                degree: node.degree,
                color: node.color.map(|color| {
                    let mut value: Hsla = gpui::rgb(color.rgb).into();
                    value.a = color.a.clamp(0.0, 1.0);
                    value
                }),
            })
            .collect(),
        edges: data.edges,
        neighbors: data.neighbors,
        layout_options,
    }
}

/// The local graph's nodes and edges around `center`, from the directed
/// edge list: `(from, to)` is a link in `from` that points at `to`.
///
/// Nodes come from a breadth-first walk out to `options.jumps` hops, which
/// leaves a node along a link out of it only with Outgoing links on and
/// along a link into it only with Incoming links on; each node keeps the
/// depth it was first reached at.
///
/// Edges: with Neighbor links on, every edge between two kept nodes. With it
/// off, the rule chosen here keeps an edge only between a node at depth d and
/// one at depth d + 1 -- an edge the walk itself could have crossed. That
/// hides the link between two neighbours of the centre (both at depth 1),
/// and at depth 2 the link between two second-hop nodes, while keeping every
/// edge that joins one hop to the next whether or not it was the one that
/// found the node, so a second-hop note linked from two neighbours shows
/// both links. The direction toggles decide which nodes are reached, not
/// which of the edges between reached nodes are drawn: a neighbour's link
/// back into the centre is drawn with Incoming links off. What Obsidian does
/// with the edges of a depth-2 graph is not observed; the depth-1 case, the
/// one the controls are about, is.
#[cfg(test)]
fn local_subgraph(
    edges: &[(u32, u32)],
    center: usize,
    options: &LocalOptions,
) -> (HashSet<usize>, Vec<(u32, u32)>) {
    let mut out: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut inc: HashMap<usize, Vec<usize>> = HashMap::new();
    for &(a, b) in edges {
        out.entry(a as usize).or_default().push(b as usize);
        inc.entry(b as usize).or_default().push(a as usize);
    }
    let mut depth: HashMap<usize, usize> = HashMap::new();
    let mut queue: VecDeque<(usize, usize)> = VecDeque::new();
    depth.insert(center, 0);
    queue.push_back((center, 0));
    while let Some((n, d)) = queue.pop_front() {
        if d >= options.jumps as usize {
            continue;
        }
        let forward = options.forelinks.then(|| out.get(&n)).flatten();
        let backward = options.backlinks.then(|| inc.get(&n)).flatten();
        for &other in forward.into_iter().chain(backward).flatten() {
            if let Entry::Vacant(slot) = depth.entry(other) {
                slot.insert(d + 1);
                queue.push_back((other, d + 1));
            }
        }
    }
    let kept = edges
        .iter()
        .copied()
        .filter(|&(a, b)| {
            let (Some(&da), Some(&db)) = (depth.get(&(a as usize)), depth.get(&(b as usize)))
            else {
                return false;
            };
            options.interlinks || da.abs_diff(db) == 1
        })
        .collect();
    (depth.into_keys().collect(), kept)
}

/// Drops nodes outside `keep` and, unless `show_orphans`, nodes without
/// edges; renumbers edges and counts degrees.
fn finish(
    nodes: Vec<Node>,
    edges: Vec<(u32, u32)>,
    keep: Option<HashSet<usize>>,
    show_orphans: bool,
) -> Built {
    let mut degree = vec![0usize; nodes.len()];
    for &(a, b) in &edges {
        degree[a as usize] += 1;
        degree[b as usize] += 1;
    }
    let mut remap = vec![usize::MAX; nodes.len()];
    let mut out_nodes = Vec::new();
    for (i, mut node) in nodes.into_iter().enumerate() {
        let kept = keep.as_ref().is_none_or(|k| k.contains(&i));
        let orphan = degree[i] == 0;
        if !kept || (orphan && !show_orphans) {
            continue;
        }
        node.degree = degree[i];
        remap[i] = out_nodes.len();
        out_nodes.push(node);
    }
    let mut out_edges = Vec::new();
    let mut neighbors = vec![Vec::new(); out_nodes.len()];
    for (a, b) in edges {
        let (a, b) = (remap[a as usize], remap[b as usize]);
        if a == usize::MAX || b == usize::MAX {
            continue;
        }
        out_edges.push((a as u32, b as u32));
        neighbors[a].push(b);
        neighbors[b].push(a);
    }
    for (i, node) in out_nodes.iter_mut().enumerate() {
        node.degree = neighbors[i].len();
    }
    let degrees: Vec<usize> = out_nodes.iter().map(|node| node.degree).collect();
    let layout_options = layout_options_for_degrees(&degrees, &out_edges, &Forces::default(), 1.0);
    Built {
        nodes: out_nodes,
        edges: out_edges,
        neighbors,
        layout_options,
    }
}

impl Render for GraphView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A simulation can settle before the pane's first paint (a background
        // window, a tab opened while hidden). Once the bounds are known and
        // nobody has zoomed, fit the whole map instead of leaving it at 1×.
        if !self.user_adjusted && !self.running && f32::from(self.bounds.size.width) > 0.0 {
            self.fit();
        }
        // A group field that stopped being drawn while it held the keyboard
        // would leave the keys outside every context; the graph takes them.
        if self.editing_group.is_none() && self.group_field.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }
        let theme = cx.global::<Theme>().clone();
        let entity = cx.entity();
        let paint_entity = entity.clone();
        let node_count = self.nodes.len();
        let edge_count = self.edges.len();
        let local = self.is_local();
        let hovered_label = self
            .hovered
            .and_then(|ix| self.nodes.get(ix))
            .map(|n| n.label.clone());
        let status: SharedString = if self.building {
            "Building graph…".into()
        } else {
            format!("{node_count} nodes, {edge_count} links").into()
        };

        let chip = |label: SharedString, on: bool, theme: &Theme| {
            div()
                .px_2()
                .py_px()
                .rounded_sm()
                .text_size(px(11.))
                .cursor_pointer()
                .bg(if on {
                    theme.tokens.background_modifier_hover
                } else {
                    theme.tokens.background_secondary
                })
                .text_color(if on {
                    theme.tokens.text_normal
                } else {
                    theme.tokens.text_muted
                })
                .border_1()
                .border_color(theme.tokens.background_modifier_border)
                .child(label)
        };

        div()
            .key_context("GraphView")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::reset_view))
            .relative()
            .size_full()
            .bg(theme.tokens.background_primary)
            .child(
                canvas(
                    move |bounds, window, cx| {
                        entity.update(cx, |view, _| {
                            let sized =
                                view.bounds.size.width > px(0.) && view.bounds.size.height > px(0.);
                            view.bounds = bounds;
                            // fit() does nothing until the element has a size,
                            // so a layout that settles before the first paint
                            // would never be framed at all.
                            if !sized && !view.user_adjusted {
                                view.fit();
                            }
                        });
                        // The controls panel occludes: a press on one of its
                        // sliders must not also pan the graph underneath.
                        window.insert_hitbox(bounds, HitboxBehavior::Normal)
                    },
                    move |bounds, hitbox, window, cx| {
                        let theme = cx.global::<Theme>().clone();
                        let line_height = window.line_height();
                        let (
                            nodes,
                            edges,
                            positions,
                            radii,
                            boundary,
                            hovered,
                            current_ix,
                            highlight,
                            scale,
                            line_mult,
                            label_from,
                            arrows,
                        ) = {
                            let view = paint_entity.read(cx);
                            let layout = view.layout.lock().unwrap_or_else(|e| e.into_inner());
                            let positions: Vec<Point<Pixels>> = layout
                                .bodies
                                .iter()
                                .map(|b| view.to_screen(b.x, b.y))
                                .collect();
                            let radii: Vec<f32> =
                                view.nodes.iter().map(|n| view.node_radius(n)).collect();
                            let boundary = layout
                                .boundary
                                .map(|(x, y, r)| (view.to_screen(x, y), r * view.scale));
                            let hovered = view.hovered;
                            let current_ix = view
                                .current
                                .as_ref()
                                .and_then(|c| view.index.get(c))
                                .copied();
                            let highlight: HashSet<usize> = match hovered {
                                Some(h) => {
                                    let mut s: HashSet<usize> = view
                                        .neighbors
                                        .get(h)
                                        .cloned()
                                        .unwrap_or_default()
                                        .into_iter()
                                        .collect();
                                    s.insert(h);
                                    s
                                }
                                None => HashSet::new(),
                            };
                            (
                                view.nodes.clone(),
                                view.edges.clone(),
                                positions,
                                radii,
                                boundary,
                                hovered,
                                current_ix,
                                highlight,
                                view.scale,
                                view.config.line_size_multiplier.unwrap_or(1.0),
                                view.label_threshold(),
                                view.config.show_arrow.unwrap_or(false),
                            )
                        };
                        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                            // Obsidian's `.graph-view.color-line` is
                            // `--graph-line`, opaque; `.color-arrow` is
                            // `--text-normal` at half opacity. Both fade
                            // while a node is hovered.
                            let fade = if hovered.is_some() { 0.4 } else { 1.0 };
                            let mut edge_color = theme.tokens.graph_line;
                            edge_color.a *= fade;
                            let mut head_color = theme.tokens.text_normal;
                            head_color.a *= 0.5 * fade;
                            // Each plain edge fades from its source end to
                            // its target, so direction reads even when the
                            // arrowheads are off. A graph too large for one
                            // primitive per edge keeps the flat stroke.
                            let gradient_edges = edges.len() <= 4000;
                            let mut plain = PathBuilder::stroke(px(1.0 * line_mult));
                            let mut bright = PathBuilder::stroke(px(1.5 * line_mult));
                            // Arrowheads, filled, at the target end of each
                            // edge just outside the node.
                            let mut plain_heads = PathBuilder::fill();
                            let mut bright_heads = PathBuilder::fill();
                            let mut any_plain = false;
                            let mut any_plain_heads = false;
                            let mut any_bright = false;
                            let mut any_bright_heads = false;
                            let node_scale = scale.clamp(0.35, 1.6);
                            for &(a, b) in edges.iter() {
                                let (pa, pb) = (positions[a as usize], positions[b as usize]);
                                if !bounds.contains(&pa) && !bounds.contains(&pb) {
                                    continue;
                                }
                                let on = hovered.is_some()
                                    && highlight.contains(&(a as usize))
                                    && highlight.contains(&(b as usize));
                                if on && gradient_edges {
                                    // The hovered node's edges keep the
                                    // accent colour, fading in toward the
                                    // target like the rest.
                                    let mut line = PathBuilder::stroke(px(1.5 * line_mult));
                                    line.move_to(pa);
                                    line.line_to(pb);
                                    if let Ok(path) = line.build() {
                                        let mut from = theme.tokens.interactive_accent;
                                        from.a *= 0.25;
                                        let angle = edge_gradient_angle(pa, pb);
                                        window.paint_path(
                                            path,
                                            gpui::linear_gradient(
                                                angle,
                                                gpui::LinearColorStop {
                                                    color: from,
                                                    percentage: 0.0,
                                                },
                                                gpui::LinearColorStop {
                                                    color: theme.tokens.interactive_accent,
                                                    percentage: 1.0,
                                                },
                                            ),
                                        );
                                    }
                                } else if on {
                                    any_bright = true;
                                    bright.move_to(pa);
                                    bright.line_to(pb);
                                } else if gradient_edges {
                                    let mut line = PathBuilder::stroke(px(1.0 * line_mult));
                                    line.move_to(pa);
                                    line.line_to(pb);
                                    if let Ok(path) = line.build() {
                                        let mut from = theme.tokens.graph_line;
                                        from.a *= 0.22 * fade;
                                        let angle = edge_gradient_angle(pa, pb);
                                        window.paint_path(
                                            path,
                                            gpui::linear_gradient(
                                                angle,
                                                gpui::LinearColorStop {
                                                    color: from,
                                                    percentage: 0.0,
                                                },
                                                gpui::LinearColorStop {
                                                    color: edge_color,
                                                    percentage: 1.0,
                                                },
                                            ),
                                        );
                                    }
                                } else {
                                    any_plain = true;
                                    plain.move_to(pa);
                                    plain.line_to(pb);
                                }
                                let heads = if on {
                                    &mut bright_heads
                                } else {
                                    &mut plain_heads
                                };
                                if arrows {
                                    let r = radii[b as usize] * node_scale;
                                    if let Some([tip, left, right]) =
                                        arrowhead(pa, pb, r, 4.0 + 2.0 * line_mult)
                                    {
                                        if on {
                                            any_bright_heads = true;
                                        } else {
                                            any_plain_heads = true;
                                        }
                                        heads.move_to(tip);
                                        heads.line_to(left);
                                        heads.line_to(right);
                                        heads.close();
                                    }
                                }
                            }
                            if any_plain {
                                if let Ok(path) = plain.build() {
                                    window.paint_path(path, edge_color);
                                }
                            }
                            if arrows && any_plain_heads {
                                if let Ok(path) = plain_heads.build() {
                                    window.paint_path(path, head_color);
                                }
                            }
                            if any_bright {
                                if let Ok(path) = bright.build() {
                                    window.paint_path(path, theme.tokens.interactive_accent);
                                }
                            }
                            if arrows && any_bright_heads {
                                if let Ok(path) = bright_heads.build() {
                                    window.paint_path(path, theme.tokens.interactive_accent);
                                }
                            }
                            // The boundary between the connected graph and
                            // the lone nodes parked around it. A thin line,
                            // faint enough to read as a frame rather than an
                            // edge.
                            if let Some((center, radius)) = boundary {
                                let steps = 96;
                                let mut ring = PathBuilder::stroke(px(1.0));
                                for i in 0..=steps {
                                    let t = i as f32 / steps as f32 * std::f32::consts::TAU;
                                    let p = point(
                                        center.x + px(radius * t.cos()),
                                        center.y + px(radius * t.sin()),
                                    );
                                    if i == 0 {
                                        ring.move_to(p);
                                    } else {
                                        ring.line_to(p);
                                    }
                                }
                                if let Ok(path) = ring.build() {
                                    let mut color = theme.tokens.graph_line;
                                    color.a *= 0.45;
                                    window.paint_path(path, color);
                                }
                            }
                            // Nodes.
                            let style = window.text_style();
                            let font_size = px(11.);
                            for (i, node) in nodes.iter().enumerate() {
                                let p = positions[i];
                                let r = px(radii[i] * scale.clamp(0.35, 1.6));
                                if p.x + r < bounds.left()
                                    || p.x - r > bounds.right()
                                    || p.y + r < bounds.top()
                                    || p.y - r > bounds.bottom()
                                {
                                    continue;
                                }
                                let dim = hovered.is_some() && !highlight.contains(&i);
                                // `.graph-view.color-fill-*` (probe of
                                // 2026-11-04): an unresolved note is its
                                // colour at half opacity; the open note is
                                // `--graph-node-focused` and a hovered one
                                // `.color-fill-highlight`, the interactive
                                // accent.
                                let mut color = match node.kind {
                                    NodeKind::Note => node.color.unwrap_or(theme.tokens.graph_node),
                                    NodeKind::Attachment => theme.tokens.graph_node_attachment,
                                    NodeKind::Unresolved => {
                                        let mut c = theme.tokens.graph_node_unresolved;
                                        c.a *= 0.5;
                                        c
                                    }
                                    NodeKind::Tag => theme.tokens.graph_node_tag,
                                };
                                if Some(i) == current_ix {
                                    color = theme.tokens.graph_node_focused;
                                }
                                if Some(i) == hovered {
                                    color = theme.tokens.interactive_accent;
                                }
                                if dim {
                                    color.a *= 0.3;
                                }
                                let d = r * 2.;
                                let mut quad =
                                    fill(Bounds::new(point(p.x - r, p.y - r), size(d, d)), color);
                                quad.corner_radii = gpui::Corners::all(r);
                                if node.kind == NodeKind::Unresolved {
                                    quad.background = gpui::transparent_black().into();
                                    quad.border_widths = gpui::Edges::all(px(1.));
                                    quad.border_color = color;
                                }
                                window.paint_quad(quad);
                            }
                            // Labels come after every node, best-connected
                            // first. A label is only spent where there is
                            // room: the hubs name themselves as soon as the
                            // zoom allows, and leaves fill in as the view
                            // opens up. Lone nodes join last.
                            let mut order: Vec<usize> = (0..nodes.len()).collect();
                            order.sort_by(|&a, &b| {
                                nodes[b].degree.cmp(&nodes[a].degree).then(a.cmp(&b))
                            });
                            // A few labels at the fitted zoom (the hubs),
                            // more as the view opens up. Without this the
                            // whole connected component labels itself at
                            // once and the text is unreadable.
                            let zoom_ratio = scale / label_from.max(0.01);
                            let label_budget =
                                ((8.0 * zoom_ratio * zoom_ratio) as usize).clamp(4, 400);
                            let mut spots: Vec<Point<Pixels>> = Vec::new();
                            let mut spent = 0usize;
                            for &i in &order {
                                let node = &nodes[i];
                                let p = positions[i];
                                let r = px(radii[i] * scale.clamp(0.35, 1.6));
                                if p.x + r < bounds.left()
                                    || p.x - r > bounds.right()
                                    || p.y + r < bounds.top()
                                    || p.y - r > bounds.bottom()
                                {
                                    continue;
                                }
                                let dim = hovered.is_some() && !highlight.contains(&i);
                                let pinned = Some(i) == hovered || Some(i) == current_ix;
                                if !pinned {
                                    if dim || spent >= label_budget {
                                        continue;
                                    }
                                    let zoomed = scale >= label_from
                                        && (node.degree > 0 || scale >= label_from * 1.35);
                                    if !zoomed {
                                        continue;
                                    }
                                    let crowded = spots.iter().any(|q| {
                                        let dx = (q.x - p.x).as_f32().abs();
                                        let dy = (q.y - p.y).as_f32().abs();
                                        dx < 60.0 && dy < 18.0
                                    });
                                    if crowded {
                                        continue;
                                    }
                                }
                                spent += 1;
                                spots.push(p);
                                let mut run = style.to_run(node.label.len());
                                run.color = if dim {
                                    theme.tokens.text_faint
                                } else {
                                    theme.tokens.graph_text
                                };
                                let line = window.text_system().shape_line(
                                    node.label.clone(),
                                    font_size,
                                    &[run],
                                    None,
                                );
                                let origin = point(p.x - line.width / 2., p.y + r + px(3.));
                                let _ = line.paint(
                                    origin,
                                    line_height,
                                    TextAlign::Left,
                                    None,
                                    window,
                                    cx,
                                );
                            }
                        });

                        let e = paint_entity.clone();
                        let hb = hitbox.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble
                                && event.button == MouseButton::Left
                                && hb.is_hovered(window)
                            {
                                e.update(cx, |v, cx| v.mouse_down(event, window, cx));
                            }
                        });
                        let e = paint_entity.clone();
                        let hb = hitbox.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble {
                                // Over the panel nothing underneath is hovered.
                                let over = hb.is_hovered(window);
                                e.update(cx, |v, cx| {
                                    if over || v.drag.is_some() {
                                        v.mouse_move(event, cx);
                                    } else if v.hovered.take().is_some() {
                                        v.report_hover(event.modifiers, cx);
                                        cx.notify();
                                    }
                                });
                            }
                        });
                        let e = paint_entity.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                e.update(cx, |v, cx| v.mouse_up(event, cx));
                            }
                        });
                        let e = paint_entity.clone();
                        window.on_mouse_event(
                            move |event: &ScrollWheelEvent, phase, window, cx| {
                                if phase == DispatchPhase::Bubble
                                    && hitbox.should_handle_scroll(window)
                                {
                                    e.update(cx, |v, cx| v.scroll(event, line_height, cx));
                                }
                            },
                        );
                    },
                )
                .size_full(),
            )
            .child(self.render_controls(&theme, cx))
            .child(
                div()
                    .absolute()
                    .top_2()
                    .right_2()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .children(hovered_label.map(|l| {
                        div()
                            .text_size(px(11.))
                            .text_color(theme.tokens.text_normal)
                            .child(l)
                    }))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.tokens.text_muted)
                            .child(status),
                    )
                    .child(
                        div()
                            .id("graph-local")
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_local(cx)))
                            .child(chip(
                                if local {
                                    "Local".into()
                                } else {
                                    "Global".into()
                                },
                                local,
                                &theme,
                            )),
                    ),
            )
    }
}

/// The CSS-style angle for a gradient that runs from `from` to `to`:
/// 0° points up and the angle grows clockwise, which is what gpui's
/// `linear_gradient` expects.
fn edge_gradient_angle(from: Point<Pixels>, to: Point<Pixels>) -> f32 {
    let dx = (to.x - from.x).as_f32();
    let dy = (to.y - from.y).as_f32();
    let angle = dx.atan2(-dy).to_degrees();
    if angle < 0.0 {
        angle + 360.0
    } else {
        angle
    }
}

/// The three corners of an arrowhead on the edge from `from` to `to`, its
/// tip `radius` short of `to` so it sits on the node's rim; `None` for an
/// edge too short to carry one.
fn arrowhead(
    from: Point<Pixels>,
    to: Point<Pixels>,
    radius: f32,
    length: f32,
) -> Option<[Point<Pixels>; 3]> {
    let dx = f32::from(to.x) - f32::from(from.x);
    let dy = f32::from(to.y) - f32::from(from.y);
    let len = (dx * dx + dy * dy).sqrt();
    if len <= radius + length {
        return None;
    }
    let (ux, uy) = (dx / len, dy / len);
    let tip = (f32::from(to.x) - ux * radius, f32::from(to.y) - uy * radius);
    let base = (tip.0 - ux * length, tip.1 - uy * length);
    let half = length * 0.5;
    let left = (base.0 - uy * half, base.1 + ux * half);
    let right = (base.0 + uy * half, base.1 - ux * half);
    Some([
        point(px(tip.0), px(tip.1)),
        point(px(left.0), px(left.1)),
        point(px(right.0), px(right.1)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excluded_files_leave_the_graph_and_the_local_graph() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        std::fs::create_dir_all(r.join(".tft")).unwrap();
        std::fs::create_dir_all(r.join("Archive")).unwrap();
        std::fs::write(
            r.join(".tft/app.json"),
            r#"{"userIgnoreFilters":["Archive/"]}"#,
        )
        .unwrap();
        std::fs::write(r.join("Target.md"), "# Target").unwrap();
        std::fs::write(r.join("Keep.md"), "[[Target]] ![[pic.png]]").unwrap();
        std::fs::write(r.join("Archive/Old.md"), "[[Target]] [[Keep]]").unwrap();
        std::fs::write(r.join("Archive/pic.png"), "png").unwrap();
        std::fs::write(r.join("Archive/Lonely.md"), "").unwrap();
        let state = VaultState::load(&r.to_path_buf()).unwrap();
        let config = GraphConfig {
            show_attachments: Some(true),
            ..GraphConfig::default()
        };
        let ids = |b: &Built| -> Vec<String> {
            let mut v: Vec<String> = b.nodes.iter().map(|n| n.id.clone()).collect();
            v.sort();
            v
        };
        let global = build(&state, &config, None, None, &LocalOptions::default());
        assert_eq!(
            ids(&global),
            [
                "Archive/Lonely.md",
                "Archive/Old.md",
                "Archive/pic.png",
                "Keep.md",
                "Target.md"
            ]
        );
        let local = build(
            &state,
            &config,
            None,
            Some("Target.md"),
            &LocalOptions::default(),
        );
        assert_eq!(ids(&local), ["Archive/Old.md", "Keep.md", "Target.md"]);
    }

    #[test]
    fn a_fresh_graph_json_has_references_twenty_keys_in_its_order() {
        let doc = full_document(&GraphConfig::default());
        let keys: Vec<&str> = doc
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            [
                "collapse-filter",
                "search",
                "showTags",
                "showAttachments",
                "hideUnresolved",
                "showOrphans",
                "collapse-color-groups",
                "colorGroups",
                "collapse-display",
                "showArrow",
                "textFadeMultiplier",
                "nodeSizeMultiplier",
                "lineSizeMultiplier",
                "collapse-forces",
                "centerStrength",
                "repelStrength",
                "linkStrength",
                "linkDistance",
                "scale",
                "close",
            ]
        );
        let text = serde_json::to_string_pretty(&doc).unwrap();
        assert!(
            text.contains("\"centerStrength\": 0.518713248970312"),
            "{text}"
        );
        assert!(text.contains("\"repelStrength\": 10"), "{text}");
        assert!(text.contains("\"textFadeMultiplier\": 0,"), "{text}");
        assert_eq!(text.len(), 494, "the expected bytes");
    }

    #[test]
    fn the_last_group_removed_is_written_as_an_empty_list() {
        let config = GraphConfig::default();
        let doc = merge_document(&config);
        assert_eq!(doc["colorGroups"], json!([]));
        assert_eq!(doc["search"], json!(""));
    }

    #[test]
    fn a_whole_number_is_written_without_a_decimal_point() {
        let config = GraphConfig {
            link_distance: Some(130.0),
            center_strength: Some(0.25),
            ..GraphConfig::default()
        };
        let text = serde_json::to_string(&merge_document(&config)).unwrap();
        assert!(text.contains("\"linkDistance\":130,"), "{text}");
        assert!(text.contains("\"centerStrength\":0.25"), "{text}");
        let text = serde_json::to_string(&full_document(&config)).unwrap();
        assert!(text.contains("\"linkDistance\":130,"), "{text}");
        let config = GraphConfig {
            color_groups: vec![GraphColorGroup {
                query: "tag:#x".into(),
                color: GraphColor {
                    a: 1.0,
                    rgb: 0xe93147,
                },
                extra: Default::default(),
            }],
            ..GraphConfig::default()
        };
        for doc in [merge_document(&config), full_document(&config)] {
            let text = serde_json::to_string(&doc).unwrap();
            assert!(text.contains("\"a\":1,\"rgb\":15282503"), "{text}");
        }
    }

    #[test]
    fn a_slider_snaps_to_its_step_and_stays_in_range() {
        assert_eq!(Slider::Center.value_at(0.0), 0.0);
        assert_eq!(Slider::Center.value_at(1.0), 1.0);
        assert_eq!(Slider::Center.value_at(0.333), 0.33);
        assert_eq!(Slider::LinkDistance.value_at(0.5), 265.0);
        assert_eq!(Slider::TextFade.value_at(0.5), 0.0);
        assert_eq!(Slider::NodeSize.value_at(2.0), 5.0);
        assert_eq!(Slider::Repel.value_at(-1.0), 0.0);
        for slider in [Slider::Center, Slider::Repel, Slider::LinkDistance] {
            let v = slider.value_at(0.25);
            assert!((slider.fraction(v) - 0.25).abs() < 0.02, "{slider:?}: {v}");
        }
    }

    #[test]
    fn restore_keeps_the_panel_state_and_the_camera() {
        let mut config = GraphConfig {
            show_tags: Some(true),
            scale: Some(3.0),
            close: Some(true),
            ..GraphConfig::default()
        };
        config.extra.insert("collapse-forces".into(), json!(false));
        let restored = restored_defaults(&config);
        assert_eq!(restored.show_tags, Some(false));
        assert_eq!(restored.scale, Some(3.0));
        assert_eq!(restored.close, Some(true));
        assert_eq!(restored.extra["collapse-forces"], json!(false));
        assert_eq!(restored.link_distance, Some(250.0));
    }

    #[test]
    fn an_arrowhead_sits_on_the_target_rim_pointing_along_the_edge() {
        let [tip, left, right] =
            arrowhead(point(px(0.), px(0.)), point(px(100.), px(0.)), 10.0, 6.0).unwrap();
        assert_eq!(tip, point(px(90.), px(0.)));
        assert_eq!(left.x, px(84.));
        assert_eq!(right.x, px(84.));
        assert_eq!(left.y, px(3.));
        assert_eq!(right.y, px(-3.));
        assert!(arrowhead(point(px(0.), px(0.)), point(px(12.), px(0.)), 10.0, 6.0).is_none());
    }

    fn node(id: &str, kind: NodeKind) -> Node {
        Node {
            id: id.to_string(),
            label: id.to_string().into(),
            kind,
            degree: 0,
            color: None,
        }
    }

    /// Obsidian's Orphans filter is about a node's degree, not about whether
    /// it is a note: an attachment nothing links to goes with the rest.
    #[test]
    fn orphans_off_drops_unlinked_attachments_too() {
        let nodes = vec![
            node("Linker.md", NodeKind::Note),
            node("used.png", NodeKind::Attachment),
            node("lonely.png", NodeKind::Attachment),
            node("Alone.md", NodeKind::Note),
        ];
        let built = finish(nodes, vec![(0, 1)], None, false);
        let kept: Vec<&str> = built.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(kept, ["Linker.md", "used.png"]);
        assert_eq!(built.edges, [(0, 1)]);
    }

    /// Obsidian's `localFile` is independent of the filters: a local graph
    /// centred on an attachment draws it with "Attachments" off, where
    /// before the centre was missing from the index and the graph came
    /// back empty.
    #[test]
    fn a_local_centre_the_filters_hide_is_still_drawn() {
        let nodes = vec![
            node("Note.md", NodeKind::Note),
            node("lonely.png", NodeKind::Attachment),
        ];
        // The centre alone, kept even though nothing links to it.
        let built = finish(nodes, Vec::new(), Some([1].into_iter().collect()), true);
        let kept: Vec<&str> = built.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(kept, ["lonely.png"]);
    }

    #[test]
    fn orphans_on_keeps_every_node() {
        let nodes = vec![
            node("Linker.md", NodeKind::Note),
            node("used.png", NodeKind::Attachment),
            node("lonely.png", NodeKind::Attachment),
            node("Alone.md", NodeKind::Note),
        ];
        let built = finish(nodes, vec![(0, 1)], None, true);
        assert_eq!(built.nodes.len(), 4);
        assert_eq!(built.nodes[2].degree, 0);
    }

    #[test]
    fn a_pinned_zoom_survives_the_fit() {
        let (scale, offset) = frame(800.0, 600.0, (-100.0, -50.0, 100.0, 50.0), Some(4.0)).unwrap();
        assert_eq!(scale, 4.0);
        assert_eq!(offset, point(0.0, 0.0));
        // Off-center bounds still get centered, at the pinned scale.
        let (scale, offset) = frame(800.0, 600.0, (0.0, 0.0, 200.0, 100.0), Some(4.0)).unwrap();
        assert_eq!(scale, 4.0);
        assert_eq!(offset, point(-400.0, -200.0));
    }

    #[test]
    fn without_a_pinned_zoom_the_layout_is_framed() {
        let (scale, offset) = frame(800.0, 600.0, (-500.0, -500.0, 500.0, 500.0), None).unwrap();
        assert!((scale - 600.0 / 1120.0).abs() < 1e-6, "{scale}");
        assert_eq!(offset, point(0.0, 0.0));
    }

    /// Obsidian's own graph.json always carries `scale`, `1` when it created
    /// the file, so only a value away from 1 is a zoom to honor.
    #[test]
    fn only_a_scale_away_from_the_default_pins_the_camera() {
        assert_eq!(saved_pin(None), None);
        assert_eq!(saved_pin(Some(1.0)), None);
        assert_eq!(saved_pin(Some(4.0)), Some(4.0));
        assert_eq!(saved_pin(Some(99.0)), Some(8.0));
        assert_eq!(saved_pin(Some(0.0)), Some(0.1));
    }

    /// A vault change refreshes the graph, and the refresh must not undo
    /// Ctrl+0 by pinning the camera back to the zoom in graph.json.
    #[test]
    fn a_reset_outlives_the_next_refresh() {
        // First sight of the saved zoom: adopt it.
        assert!(adopts_saved_scale(Some(4.0), None, false));
        // Every later refresh leaves the camera where it is, whether the
        // reset cleared the pin or the user zoomed by hand.
        assert!(!adopts_saved_scale(Some(4.0), Some(4.0), false));
        assert!(!adopts_saved_scale(Some(4.0), None, true));
        // A vault with no saved zoom never adopts one.
        assert!(!adopts_saved_scale(None, None, false));
        // The file changed under us: that is a new intention.
        assert!(adopts_saved_scale(Some(2.0), Some(4.0), false));
    }

    /// Obsidian zooms the graph in when the wheel goes up, the direction
    /// `Ctrl+=` takes too.
    #[test]
    fn the_wheel_zooms_in_when_it_goes_up() {
        assert!(wheel_zoom_factor(120.0) > 1.0);
        assert!(wheel_zoom_factor(-120.0) < 1.0);
        assert_eq!(wheel_zoom_factor(0.0), 1.0);
    }

    #[test]
    fn an_element_with_no_size_yet_is_not_framed() {
        assert!(frame(0.0, 600.0, (-10.0, -10.0, 10.0, 10.0), None).is_none());
        assert!(frame(800.0, 0.0, (-10.0, -10.0, 10.0, 10.0), Some(4.0)).is_none());
    }

    /// Centre 0 links to 1 and 3; 1 links to 3 (two neighbours linked to
    /// each other), to 2 and to 5; 2 links to 5 (two second-hop nodes linked
    /// to each other); 4 links into the centre.
    const LOCAL_EDGES: [(u32, u32); 7] = [(0, 1), (0, 3), (1, 3), (1, 2), (1, 5), (2, 5), (4, 0)];

    fn local(options: LocalOptions) -> (Vec<usize>, Vec<(u32, u32)>) {
        let (keep, edges) = local_subgraph(&LOCAL_EDGES, 0, &options);
        let mut keep: Vec<usize> = keep.into_iter().collect();
        keep.sort();
        (keep, edges)
    }

    #[test]
    fn depth_one_keeps_the_neighbours_in_both_directions() {
        let (keep, edges) = local(LocalOptions::default());
        assert_eq!(keep, [0, 1, 3, 4]);
        assert_eq!(edges, [(0, 1), (0, 3), (4, 0)]);
    }

    #[test]
    fn depth_two_walks_one_hop_further() {
        let (keep, edges) = local(LocalOptions {
            jumps: 2,
            ..LocalOptions::default()
        });
        assert_eq!(keep, [0, 1, 2, 3, 4, 5]);
        // The hop edges stay; the links between two depth-1 nodes and
        // between two depth-2 nodes go.
        assert_eq!(edges, [(0, 1), (0, 3), (1, 2), (1, 5), (4, 0)]);
    }

    #[test]
    fn incoming_links_alone_keep_only_what_points_at_the_centre() {
        let (keep, edges) = local(LocalOptions {
            forelinks: false,
            ..LocalOptions::default()
        });
        assert_eq!(keep, [0, 4]);
        assert_eq!(edges, [(4, 0)]);
    }

    #[test]
    fn outgoing_links_alone_keep_only_what_the_centre_points_at() {
        let (keep, edges) = local(LocalOptions {
            backlinks: false,
            ..LocalOptions::default()
        });
        assert_eq!(keep, [0, 1, 3]);
        assert_eq!(edges, [(0, 1), (0, 3)]);
    }

    #[test]
    fn neighbor_links_off_hides_the_edge_between_two_neighbours() {
        let (_, edges) = local(LocalOptions::default());
        assert!(!edges.contains(&(1, 3)), "{edges:?}");
        // Through `finish`, the degrees count only the edges drawn.
        let nodes = (0..6)
            .map(|i| node(&format!("{i}.md"), NodeKind::Note))
            .collect();
        let (keep, edges) = local_subgraph(&LOCAL_EDGES, 0, &LocalOptions::default());
        let built = finish(nodes, edges, Some(keep), true);
        let degrees: Vec<(&str, usize)> = built
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.degree))
            .collect();
        assert_eq!(
            degrees,
            [("0.md", 3), ("1.md", 1), ("3.md", 1), ("4.md", 1)]
        );
    }

    #[test]
    fn neighbor_links_on_keeps_the_edge_between_two_neighbours() {
        let (keep, edges) = local(LocalOptions {
            interlinks: true,
            ..LocalOptions::default()
        });
        assert_eq!(keep, [0, 1, 3, 4]);
        assert_eq!(edges, [(0, 1), (0, 3), (1, 3), (4, 0)]);
        // At depth 2 the second-hop pair's link is drawn too.
        let (_, edges) = local(LocalOptions {
            jumps: 2,
            interlinks: true,
            ..LocalOptions::default()
        });
        assert_eq!(edges.len(), LOCAL_EDGES.len());
    }

    #[test]
    fn a_local_graph_opens_with_references_defaults() {
        let d = LocalOptions::default();
        assert_eq!(
            d.describe(),
            json!({
                "localJumps": 1,
                "localBacklinks": true,
                "localForelinks": true,
                "localInterlinks": false,
            })
        );
        assert_eq!(Slider::Depth.key(), "localJumps");
        assert_eq!(Slider::Depth.value_at(0.3), 2.0);
        assert_eq!(Slider::Depth.value_at(1.0), 5.0);
    }
}
