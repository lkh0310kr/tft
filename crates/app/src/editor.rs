//! Source-mode editor: a [`TextBuffer`] soft-wrapped at the view width, decorated by the
//! shared parser. Text, selections and undo live in `text`; only on-screen lines are shaped
//! and painted, and decorations reparse on a background thread after each edit.

use crate::fold::{self, Foldable};
use crate::gutter;
use crate::inline_field;
use crate::keymap;
use crate::math::SpaceWidths;
use crate::preview::{self, DisplayLine, Piece};
use crate::properties::{self, Field, Part, PillStep, Target};
use crate::reading::model::{
    build_widgets, BuildOptions, EmbedSource, InlineStyle, LinkTarget, RBlock, Script, Widget,
};
use crate::reading::view::{LinkHandler, Renderer, ToggleHandler};
use crate::reading::view::{PropertiesHost, PropertyAction};
use crate::reading::view::{TableAction, TableAxis, TableDragView, TableHost, TableSelect};
use crate::rtl::{ltr_rows, rtl_row_origin, rtl_rows, LtrRows, RtlRows};
use crate::suggest::{Anchor, SuggestState};
use crate::text_input::{InputEvent, TextInput};
use crate::theme::Theme;
use gpui::{
    actions, div, fill, point, prelude::*, px, relative, size, AnyElement, App, AvailableSpace,
    Bounds, ClipboardItem, Context, CursorStyle, DispatchPhase, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Font,
    FontStyle, FontWeight, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId,
    KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    Pixels, Point, ScrollWheelEvent, SharedString, StrikethroughStyle, Style, Subscription, Task,
    TextAlign, TextRun, TextStyle, UTF16Selection, UnderlineStyle, Window, WindowTextSystem,
    WrappedLine,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use tft_formats::config::PropertyTypes;
use tft_formats::properties::{self as props, PropertiesInDocument};
use tft_markdown::highlight::{flatten, highlight_lines, HighlightKind, HighlightSpan};
use tft_markdown::{Block, BlockKind, Document};
use tft_suggest::{self as suggest, Accept, Item as SuggestionItem, Suggestion, Triggered};
use tft_text::table::{self, TableCommand};
use tft_text::{
    autopair, find, shifted, wrap, BlockInsert, Cursor, Cursors, EditKind, LinePrefix, LinkSyntax,
    Sel, TextBuffer,
};
use web_time::Instant;

/// A suggestion popup is backed by a host's live Vault state. The editor owns cursor,
/// selection and text edits; the host owns indexing and writes to other notes.
pub trait SuggestionSource: Send + Sync {
    fn suggestions(&self, trigger: &Triggered<'_>, source: &str) -> Vec<Suggestion>;

    #[allow(
        clippy::too_many_arguments,
        reason = "the host suggestion contract passes the trigger and target text"
    )]
    fn insert(
        &self,
        trigger: &Triggered<'_>,
        item: &SuggestionItem,
        accept: Accept,
        source: &str,
        current_text: &str,
        options: suggest::Options,
        crlf: bool,
    ) -> Result<SuggestionInsertion, String>;
}

/// The edit an accepted host suggestion applies, including a block ID written into this note.
pub struct SuggestionInsertion {
    pub text: tft_suggest::Insertion,
    pub own_note: Option<tft_suggest::blocks::IdInsertion>,
}

actions!(
    editor,
    [
        MoveLeft,
        MoveRight,
        MoveUp,
        MoveDown,
        MoveWordLeft,
        MoveWordRight,
        LineStart,
        LineEnd,
        PageUp,
        PageDown,
        DocumentStart,
        DocumentEnd,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectWordLeft,
        SelectWordRight,
        SelectLineStart,
        SelectLineEnd,
        SelectPageUp,
        SelectPageDown,
        SelectDocumentStart,
        SelectDocumentEnd,
        SelectAll,
        Backspace,
        DeleteToLineStart,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        Newline,
        NewlinePlain,
        Tab,
        Outdent,
        Undo,
        Redo,
        Copy,
        Cut,
        Paste,
        PastePlain,
        FindNext,
        FindPrevious,
        FindAll,
        CloseFind,
        AddCursorAbove,
        AddCursorBelow,
        FocusOtherField,
    ]
);

/// Binds the editor's navigation and editing keys; call once at startup.
pub fn bind_keys(cx: &mut App) {
    let ctx = Some("Editor");
    cx.bind_keys([
        KeyBinding::new("left", MoveLeft, ctx),
        KeyBinding::new("right", MoveRight, ctx),
        KeyBinding::new("up", MoveUp, ctx),
        KeyBinding::new("down", MoveDown, ctx),
        KeyBinding::new("home", LineStart, ctx),
        KeyBinding::new("end", LineEnd, ctx),
        KeyBinding::new("pageup", PageUp, ctx),
        KeyBinding::new("pagedown", PageDown, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("shift-up", SelectUp, ctx),
        KeyBinding::new("shift-down", SelectDown, ctx),
        KeyBinding::new("shift-home", SelectLineStart, ctx),
        KeyBinding::new("shift-end", SelectLineEnd, ctx),
        KeyBinding::new("shift-pageup", SelectPageUp, ctx),
        KeyBinding::new("shift-pagedown", SelectPageDown, ctx),
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("shift-backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("enter", Newline, ctx),
        KeyBinding::new("shift-enter", NewlinePlain, ctx),
        KeyBinding::new("tab", Tab, ctx),
        KeyBinding::new("shift-tab", Outdent, ctx),
        KeyBinding::new("escape", CloseFind, ctx),
        KeyBinding::new("shift-enter", FindPrevious, Some("FindPanel")),
        KeyBinding::new("alt-enter", FindAll, Some("FindPanel")),
        KeyBinding::new("escape", CloseFind, Some("FindPanel")),
        KeyBinding::new("tab", FocusOtherField, Some("FindPanel")),
        KeyBinding::new("shift-tab", FocusOtherField, Some("FindPanel")),
        // The popup's own keys, carried only while it is open so Ctrl+N still makes a new note otherwise.
        KeyBinding::new("ctrl-n", MoveDown, Some("SuggestPopup")),
        KeyBinding::new("ctrl-p", MoveUp, Some("SuggestPopup")),
    ]);
    // Mod: Cmd on macOS, Ctrl elsewhere (see `keymap`).
    keymap::bind_mod(cx, ctx, "a", SelectAll);
    keymap::bind_mod(cx, ctx, "c", Copy);
    keymap::bind_mod(cx, ctx, "x", Cut);
    keymap::bind_mod(cx, ctx, "v", Paste);
    keymap::bind_mod(cx, ctx, "shift-v", PastePlain);
    keymap::bind_mod(cx, ctx, "z", Undo);
    keymap::bind_mod(cx, ctx, "shift-z", Redo);
    keymap::bind_mod(cx, ctx, "y", Redo);
    // Word movement and deletion: Option on macOS, Ctrl elsewhere.
    keymap::bind_word(cx, ctx, "left", MoveWordLeft);
    keymap::bind_word(cx, ctx, "right", MoveWordRight);
    keymap::bind_word(cx, ctx, "shift-left", SelectWordLeft);
    keymap::bind_word(cx, ctx, "shift-right", SelectWordRight);
    keymap::bind_word(cx, ctx, "backspace", DeleteWordLeft);
    keymap::bind_word(cx, ctx, "delete", DeleteWordRight);
    // Line ends: Cmd+←/→ on macOS (and in a Mac browser). Home and End above
    // stay literal, as they are on every platform.
    #[cfg(any(target_os = "macos", target_arch = "wasm32"))]
    cx.bind_keys([
        KeyBinding::new("cmd-left", LineStart, ctx),
        KeyBinding::new("cmd-right", LineEnd, ctx),
        KeyBinding::new("cmd-shift-left", SelectLineStart, ctx),
        KeyBinding::new("cmd-shift-right", SelectLineEnd, ctx),
        KeyBinding::new("cmd-backspace", DeleteToLineStart, ctx),
    ]);
    // Document ends: Cmd+↑/↓ on macOS, Ctrl+Home/End elsewhere.
    #[cfg(any(target_os = "macos", target_arch = "wasm32"))]
    cx.bind_keys([
        KeyBinding::new("cmd-up", DocumentStart, ctx),
        KeyBinding::new("cmd-down", DocumentEnd, ctx),
        KeyBinding::new("cmd-shift-up", SelectDocumentStart, ctx),
        KeyBinding::new("cmd-shift-down", SelectDocumentEnd, ctx),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-home", DocumentStart, ctx),
        KeyBinding::new("ctrl-end", DocumentEnd, ctx),
        KeyBinding::new("ctrl-shift-home", SelectDocumentStart, ctx),
        KeyBinding::new("ctrl-shift-end", SelectDocumentEnd, ctx),
    ]);
}

/// Horizontal padding either side of the text.
const GUTTER: f32 = 24.0;
/// Obsidian's readable line length (`--file-line-width`).
const READABLE_WIDTH: f32 = 700.0;
/// Width of the vertical scrollbar's track at the right edge.
const SCROLLBAR_WIDTH: f32 = 12.0;
/// The thumb never shrinks below this, so it can still be grabbed.
const SCROLLBAR_MIN_THUMB: f32 = 24.0;
/// Blank space kept under the last line, as a share of the view. It lets the
/// note's end be scrolled up from the bottom edge, so the caret can sit at a
/// comfortable height while writing the tail of a note instead of pinned to
/// the bottom. Obsidian leaves a similar band; 65% is the middle of the
/// 60–70% range editors commonly use.
const END_SPACE: f32 = 0.65;

pub enum EditorEvent {
    /// The buffer changed; the owner schedules a save.
    Edited,
    /// A rendered link was clicked in Live Preview.
    OpenLink(LinkTarget),
    /// A link was Ctrl+clicked: it opens in a new tab, as Obsidian's Mod+click does.
    OpenLinkInNewTab(LinkTarget),
    /// A right click in the text, with the caret already placed; the workspace turns this
    /// into the context menu. `selection`/`selected` and `link` decide its rows.
    ContextMenu {
        position: Point<Pixels>,
        selection: String,
        selected: bool,
        link: Option<LinkTarget>,
    },
    /// Enter in the note's inline title: the file takes the typed name; the workspace renames.
    RenameTo(String),
    /// Something the editor could not do, for the status text.
    Reported(SharedString),
    /// A `/` opened the slash popup: the workspace answers with the commands it can run here.
    SlashCommands,
    /// A slash row was accepted and its `/query` taken out: the workspace runs the command.
    RunCommand(String),
    /// The pointer came onto a link in the text, or left it (`None`).
    Hover(Option<crate::reading::LinkHover>),
    /// A property's type was chosen; the workspace records it in `types.json`.
    PropertyTypeAssigned {
        key: String,
        ty: props::PropertyType,
    },
    /// Files or an image pasted or dropped in: the workspace saves them as attachments.
    Attachments(IncomingAttachments),
}

/// What a paste or a drop brought in to be saved as attachments.
#[derive(Debug, Clone)]
pub struct IncomingAttachments {
    /// Image data on the clipboard, with no file behind it.
    pub image: Option<gpui::Image>,
    /// Files, from a file manager's copy or drag, in the order they came.
    pub paths: Vec<std::path::PathBuf>,
    /// Where a drop landed, as a byte offset; `None` for a paste.
    pub dropped_at: Option<usize>,
}

/// The commands a slash popup offers, snapshotted when the `/` was typed.
#[derive(Debug, Clone, Default)]
pub struct SlashCommands {
    pub entries: Vec<suggest::CommandEntry>,
    pub pinned: Vec<String>,
    pub recent: Vec<String>,
}

/// A table cell being typed into.
struct CellEdit {
    /// The bytes the cell stands for in the document.
    span: Range<usize>,
    /// Those bytes when the field opened; a commit writes nothing if they changed.
    was: String,
    field: Field,
}

/// Results of the last decoration pass, shown in the status text.
#[derive(Debug, Clone, Copy, Default)]
pub struct ParseStats {
    pub parse_ms: f64,
    pub spans: usize,
    pub bytes: usize,
}

/// Running totals for the stress run: count, sum and maximum of a duration.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sample {
    pub count: u64,
    pub total_ms: f64,
    pub max_ms: f64,
}

impl Sample {
    fn add(&mut self, ms: f64) {
        self.count += 1;
        self.total_ms += ms;
        if ms > self.max_ms {
            self.max_ms = ms;
        }
    }

    pub fn mean_ms(&self) -> f64 {
        if self.count == 0 {
            0.0
        } else {
            self.total_ms / self.count as f64
        }
    }
}

/// The find and replace panel: its fields, the query's matches, and the selected one.
struct FindState {
    open: bool,
    /// The replace row is shown (Ctrl+H, or the toggle).
    replace_shown: bool,
    query: Entity<TextInput>,
    replacement: Entity<TextInput>,
    /// Match case and regex, both off by default.
    opts: find::Options,
    matches: Vec<Range<usize>>,
    current: Option<usize>,
}

/// Colors and fonts copied from the theme at render time, so shaping outside a frame matches.
#[derive(Clone)]
struct Palette {
    text: Hsla,
    muted: Hsla,
    accent: Hsla,
    link: Hsla,
    tag: Hsla,
    code_bg: Hsla,
    /// The eleven `--code-*`, in the order of [`tft_highlight::Paint`].
    code: [Hsla; 11],
    highlight_bg: Hsla,
    selection: Hsla,
    border: Hsla,
    /// Every match of the find query, and the selected one.
    find_match: Hsla,
    find_current: Hsla,
    /// A task's box: `--checkbox-border-color` open, `--checkbox-color` checked,
    /// the mark in `--checkbox-marker-color`, as the reading view draws it.
    checkbox: Hsla,
    checkbox_border: Hsla,
    checkbox_marker: Hsla,
    mono: SharedString,
    /// The line numbers' `--text-faint` and the indentation guides' two colours.
    faint: Hsla,
    ui_font: SharedString,
    guide: Hsla,
    guide_active: Hsla,
}

impl Palette {
    /// The editor's colours from the tokens Obsidian's editor reads (`cm.*`); `--text-selection`
    /// is the accent at 33 percent on the dark theme, 20 on the light.
    fn from_theme(t: &Theme) -> Palette {
        let k = &t.tokens;
        Palette {
            text: k.text_normal,
            muted: k.text_muted,
            accent: k.interactive_accent,
            // Links use the primary accent; tags stay in the body colour.
            link: k.link_color,
            tag: k.text_normal,
            code_bg: k.code_background,
            code: [
                k.code_normal,
                k.code_comment,
                k.code_keyword,
                k.code_string,
                k.code_function,
                k.code_value,
                k.code_operator,
                k.code_punctuation,
                k.code_property,
                k.code_tag,
                k.code_important,
            ],
            highlight_bg: k.highlight_background,
            selection: k.text_selection,
            border: k.background_modifier_border,
            find_match: {
                let mut c = k.highlight_background;
                c.a = 0.3;
                c
            },
            find_current: {
                let mut c = k.highlight_background;
                c.a = 0.75;
                c
            },
            checkbox: k.checkbox_color,
            checkbox_border: k.checkbox_border_color,
            checkbox_marker: k.checkbox_marker_color,
            mono: t.mono_font.clone(),
            faint: k.text_faint,
            ui_font: t.ui_font.clone(),
            guide: k.indentation_guide_color,
            guide_active: k.indentation_guide_color_active,
        }
    }
}

impl Default for Palette {
    fn default() -> Palette {
        Palette::from_theme(&Theme::dark())
    }
}

/// A line painted in the last frame: where it sat and how many rows it wrapped to.
#[derive(Debug, Clone, Copy)]
struct VisibleLine {
    line: usize,
    /// Top of the line relative to the element's origin.
    top: Pixels,
    rows: usize,
    /// Height of each row: the body line height, more for a heading.
    row_height: Pixels,
}

impl VisibleLine {
    fn height(&self) -> Pixels {
        self.row_height * self.rows as f32
    }
}

/// One line shaped for the screen, mapping its source bytes to the display text shaped.
struct Shaped {
    display: DisplayLine,
    /// The whole line as gpui shaped it: wrapped at the text's width, unwrapped right-to-left.
    line: WrappedLine,
    /// A list item's rows, with the wrapped ones under its text.
    ltr: Option<LtrRows>,
    row_height: Pixels,
    /// A right-to-left line's rows, broken and laid out here.
    rtl: Option<RtlRows>,
}

impl Shaped {
    fn rows(&self) -> usize {
        if let Some(ltr) = &self.ltr {
            return ltr.rows.len().max(1);
        }
        match &self.rtl {
            Some(rtl) => rtl.rows.len().max(1),
            None => self.line.wrap_boundaries().len() + 1,
        }
    }

    /// Whether the line runs right to left.
    fn is_rtl(&self) -> bool {
        self.rtl.is_some()
    }

    /// The boxes display bytes `s..e` cover, as `(row, left, right)`; a middle row runs the
    /// full `width` left-to-right, its own extent right-to-left.
    fn range_boxes(&self, s: usize, e: usize, width: Pixels) -> Vec<(usize, Pixels, Pixels)> {
        if let Some(ltr) = &self.ltr {
            let (rs, xs) = ltr.caret(s);
            let (re, xe) = ltr.caret(e);
            return (rs..=re)
                .map(|r| {
                    let row = &ltr.rows[r];
                    let x0 = if r == rs { xs } else { ltr.offset(r) };
                    let x1 = if r == re {
                        xe
                    } else {
                        ltr.offset(r) + row.line.width()
                    };
                    (r, x0.min(x1), x0.max(x1))
                })
                .collect();
        }
        if let Some(rtl) = &self.rtl {
            let (rs, re) = (rtl.row_of(s), rtl.row_of(e));
            return (rs..=re)
                .map(|r| {
                    let row = &rtl.rows[r];
                    let a = if r == rs { s } else { row.range.start };
                    let b = if r == re { e } else { row.range.end };
                    let off = rtl.offset(r);
                    let xa = off + px(row.map.caret_x(a.saturating_sub(row.range.start)));
                    let xb = off + px(row.map.caret_x(b.saturating_sub(row.range.start)));
                    (r, xa.min(xb), xa.max(xb))
                })
                .collect();
        }
        let (rs, xs) = self.display_row_and_x(s);
        let (re, xe) = self.display_row_and_x(e);
        (rs..=re)
            .map(|r| {
                let x0 = if r == rs { xs } else { px(0.) };
                let x1 = if r == re { xe } else { width };
                (r, x0, x1)
            })
            .collect()
    }

    fn height(&self) -> Pixels {
        self.row_height * self.rows() as f32
    }

    /// The display byte each wrapped row after the first begins at.
    fn row_starts(&self) -> Vec<usize> {
        if self.ltr.is_some() {
            return Vec::new();
        }
        if let Some(rtl) = &self.rtl {
            return rtl.rows.iter().skip(1).map(|r| r.range.start).collect();
        }
        let layout = &self.line.unwrapped_layout;
        self.line
            .wrap_boundaries()
            .iter()
            .map(move |b| layout.runs[b.run_ix].glyphs[b.glyph_ix].index)
            .collect()
    }

    /// The wrapped row and x of source byte `col`.
    fn row_and_x(&self, col: usize) -> (usize, Pixels) {
        self.display_row_and_x(self.display.to_display(col))
    }

    /// Where display byte `d` stands from the line's top-left corner.
    fn display_point(&self, d: usize) -> Point<Pixels> {
        let (row, x) = self.display_row_and_x(d);
        point(x, self.row_height * row as f32)
    }

    /// The wrapped row and x of display byte `d`.
    fn display_row_and_x(&self, d: usize) -> (usize, Pixels) {
        if self.row_height <= px(0.) {
            return (0, px(0.));
        }
        if let Some(ltr) = &self.ltr {
            return ltr.caret(d);
        }
        if let Some(rtl) = &self.rtl {
            return rtl.caret(d);
        }
        if self.row_starts().contains(&d) {
            // gpui puts a byte on a wrap point at the row before's right edge, stranding the caret.
            return (wrap::row_of(self.row_starts(), d), px(0.));
        }
        match self.line.position_for_index(d, self.row_height) {
            Some(p) => ((p.y / self.row_height).round() as usize, p.x),
            None => (0, px(0.)),
        }
    }

    /// The display byte nearest `x` on `row`.
    fn display_index_at(&self, x: Pixels, row: usize) -> usize {
        let row = row.min(self.rows() - 1);
        if let Some(ltr) = &self.ltr {
            return ltr.index_at(row, x);
        }
        if let Some(rtl) = &self.rtl {
            let Some(r) = rtl.rows.get(row) else {
                return 0;
            };
            return r.range.start + r.map.index_at(f32::from(x - rtl.offset(row)));
        }
        self.line
            .closest_index_for_position(
                point(x.max(px(0.)), self.row_height * row as f32),
                self.row_height,
            )
            .unwrap_or_else(|i| i)
    }

    /// The display byte of the glyph `x` sits inside on `row`, or `None` when the point is left of
    /// the text or past the row's end. A rendered construct asks this, not the clamping `display_index_at`.
    fn glyph_index_at(&self, x: Pixels, row: usize) -> Option<usize> {
        if row >= self.rows() {
            return None;
        }
        if let Some(rtl) = &self.rtl {
            let r = rtl.rows.get(row)?;
            return r
                .map
                .glyph_at(f32::from(x - rtl.offset(row)))
                .map(|b| r.range.start + b);
        }
        self.line
            .index_for_position(point(x, self.row_height * row as f32), self.row_height)
            .ok()
    }

    /// The source byte nearest `x` on `row`.
    fn index_at(&self, x: Pixels, row: usize) -> usize {
        self.to_source(self.display_index_at(x, row))
    }

    /// The source byte display byte `d` stands for.
    fn to_source(&self, d: usize) -> usize {
        source_index(&self.display, d)
    }
}

/// The source byte display byte `d` stands for. Past the display's end this is the end of the
/// source line, so a click past `see [[Welcome]]` lands after the `]]`, not inside the link.
fn source_index(display: &DisplayLine, d: usize) -> usize {
    if d < display.text.len() {
        return display.to_source(d);
    }
    display
        .pieces
        .iter()
        .map(|p| match p {
            Piece::Copy { source, len, .. } => source + len,
            Piece::Sub { source, .. } => source.end,
        })
        .max()
        .unwrap_or(0)
}

/// Where a mouse point landed, resolved against the last frame's layout.
struct Hit {
    line: usize,
    shaped: Shaped,
    /// The display byte nearest the point, clamped onto the line for the caret.
    display: usize,
    /// The display byte of the glyph under the point; `None` for margins or past a row's end.
    glyph: Option<usize>,
}

/// A Live Preview widget as painted: the lines it stands for and where.
#[derive(Debug, Clone)]
struct WidgetBox {
    lines: Range<usize>,
    bounds: Bounds<Pixels>,
    /// An embed keeps its clicks; a table or math block opens for editing when clicked.
    embed: bool,
}

/// Geometry recorded at paint time so input handling can map points to text.
#[derive(Clone, Default)]
struct Layout {
    bounds: Bounds<Pixels>,
    /// Widgets painted in the last frame.
    widgets: Vec<WidgetBox>,
    line_height: Pixels,
    font_size: Pixels,
    text_style: Option<TextStyle>,
    wrap_width: Option<Pixels>,
    /// Left edge of the text.
    content_x: Pixels,
    visible: Vec<VisibleLine>,
    cursor_line: Option<Arc<Shaped>>,
    /// Top of the cursor's line in window coordinates.
    cursor_top: Pixels,
    /// The scrollbar's track and thumb, when the note overflows the view.
    scrollbar: Option<Scrollbar>,
    /// Time spent shaping the visible lines in the last frame.
    prepaint_ms: f64,
}

/// Vertical scrollbar geometry in window coordinates. Positions are line-based and fixed for a
/// given note and view, so no full layout pass is needed and the thumb keeps its size.
#[derive(Debug, Clone, Copy)]
struct Scrollbar {
    track: Bounds<Pixels>,
    thumb: Bounds<Pixels>,
    /// Lines the thumb can be dragged across: the last line the view can start at.
    scrollable_lines: usize,
}

impl Scrollbar {
    /// Lays the thumb out for a view starting `first` lines into `count`, where `last_top` is the
    /// last line the view can start at; `None` when everything fits.
    fn layout(
        track: Bounds<Pixels>,
        count: usize,
        first: f32,
        last_top: usize,
        fits: bool,
    ) -> Option<Scrollbar> {
        if fits || last_top == 0 || count <= last_top || track.size.height <= px(0.) {
            return None;
        }
        let track_h = track.size.height;
        let end_lines = count - last_top;
        let thumb_h = (track_h * (end_lines as f32 / count as f32))
            .max(px(SCROLLBAR_MIN_THUMB))
            .min(track_h);
        let scrollable_lines = last_top;
        let frac = (first / scrollable_lines as f32).clamp(0., 1.);
        let top = track.origin.y + (track_h - thumb_h) * frac;
        let inset = px(3.);
        Some(Scrollbar {
            track,
            thumb: Bounds::new(
                point(track.origin.x + inset, top),
                size(track.size.width - inset * 2., thumb_h),
            ),
            scrollable_lines,
        })
    }

    /// The first visible line for a thumb whose top is at `y`.
    fn line_for_thumb_top(&self, y: Pixels) -> usize {
        let room = self.track.size.height - self.thumb.size.height;
        if room <= px(0.) {
            return 0;
        }
        let frac = ((y - self.track.origin.y) / room).clamp(0., 1.);
        (frac * self.scrollable_lines as f32).round() as usize
    }
}

/// How many notes this editor keeps ready with their undo history while another note is on
/// screen. Tabs reuse one editor, so without this a tab switch would reload the note from disk
/// and Cmd+Z would find nothing to undo.
const PARKED_BUFFERS: usize = 16;

/// A note's buffer and undo history while a different note is on screen.
struct ParkedBuffer {
    name: SharedString,
    buf: TextBuffer,
}

/// Buffers of notes this editor has shown and moved away from, oldest first.
///
/// Tabs reuse one editor, so a tab switch used to reload the note from disk and drop its
/// undo history. Parking keeps that history: Cmd+Z and Cmd+Shift+Z still walk a note's
/// edits after moving to another tab and back.
#[derive(Default)]
struct ParkedBuffers {
    items: Vec<ParkedBuffer>,
}

impl ParkedBuffers {
    /// Keeps `buf` for `name`, replacing an older copy: the live buffer is the newer one.
    fn park(&mut self, name: SharedString, buf: TextBuffer) {
        if name.is_empty() {
            return;
        }
        if let Some(ix) = self.items.iter().position(|parked| parked.name == name) {
            self.items.remove(ix);
        }
        self.items.push(ParkedBuffer { name, buf });
        // Bound the notes kept ready; the oldest goes first.
        if self.items.len() > PARKED_BUFFERS {
            self.items.remove(0);
        }
    }

    /// Takes `name`'s parked buffer back. A clean buffer whose file changed while it was
    /// away is dropped: its edit offsets point into text that is no longer there. A dirty
    /// buffer stays, because its edits exist nowhere else.
    fn take(&mut self, name: &str, raw: &str) -> Option<TextBuffer> {
        let ix = self.items.iter().position(|parked| parked.name == name)?;
        let mut parked = self.items.remove(ix);
        if !parked.buf.is_dirty() && !parked.buf.matches_file(raw) {
            return None;
        }
        // The text is what the file holds now; refresh the fingerprint so a later save
        // does not mistake the same bytes for a change it never saw.
        if !parked.buf.is_dirty() {
            parked.buf.mark_on_disk(raw);
        }
        Some(parked.buf)
    }
}

pub struct Editor {
    focus_handle: FocusHandle,
    /// The vault-relative path of the file in the buffer, empty when no file is behind it; the
    /// shell paints its empty state and saves nothing then.
    pub name: SharedString,
    /// The text, line index, selections and undo history; the bytes written back all come from here.
    buf: TextBuffer,
    /// Buffers of notes this editor has shown and moved away from, oldest first. Bringing one
    /// back keeps its undo and redo stacks, so Cmd+Z still walks back over edits made before a
    /// tab switch.
    parked: ParkedBuffers,
    scroll_line: usize,
    /// Pixels of `scroll_line` scrolled above the top of the view.
    scroll_px: Pixels,
    /// Reveal the cursor in the next frame (set when no window was at hand).
    pending_reveal: bool,
    /// The pending reveal centres the cursor's row rather than scrolling the least that shows it.
    pending_center: bool,
    dragging: bool,
    /// Dragging the scrollbar thumb: the grab point's offset from its top.
    thumb_drag: Option<Pixels>,
    find: FindState,
    _subscriptions: Vec<Subscription>,
    highlights: Arc<Vec<Vec<HighlightSpan>>>,
    /// Syntax highlighting inside fenced blocks, per line, from the same parse.
    code_runs: Arc<Vec<Vec<CodeRun>>>,
    /// Live Preview's block widgets with the lines each covers, from the same parse.
    widgets: Arc<Vec<(Range<usize>, Widget)>>,
    /// Live Preview's code-block flairs by opening line, from that same parse; Source view paints none.
    flairs: Arc<Vec<Flair>>,
    /// The opening and closing fence lines of fenced blocks, from that same
    /// parse. Live Preview hides them unless a cursor touches the line.
    fence_lines: Arc<HashSet<usize>>,
    /// Source ranges of internal links that do not resolve, per line, from
    /// the same parse. Their runs are faded.
    unresolved_links: Arc<Vec<Vec<Range<usize>>>>,
    /// Height of each widget as last painted, by first line; an unpainted one is one row per line.
    widget_heights: HashMap<usize, Pixels>,
    /// The no-break spaces inline math is shaped as, with the font size they were measured at;
    /// `None` before the first frame, when inline math shows its source with the dollars hidden.
    spaces: Option<(Pixels, SpaceWidths)>,
    /// Measures a scripted run (`<sup>`, `<sub>`, `<small>`) of an inline HTML element.
    script_measure: Option<(Arc<WindowTextSystem>, Font)>,
    /// Resolves embeds for the widgets; `None` before a vault is open.
    embed_source: Option<Arc<dyn EmbedSource + Send + Sync>>,
    build_options: BuildOptions,
    /// The vault's `types.json`, for the type each property row shows.
    property_types: PropertyTypes,
    /// `propertiesInDocument`: the table, nothing, or the raw YAML.
    properties_in_document: PropertiesInDocument,
    /// The properties field being typed into; while open, the editor's keys go to it.
    property_field: Option<Field>,
    /// The pill a Backspace in the open list field selected, by item index. Obsidian's Backspace
    /// takes two presses, so the selection between them lives here with `property_field`.
    selected_pill: Option<usize>,
    /// Whether the properties block is collapsed.
    properties_folded: bool,
    /// Callouts whose fold state the reader flipped, by the model builder's per-note title id.
    callout_folds: HashSet<usize>,
    /// The lines that can fold, from the same parse as the highlights.
    foldables: Arc<Vec<Foldable>>,
    /// The heading and list folds of this note, resolved against `foldables` after every parse.
    folds: fold::Folds,
    /// The hidden line runs the folds come to, `(first, last)` inclusive.
    hidden: Vec<(usize, usize)>,
    /// A record restored from the store before the first parse delivered its foldables.
    pending_folds: Option<Vec<usize>>,
    /// The line under the pointer, for the fold indicator it reveals.
    hover_line: Option<usize>,
    /// The link page preview was last told the pointer is on, so a move along it reports nothing.
    hovered_link: Option<(usize, Range<usize>)>,
    /// The property whose type menu is open.
    property_menu: Option<String>,
    /// Whether the open property field belongs to the File properties pane rather than the note's
    /// own block; each surface draws the field only when it is its own.
    property_in_pane: bool,
    /// The table cell being typed into; like a properties field, the keys go to it while open.
    table_field: Option<CellEdit>,
    /// The row or column a handle press selected, and the handle drag in progress.
    table_select: Option<TableSelect>,
    table_drag: Option<TableDragView>,
    /// The note's inline title while being edited, entered by a click or Arrow Up from line 0.
    title_edit: Option<inline_field::Editing>,
    /// Where the open title was last painted, which a click is measured against.
    title_layout: Rc<RefCell<Option<inline_field::Layout>>>,
    title_hit: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The open autocompletion popup, with the rows it is offering.
    suggest: Option<SuggestState>,
    /// The host supplies Vault-backed suggestions and mutations.
    suggestion_source: Option<Arc<dyn SuggestionSource>>,
    /// Optional host bridge for file paths in the native clipboard, which GPUI does not expose.
    clipboard_file_reader: Option<Box<dyn Fn() -> Vec<std::path::PathBuf>>>,
    /// `newLinkFormat` and `useMarkdownLinks`, for the links it writes.
    link_options: suggest::Options,
    /// Slash commands are offered: `/` opens the command popup.
    slash_enabled: bool,
    /// The commands a slash popup lists, asked of the workspace and kept while open.
    slash_commands: Option<SlashCommands>,
    /// The undo depth before an accepted slash row took its `/query` out, so the removal and
    /// the command's writes become one undo step, as in Obsidian.
    slash_undo_from: Option<usize>,
    generation: u64,
    pub stats: ParseStats,
    layout: Layout,
    palette: Palette,
    pending_parse: Option<Task<()>>,
    /// An edit arrived while a parse was running; parse again when it lands.
    parse_queued: bool,
    readable_line_length: bool,
    /// `showInlineTitle`: the note's name at h1 size in the header above line 0.
    show_inline_title: bool,
    /// The wrapped inline title's measured height. A long title takes two or
    /// more h1 lines; the header must reserve all of them.
    inline_title_height: Pixels,
    /// Live Preview: markers hidden and constructs rendered in place, except where the cursor is.
    live_preview: bool,
    /// Enter continues list and quote markers (`smartIndentList`).
    smart_indent_list: bool,
    /// Tab inserts a tab (`useTab`) or `tab_size` spaces.
    use_tab: bool,
    tab_size: u8,
    /// Files from outside the app being dragged over the editor.
    drop_hover: Option<Vec<std::path::PathBuf>>,
    /// `showLineNumber`, `showIndentGuide` and `rightToLeft`: what to draw beside the text.
    chrome: gutter::Chrome,
    /// Shaping time per painted frame since the note was opened.
    pub frame_samples: Sample,
    /// Parse time per completed decoration pass since the note was opened.
    pub parse_samples: Sample,
    /// Edit-to-decoration latency, including waiting for the background thread.
    pub parse_latency: Sample,
    /// What the host draws under the note's last line, such as the in-document backlinks block;
    /// built at prepaint, so it reads the host's state for that frame.
    footer: Option<crate::reading::view::FooterBuilder>,
    /// The footer's height as last laid out; for scroll maths it belongs to the last line.
    footer_height: Pixels,
    /// Where the footer was last painted: a press there is the footer's.
    footer_hit: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The footer came out shorter than last frame: clamp the scroll once laid out.
    footer_shrank: bool,
}

impl EventEmitter<EditorEvent> for Editor {}

impl Editor {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Editor {
        let query = cx.new(|cx| TextInput::new("Find", cx));
        let replacement = cx.new(|cx| TextInput::new("Replace", cx));
        let subscriptions =
            vec![
                cx.subscribe_in(&query, window, |this, _, event: &InputEvent, window, cx| {
                    match event {
                        InputEvent::Changed => this.query_changed(cx),
                        InputEvent::Submit => this.find_step(true, cx),
                        InputEvent::Cancel => this.close_find(&CloseFind, window, cx),
                        InputEvent::Up | InputEvent::Down => {}
                    }
                }),
                cx.subscribe_in(
                    &replacement,
                    window,
                    |this, _, event: &InputEvent, window, cx| match event {
                        InputEvent::Submit => this.replace_next(cx),
                        InputEvent::Cancel => this.close_find(&CloseFind, window, cx),
                        InputEvent::Changed | InputEvent::Up | InputEvent::Down => {}
                    },
                ),
            ];
        Editor {
            focus_handle: cx.focus_handle(),
            find: FindState {
                open: false,
                replace_shown: false,
                query,
                replacement,
                opts: find::Options::default(),
                matches: Vec::new(),
                current: None,
            },
            _subscriptions: subscriptions,
            // A view with no file yet belongs to none; a placeholder name would make the shell
            // mount this editor on launch and take typing that nothing saves.
            name: SharedString::default(),
            buf: TextBuffer::new(),
            parked: ParkedBuffers::default(),
            scroll_line: 0,
            scroll_px: px(0.),
            pending_reveal: false,
            pending_center: false,
            dragging: false,
            thumb_drag: None,
            highlights: Arc::new(vec![Vec::new()]),
            code_runs: Arc::new(vec![Vec::new()]),
            widgets: Arc::new(Vec::new()),
            flairs: Arc::new(Vec::new()),
            fence_lines: Arc::new(HashSet::new()),
            unresolved_links: Arc::new(Vec::new()),
            widget_heights: HashMap::new(),
            spaces: None,
            script_measure: None,
            embed_source: None,
            build_options: BuildOptions::default(),
            property_types: PropertyTypes::default(),
            properties_in_document: PropertiesInDocument::default(),
            property_field: None,
            selected_pill: None,
            properties_folded: false,
            callout_folds: HashSet::new(),
            foldables: Arc::new(Vec::new()),
            folds: fold::Folds::default(),
            hidden: Vec::new(),
            pending_folds: None,
            hover_line: None,
            hovered_link: None,
            property_menu: None,
            property_in_pane: false,
            table_field: None,
            table_select: None,
            table_drag: None,
            title_edit: None,
            title_layout: Rc::new(RefCell::new(None)),
            title_hit: Rc::new(Cell::new(None)),
            footer: None,
            footer_height: px(0.),
            footer_hit: Rc::new(Cell::new(None)),
            footer_shrank: false,
            suggest: None,
            suggestion_source: None,
            clipboard_file_reader: None,
            link_options: suggest::Options::default(),
            slash_enabled: false,
            slash_commands: None,
            slash_undo_from: None,
            generation: 0,
            stats: ParseStats::default(),
            layout: Layout::default(),
            palette: Palette::default(),
            pending_parse: None,
            parse_queued: false,
            readable_line_length: true,
            show_inline_title: true,
            inline_title_height: px(0.),
            live_preview: false,
            smart_indent_list: true,
            use_tab: true,
            tab_size: 4,
            drop_hover: None,
            chrome: gutter::Chrome::default(),
            frame_samples: Sample::default(),
            parse_samples: Sample::default(),
            parse_latency: Sample::default(),
        }
    }

    /// Keeps the note on screen in `parked` so moving back to it restores the buffer rather
    /// than reloading it. A blank name is no file and is not worth keeping.
    fn park_buffer(&mut self) {
        if self.name.is_empty() {
            return;
        }
        let name = self.name.clone();
        let buf = std::mem::replace(&mut self.buf, TextBuffer::new());
        self.parked.park(name, buf);
    }

    /// Takes `name`'s parked buffer back, if it still describes the file on disk (or holds
    /// edits nothing else has seen).
    fn take_parked(&mut self, name: &str, raw: &str) -> Option<TextBuffer> {
        self.parked.take(name, raw)
    }

    /// Replaces the buffer with a file's raw text, remembering its BOM and line endings.
    ///
    /// A tab switch reuses this editor: the note being left keeps its buffer and undo history
    /// in `parked`, and moving back to it restores them instead of reloading from disk.
    pub fn set_text(&mut self, name: impl Into<SharedString>, raw: String, cx: &mut Context<Self>) {
        let name = name.into();
        if name != self.name {
            self.park_buffer();
            let buf = self.take_parked(&name, &raw);
            self.name = name;
            self.buf = buf.unwrap_or_else(|| {
                let mut buf = TextBuffer::new();
                buf.load(&raw);
                buf
            });
        } else {
            self.buf.load(&raw);
        }
        self.suggest = None;
        self.table_field = None;
        self.title_edit = None;
        // Fold ids are per-note counters, so another note's would collapse
        // whichever callout happened to land on the same number.
        self.callout_folds.clear();
        self.foldables = Arc::new(Vec::new());
        self.folds = fold::Folds::default();
        self.hidden.clear();
        self.pending_folds = None;
        self.hover_line = None;
        self.hovered_link = None;
        // The last frame's layout names lines of the note that was open. A
        // pointer event can arrive before the next paint replaces it, and a
        // line past this note's end would index the buffer out of bounds.
        self.layout = Layout::default();
        self.properties_folded = false;
        // A restored parked buffer still holds the selections it had when it left the
        // screen (and a fresh one has none); either way the caret starts at the top.
        self.buf.set_cursor(0, None);
        self.buf.forget_planted();
        self.widgets = Arc::new(Vec::new());
        self.flairs = Arc::new(Vec::new());
        self.fence_lines = Arc::new(HashSet::new());
        self.unresolved_links = Arc::new(Vec::new());
        self.widget_heights.clear();
        self.scroll_line = 0;
        self.scroll_px = px(0.);
        self.frame_samples = Sample::default();
        self.parse_samples = Sample::default();
        self.parse_latency = Sample::default();
        // The matches point into the note that was open; drop them rather
        // than let the panel count or step through another note's offsets.
        self.find.matches.clear();
        self.find.current = None;
        self.refresh_matches(cx);
        self.request_parse(cx);
        cx.notify();
    }

    /// The buffer's file moved: keep the text, remember the new path.
    pub fn set_name(&mut self, name: impl Into<SharedString>) {
        self.name = name.into();
    }

    /// Replaces the buffer after the file changed on disk, keeping cursor and scroll (clamped).
    pub fn reload(&mut self, raw: String, cx: &mut Context<Self>) {
        let (head, anchor) = (self.buf.head, self.buf.anchor);
        self.suggest = None;
        self.table_field = None;
        self.title_edit = None;
        self.buf.load(&raw);
        self.buf.head = self.buf.clamp_offset(head);
        self.buf.anchor = self.buf.clamp_offset(anchor);
        self.scroll_line = self.scroll_line.min(self.line_count() - 1);
        // The layout was measured against the old text; a pointer event before
        // the next paint must not map onto lines the new text does not have.
        self.layout = Layout::default();
        self.hover_line = None;
        self.hovered_link = None;
        self.request_parse(cx);
        cx.notify();
    }

    /// The bytes to write back: the buffer with the file's original line endings and BOM.
    pub fn file_contents(&self) -> String {
        self.buf.file_contents()
    }

    pub fn is_dirty(&self) -> bool {
        self.buf.is_dirty()
    }

    /// The buffer's text, `\n`-ended without the BOM; the reading view is rebuilt from it.
    pub fn text(&self) -> &str {
        self.buf.text()
    }

    /// Test-only browser bridge used to verify the production editor's input path.
    #[cfg(all(feature = "browser-test", target_arch = "wasm32"))]
    fn publish_browser_test_state(&self) {
        use wasm_bindgen::JsValue;
        let state = js_sys::Object::new();
        let selection = self.buf.selection();
        for (key, value) in [
            ("text", JsValue::from_str(self.buf.text())),
            ("source", JsValue::from_str(&self.buf.file_contents())),
            ("head", JsValue::from_f64(self.buf.head as f64)),
            ("anchor", JsValue::from_f64(self.buf.anchor as f64)),
            ("selectionStart", JsValue::from_f64(selection.start as f64)),
            ("selectionEnd", JsValue::from_f64(selection.end as f64)),
            ("dirty", JsValue::from_bool(self.buf.is_dirty())),
        ] {
            let _ = js_sys::Reflect::set(&state, &JsValue::from_str(key), &value);
        }
        let _ = js_sys::Reflect::set(
            &js_sys::global(),
            &JsValue::from_str("__tftEditorState"),
            &state,
        );
    }

    /// Whether `raw` is this buffer, ignoring the BOM and line endings normalized away.
    pub fn matches_file(&self, raw: &str) -> bool {
        self.buf.matches_file(raw)
    }

    /// Records that `contents` is what the file now holds.
    pub fn mark_saved(&mut self, contents: &str) {
        self.buf.mark_saved();
        self.buf.mark_on_disk(contents);
    }

    /// Whether `raw` is the bytes this note was loaded from or last saved as; the vault is the
    /// source of truth, so a save finding anything else backs off.
    pub fn disk_unchanged(&self, raw: &str) -> bool {
        self.buf.disk_unchanged(raw)
    }

    pub fn set_readable_line_length(&mut self, on: bool) {
        self.readable_line_length = on;
    }

    pub fn set_show_inline_title(&mut self, on: bool) {
        self.show_inline_title = on;
    }

    /// `showLineNumber`, `showIndentGuide` and `rightToLeft`; they take effect next frame.
    pub fn set_chrome(&mut self, chrome: gutter::Chrome, cx: &mut Context<Self>) {
        if self.chrome != chrome {
            self.chrome = chrome;
            cx.notify();
        }
    }

    /// The room the footer takes under `line`: its height on the last
    /// line, nothing on any other.
    fn trail_of(&self, line: usize) -> Pixels {
        if self.footer.is_some() && line + 1 >= self.line_count() {
            self.footer_height
        } else {
            px(0.)
        }
    }

    /// The inline title over the text, if the setting and the file give one.
    fn inline_title(&self) -> Option<&str> {
        crate::reading::view::shown_title(self.show_inline_title, Some(&self.name))
    }

    /// The top padding plus the inline title, the same height as the reading view's header row
    /// so line 0 sits at one y in both editing views; for scroll maths it belongs to line 0.
    fn header_height(&self) -> Pixels {
        let base = f32::from(self.layout.font_size);
        if self.inline_title().is_none() {
            return px(crate::reading::view::header_height(base, false));
        }
        let (size, _, line_height) = crate::theme::heading_style(1);
        let h1 = base * size;
        let title_h = if self.inline_title_height > px(0.) {
            self.inline_title_height
        } else {
            px(h1 * line_height)
        };
        px(crate::reading::view::HEADER_TOP + f32::from(title_h) + h1 * 0.5)
    }

    /// The top of the row `row_px` into `line`; line 0's rows sit under the header.
    fn row_top(&self, line: usize, row_px: Pixels) -> Pixels {
        if line == 0 {
            row_px + self.header_height()
        } else {
            row_px
        }
    }

    /// Switches between Live Preview and Source view; switching to Live Preview parses again.
    pub fn set_live_preview(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.live_preview != on {
            self.live_preview = on;
            self.pending_reveal = true;
            if on {
                self.request_parse(cx);
            }
            cx.notify();
        }
    }

    /// Where Live Preview's embeds come from, and the vault's rendering settings.
    pub fn set_vault(
        &mut self,
        source: Option<Arc<dyn EmbedSource + Send + Sync>>,
        opts: BuildOptions,
        cx: &mut Context<Self>,
    ) {
        self.embed_source = source;
        self.build_options = opts;
        self.request_parse(cx);
    }

    /// Loads a workspace document and applies its persisted reading/editor
    /// mode before parsing, so restored Live Preview tabs render consistently.
    pub fn set_workspace_document(
        &mut self,
        name: impl Into<SharedString>,
        raw: String,
        mode: crate::ViewMode,
        cx: &mut Context<Self>,
    ) {
        self.live_preview = mode == crate::ViewMode::LivePreview;
        self.set_text(name, raw, cx);
    }

    /// Replaces a workspace document's buffer while keeping the current byte
    /// selection in place. Used when another shared view edits the same note.
    pub fn set_workspace_document_preserving_selection(
        &mut self,
        name: impl Into<SharedString>,
        raw: String,
        mode: crate::ViewMode,
        cx: &mut Context<Self>,
    ) {
        let selection = self.selection();
        self.set_workspace_document(name, raw, mode, cx);
        self.buf.collapse_cursors();
        self.buf.anchor = self.buf.clamp_offset(selection.start);
        self.buf.head = self.buf.clamp_offset(selection.end);
        self.buf.goal = None;
        self.buf.marked = None;
        self.update_suggest(false, cx);
        self.pending_reveal = true;
        cx.notify();
    }

    /// Live Preview's **Edit this block** over a Mermaid diagram: the caret goes to the widget's
    /// first line, as a click on any other widget does.
    fn edit_block(&mut self, line: usize, cx: &mut Context<Self>) {
        let line = line.min(self.line_count() - 1);
        self.buf.collapse_cursors();
        self.buf.head = self.buf.line_starts()[line];
        self.buf.anchor = self.buf.head;
        self.buf.goal = None;
        self.buf.marked = None;
        cx.notify();
    }

    /// New render options (`strictLineBreaks` changed in Settings); the widgets are rebuilt.
    pub fn set_build_options(&mut self, opts: BuildOptions, cx: &mut Context<Self>) {
        if self.build_options != opts {
            self.build_options = opts;
            self.request_parse(cx);
        }
    }

    /// Installs a host bridge for clipboard file paths that GPUI does not expose.
    pub fn set_clipboard_file_reader(
        &mut self,
        reader: impl Fn() -> Vec<std::path::PathBuf> + 'static,
    ) {
        self.clipboard_file_reader = Some(Box::new(reader));
    }

    /// The vault's `types.json`, for the properties widget's type glyphs.
    pub fn set_property_types(&mut self, types: PropertyTypes) {
        self.property_types = types;
    }

    /// `propertiesInDocument` from `app.json`.
    pub fn set_properties_in_document(&mut self, mode: PropertiesInDocument) {
        self.properties_in_document = mode;
    }

    /// Sets the platform host that supplies Vault-backed link suggestions.
    pub fn set_suggestion_source(&mut self, source: Option<Arc<dyn SuggestionSource>>) {
        self.suggestion_source = source;
    }

    /// `newLinkFormat` and `useMarkdownLinks`: the shape of the links a suggestion writes.
    pub fn set_link_options(&mut self, opts: suggest::Options) {
        self.link_options = opts;
    }

    /// Whether `/` offers commands.
    pub fn set_slash_enabled(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.slash_enabled != on {
            self.slash_enabled = on;
            if !on && self.slash_commands.is_some() {
                self.close_suggest(cx);
            }
        }
    }

    /// The workspace's answer to [`EditorEvent::SlashCommands`]: what the palette would list right
    /// now, in its order. The popup opens on it if the `/` is still there.
    pub fn open_slash(&mut self, commands: SlashCommands, cx: &mut Context<Self>) {
        self.slash_commands = Some(commands);
        self.update_suggest(true, cx);
    }

    /// The workspace ran the command an accepted row named: its removal and edits are one undo step.
    pub fn finish_slash_command(&mut self) {
        if let Some(depth) = self.slash_undo_from.take() {
            self.buf.merge_undo_from(depth);
        }
    }

    pub fn set_indent_options(&mut self, smart_indent_list: bool, use_tab: bool, tab_size: u8) {
        self.smart_indent_list = smart_indent_list;
        self.use_tab = use_tab;
        self.tab_size = tab_size;
    }

    /// Auto-pairing left the Settings window, fixed on for both brackets and Markdown syntax.
    fn auto_pair(&self) -> autopair::Options {
        autopair::Options {
            brackets: crate::fixed::AUTO_PAIR_BRACKETS,
            markdown: crate::fixed::AUTO_PAIR_MARKDOWN,
        }
    }

    /// How many Live Preview table widgets the last parse produced. Exposed
    /// for browser tests, which cannot read the GPUI canvas.
    pub fn table_widget_count(&self) -> usize {
        self.widgets
            .iter()
            .filter(|(_, widget)| matches!(widget.block, RBlock::Table { .. }))
            .count()
    }

    /// Whether `cmd` would do anything at the cursor; the palette lists a table command only then.
    pub fn table_command_applies(&self, cmd: TableCommand) -> bool {
        self.table_command_target(cmd)
            .is_some_and(|at| table::applies(&at, cmd))
    }

    /// Runs one of Obsidian's table commands at the cursor, rewriting the whole table.
    pub fn table_command(
        &mut self,
        cmd: TableCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let selected = self.table_select.filter(|s| match s.axis {
            TableAxis::Row => matches!(
                cmd,
                TableCommand::RowBefore
                    | TableCommand::RowAfter
                    | TableCommand::RowUp
                    | TableCommand::RowDown
                    | TableCommand::RowCopy
                    | TableCommand::RowDelete
            ),
            TableAxis::Col => matches!(
                cmd,
                TableCommand::ColBefore
                    | TableCommand::ColAfter
                    | TableCommand::ColLeft
                    | TableCommand::ColRight
                    | TableCommand::ColCopy
                    | TableCommand::ColDelete
                    | TableCommand::AlignLeft
                    | TableCommand::AlignCenter
                    | TableCommand::AlignRight
            ),
        });
        let keep = selected.map(|s| s.table..s.table);
        let moved = self.commit_table_field(Some(window), cx, keep);
        let at = if let Some(selected) = selected {
            let offset = moved.map_or(selected.table, |range| range.start);
            table::table_at(self.buf.text(), offset).map(|mut at| {
                match selected.axis {
                    TableAxis::Row => at.row = selected.index.min(at.table.rows.len() - 1),
                    TableAxis::Col => at.col = selected.index.min(at.table.columns() - 1),
                }
                at
            })
        } else {
            table::table_at(self.buf.text(), self.buf.head)
        };
        let changed = if let Some(at) = at {
            if let Some(edit) = table::apply(&at, cmd) {
                self.edit(at.span, &edit.text, EditKind::Other, Some(window), cx);
                true
            } else {
                false
            }
        } else {
            false
        };
        if !changed {
            return false;
        }
        self.table_select = None;
        self.table_drag = None;
        true
    }

    fn table_command_target(&self, cmd: TableCommand) -> Option<table::TableAt> {
        let Some(selected) = self.table_select else {
            return table::table_at(self.buf.text(), self.buf.head);
        };
        let row_command = matches!(
            cmd,
            TableCommand::RowBefore
                | TableCommand::RowAfter
                | TableCommand::RowUp
                | TableCommand::RowDown
                | TableCommand::RowCopy
                | TableCommand::RowDelete
        );
        let col_command = matches!(
            cmd,
            TableCommand::ColBefore
                | TableCommand::ColAfter
                | TableCommand::ColLeft
                | TableCommand::ColRight
                | TableCommand::ColCopy
                | TableCommand::ColDelete
                | TableCommand::AlignLeft
                | TableCommand::AlignCenter
                | TableCommand::AlignRight
        );
        let matches_selection = (row_command && selected.axis == TableAxis::Row)
            || (col_command && selected.axis == TableAxis::Col);
        if !matches_selection {
            return table::table_at(self.buf.text(), self.buf.head);
        }
        let mut at = table::table_at(self.buf.text(), selected.table)?;
        match selected.axis {
            TableAxis::Row => at.row = selected.index.min(at.table.rows.len() - 1),
            TableAxis::Col => at.col = selected.index.min(at.table.columns() - 1),
        }
        Some(at)
    }

    /// `editor:insert-table`: an empty two-by-two table after the cursor's line.
    pub fn insert_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.buf.insert_table() {
            self.after_edit(Some(window), cx);
        }
    }

    /// One of Obsidian's formatting toggles: wraps each selection in `marker`, or takes it off.
    pub fn toggle_wrap(&mut self, marker: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.buf.toggle_wrap(marker) {
            self.after_edit(Some(window), cx);
        }
    }

    /// `editor:toggle-checklist-status` (Mod+L): a checkbox on every selected line that has none,
    /// or the one it has flipped, writing the same bytes a click on the checkbox writes.
    pub fn toggle_checklist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.buf.toggle_checklist() {
            self.after_edit(Some(window), cx);
        }
    }

    /// `editor:cycle-list-checklist`: bullet, `[ ]`, `[x]`, bullet.
    pub fn cycle_checklist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.buf.cycle_checklist() {
            self.after_edit(Some(window), cx);
        }
    }

    /// `editor:toggle-highlight-<colour>`: a highlight with its colour emoji after the opening `==`.
    pub fn toggle_highlight(
        &mut self,
        color: Option<tft_markdown::HighlightColor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buf.toggle_wrap_colored("==", color) {
            self.after_edit(Some(window), cx);
        }
    }

    /// `editor:clear-formatting`: the markers inside the selection go.
    pub fn clear_formatting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.buf.clear_formatting() {
            self.after_edit(Some(window), cx);
        }
    }

    /// One of the six insert-block commands at the caret.
    pub fn insert_block(&mut self, kind: BlockInsert, window: &mut Window, cx: &mut Context<Self>) {
        if self.buf.insert_block(kind) {
            self.after_edit(Some(window), cx);
        }
    }

    /// `editor:set-heading-<n>`: rewrites the selected lines' `#`s.
    pub fn set_heading(&mut self, level: u8, window: &mut Window, cx: &mut Context<Self>) {
        if self.buf.set_heading(level) {
            self.after_edit(Some(window), cx);
        }
    }

    /// `editor:toggle-bullet-list`, `-numbered-list` and `-blockquote`.
    pub fn toggle_line_prefix(
        &mut self,
        kind: LinePrefix,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buf.toggle_line_prefix(kind) {
            self.after_edit(Some(window), cx);
        }
    }

    /// `editor:delete-paragraph`.
    pub fn delete_paragraph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.buf.delete_paragraph() {
            self.after_edit(Some(window), cx);
        }
    }

    /// `editor:swap-line-up` and `-down`.
    pub fn swap_lines(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.buf.swap_lines(up) {
            self.after_edit(Some(window), cx);
        }
    }

    /// `editor:insert-link`, `-wikilink` and `-embed`: the link shape around the selection, with
    /// the caret where the target is typed, which is where `after_edit` opens the popup.
    pub fn insert_link(&mut self, kind: LinkSyntax, window: &mut Window, cx: &mut Context<Self>) {
        if self.buf.insert_link(kind) {
            self.after_edit(Some(window), cx);
        }
    }

    /// `editor:indent-list` and `-unindent-list`: the same step Tab and Shift+Tab take.
    pub fn indent_list(&mut self, indent: bool, window: &mut Window, cx: &mut Context<Self>) {
        let moved = if indent {
            self.buf
                .indent(self.use_tab, self.tab_size, self.smart_indent_list)
        } else {
            self.buf
                .outdent(self.use_tab, self.tab_size, self.smart_indent_list)
        };
        if moved {
            self.after_edit(Some(window), cx);
        }
    }

    /// The link under the cursor, for a caller that opens it somewhere else.
    pub fn link_target_at_cursor(&self) -> Option<LinkTarget> {
        let cursor = self.cursor();
        // Not `rendered_only`: a cursor inside a link is what makes Live Preview reveal its source.
        self.link_at(cursor.line, cursor.col, false)
    }

    /// Types `text` at the cursor the way a keystroke does, one character at a time through the
    /// same insertion, so `--type` and the control socket cannot disagree with typing.
    pub fn type_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_apply(cx, |f| f.insert(text)) {
            return;
        }
        if let Some(field) = self.active_field() {
            field.insert(text);
            cx.notify();
            return;
        }
        let mut utf8 = [0u8; 4];
        for ch in text.chars() {
            self.type_char(ch.encode_utf8(&mut utf8), EditKind::Typing, window, cx);
        }
    }

    /// Writes `text` at every cursor as one undo step; how templates and the date commands write.
    pub fn insert_at_cursors(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.buf.insert_at_cursors(text) {
            self.after_edit(Some(window), cx);
        }
    }

    /// Replaces `range` with `text` as one undo step, the caret left after it: what an extraction
    /// leaves where the text was, an empty `text` included (`replacementText: none` just cuts).
    pub fn replace_range(
        &mut self,
        range: Range<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cursor = range.start + text.len();
        self.buf.apply_edits(
            vec![(range, text.to_string())],
            Cursors::at(cursor),
            EditKind::Other,
        );
        self.after_edit(Some(window), cx);
    }

    /// Replaces several non-overlapping ascending ranges in one undo step. The caret moves by what
    /// the edits before it added or took away; one inside a replaced range goes to its end.
    pub fn replace_ranges(
        &mut self,
        edits: Vec<(Range<usize>, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if edits.is_empty() {
            return;
        }
        let head = self.buf.selection().end;
        let mut delta: isize = 0;
        let mut inside = None;
        for (range, text) in &edits {
            if range.end <= head {
                delta += text.len() as isize - range.len() as isize;
            } else {
                if range.start < head {
                    inside = Some((range.start as isize + delta) as usize + text.len());
                }
                break;
            }
        }
        let cursor = inside.unwrap_or((head as isize + delta).max(0) as usize);
        self.buf
            .apply_edits(edits, Cursors::at(cursor), EditKind::Other);
        self.after_edit(Some(window), cx);
    }

    /// Presses keys by name, for `--press`, so a screenshot can show what a keystroke leaves behind.
    pub fn press_keys(&mut self, keys: &str, window: &mut Window, cx: &mut Context<Self>) {
        for key in keys.split(',') {
            match key.trim() {
                "down" => {
                    self.move_down(&MoveDown, window, cx);
                }
                "up" => {
                    self.move_up(&MoveUp, window, cx);
                }
                "tab" => self.tab(&Tab, window, cx),
                "shift-tab" => self.outdent(&Outdent, window, cx),
                "shift-enter" => self.newline_plain(&NewlinePlain, window, cx),
                "escape" => self.close_find(&CloseFind, window, cx),
                _ => self.newline(&Newline, window, cx),
            }
        }
    }

    /// Opens cell `ix` of the first table in the note for editing, for `--cell`.
    pub fn edit_cell(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(span) = table::tables(self.buf.text())
            .first()
            .and_then(|t| table::table_at(self.buf.text(), t.start))
            .and_then(|at| at.cells.iter().flatten().nth(ix).cloned())
        else {
            return;
        };
        self.table_action(TableAction::Edit { span, cursor: None }, window, cx);
    }

    /// One step of the self-driving stress run: types, breaks lines, pages and jumps, only faster.
    pub fn stress_step(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        match step % 16 {
            0..=5 => self.replace_text_in_range(None, "word ", window, cx),
            6 => self.newline(&Newline, window, cx),
            7 => self.page_down(&PageDown, window, cx),
            8 => self.move_down(&MoveDown, window, cx),
            9 => self.backspace(&Backspace, window, cx),
            10 => {
                let line = (step * 7919) % self.line_count();
                let at = self.buf.line_starts()[line];
                self.move_to(at, false, window, cx);
            }
            11 => self.move_up(&MoveUp, window, cx),
            12 => self.select_line_end(&SelectLineEnd, window, cx),
            13 => self.select_down(&SelectDown, window, cx),
            14 => self.delete(&Delete, window, cx),
            _ => self.undo(&Undo, window, cx),
        }
    }

    /// Summary of the stress run for the terminal.
    pub fn report(&self) -> String {
        format!(
            "frames {}: shape mean {:.2} ms, max {:.2} ms\nparses {}: parse mean {:.1} ms, max {:.1} ms\nedit-to-decoration latency mean {:.1} ms, max {:.1} ms\n{} lines, {} KB, {} spans",
            self.frame_samples.count,
            self.frame_samples.mean_ms(),
            self.frame_samples.max_ms,
            self.parse_samples.count,
            self.parse_samples.mean_ms(),
            self.parse_samples.max_ms,
            self.parse_latency.mean_ms(),
            self.parse_latency.max_ms,
            self.line_count(),
            self.stats.bytes / 1024,
            self.stats.spans
        )
    }

    pub fn cursor(&self) -> Cursor {
        self.buf.cursor()
    }

    /// The primary selection's byte range, empty at the cursor when nothing is selected.
    pub fn selection(&self) -> Range<usize> {
        self.buf.selection()
    }

    /// How many cursors there are (one unless Find all or Alt+click added more).
    pub fn cursor_count(&self) -> usize {
        self.buf.cursor_count()
    }

    pub fn line_count(&self) -> usize {
        self.buf.line_count()
    }

    /// Milliseconds the last frame spent shaping visible lines.
    pub fn prepaint_ms(&self) -> f64 {
        self.layout.prepaint_ms
    }

    // ----- the control socket ---------------------------------------------------

    /// The `editor` part of the control socket's state dump, read back out of the buffer and the
    /// last frame's layout so a dump cannot disagree with the keystrokes before it.
    pub fn describe(&self, text: bool, cx: &App) -> serde_json::Value {
        let cursor = self.buf.cursor();
        let sel = self.buf.selection();
        let (first, last) = self.visible_line_range();
        let mut out = serde_json::json!({
            "name": self.name.to_string(),
            "live_preview": self.live_preview,
            "dirty": self.buf.is_dirty(),
            "cursor": {"line": cursor.line, "col": cursor.col, "offset": self.buf.head},
            "selection": [sel.start, sel.end],
            "cursors": self.buf.cursor_count(),
            "scroll": {"line": self.scroll_line, "px": f32::from(self.scroll_px)},
            "visible_lines": [first, last],
            "line_count": self.buf.line_count(),
            "folds": self.folds.record(&self.foldables).iter().map(|(from, to)| serde_json::json!({"from": from, "to": to})).collect::<Vec<_>>(),
            "foldable_lines": self.foldables.iter().map(|f| f.line).collect::<Vec<_>>(),
            "field": self.field_kind(),
            "parsing": self.is_parsing(),
            "find": {
                "open": self.find.open,
                "replace": self.find.replace_shown,
                "query": self.find.query.read(cx).text(),
                "replacement": self.find.replacement.read(cx).text(),
                "matches": self.find.matches.len(),
                "current": self.find.current,
                "case": self.find.opts.match_case,
                "regex": self.find.opts.regex,
            },
            "suggest": self.describe_suggest(),
        });
        if text {
            out["text"] = serde_json::Value::String(self.buf.text().to_string());
        }
        out
    }

    /// The open autocompletion popup's kind, query and rows. The popup keeps only the rows and
    /// columns, so the kind and query come from asking the trigger about those columns again.
    fn describe_suggest(&self) -> Option<serde_json::Value> {
        let s = self.suggest.as_ref()?;
        let line = if s.line < self.buf.line_count() {
            self.buf.line_text(s.line)
        } else {
            ""
        };
        let replaced = line.get(s.range.clone()).unwrap_or_default();
        if s.slash {
            let query = suggest::slash_trigger(line, s.range.end.min(line.len()))
                .map(|t| t.query)
                .unwrap_or_default();
            return Some(serde_json::json!({
                "kind": "slash",
                "query": query,
                "selected": s.selected,
                "rows": s.items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
            }));
        }
        let t = suggest::trigger(line, s.range.end.min(line.len()));
        let kind = match t.as_ref().map(|t| t.kind) {
            Some(suggest::Kind::Link) => "link",
            Some(suggest::Kind::Embed) => "embed",
            Some(suggest::Kind::Tag) => "tag",
            None if replaced.starts_with("![[") => "embed",
            None if replaced.starts_with("[[") => "link",
            None => "tag",
        };
        Some(serde_json::json!({
            "kind": kind,
            "query": t.map(|t| t.query).unwrap_or_default(),
            "selected": s.selected,
            "rows": s.items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
        }))
    }

    /// Puts the cursor at `offset` and reveals it on the next frame. Navigation often starts
    /// outside the editor with no window to compute the scroll, so `pending_reveal` defers it.
    pub fn reveal_offset(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.buf.collapse_cursors();
        let offset = self.buf.clamp_offset(offset);
        self.buf.anchor = offset;
        self.buf.head = offset;
        self.buf.goal = None;
        self.buf.marked = None;
        self.update_suggest(false, cx);
        self.pending_reveal = true;
        cx.notify();
    }

    /// Puts the caret at the buffer offset under a window point; `false` while nothing is laid out.
    pub fn caret_at_point(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(at) = self.offset_at_point(window, position) else {
            return false;
        };
        self.set_selection_range(at, at, window, cx);
        true
    }

    pub fn set_selection_range(
        &mut self,
        start: usize,
        end: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buf.collapse_cursors();
        self.buf.anchor = self.buf.clamp_offset(start);
        self.buf.head = self.buf.clamp_offset(end);
        self.buf.goal = None;
        self.buf.marked = None;
        // Like any other cursor move: refresh an open popup, close it once the cursor leaves.
        self.update_suggest(false, cx);
        self.reveal_cursor(window);
        cx.notify();
    }

    /// Whether a decoration pass is in flight or queued for an edit that landed while it ran;
    /// nothing waiting on the editor is settled until this is false.
    pub fn is_parsing(&self) -> bool {
        self.pending_parse.is_some() || self.parse_queued
    }

    /// Which find field has the keys, when one does. Both share a key context, so the editor,
    /// which owns the handles, is asked rather than the focus path.
    pub fn find_focus(&self, window: &Window, cx: &App) -> Option<&'static str> {
        if self.find.query.focus_handle(cx).is_focused(window) {
            Some("find-query")
        } else if self.find.replacement.focus_handle(cx).is_focused(window) {
            Some("find-replacement")
        } else {
            None
        }
    }

    /// The field the keys are going to while one is open: a property row's or a table cell's.
    pub fn field_kind(&self) -> Option<&'static str> {
        if self.title_edit.is_some() {
            Some("title")
        } else if self.property_field.is_some() {
            Some("property")
        } else if self.table_field.is_some() {
            Some("cell")
        } else {
            None
        }
    }

    /// First and last line painted in the last frame; before the first paint the scroll anchor.
    pub fn visible_line_range(&self) -> (usize, usize) {
        match (self.layout.visible.first(), self.layout.visible.last()) {
            (Some(first), Some(last)) => (first.line, last.line),
            _ => (self.scroll_line, self.scroll_line),
        }
    }

    /// The focus handle itself, so the workspace can tell whether focus is this editor's.
    pub fn focus_handle_ref(&self) -> &FocusHandle {
        &self.focus_handle
    }

    // ----- shaping outside a frame ----------------------------------------------

    /// The parts of the selections on `line`, line-relative; Live Preview reveals what they touch.
    ///
    /// A construct that crosses a soft line break is one span per line with
    /// one id, so a selection on one of its lines also reveals the others:
    /// the closing `*` of `*a\nb*` shows while the cursor is on `a`.
    fn touches_on_line(&self, line: usize) -> Vec<Range<usize>> {
        // A pointer event can still be looking at the previous layout's line.
        if line >= self.buf.line_count() {
            return Vec::new();
        }
        let range = self.buf.line_range(line);
        let mut out = Vec::new();
        let primary = Sel {
            anchor: self.buf.anchor,
            head: self.buf.head,
            goal: None,
        };
        let selections: Vec<Sel> = std::iter::once(primary)
            .chain(self.buf.extra.iter().copied())
            .collect();
        let mut touched: Vec<usize> = Vec::new();
        for s in &selections {
            let sel = s.range();
            let first = self.buf.cursor_at(sel.start).line;
            let last = self.buf.cursor_at(sel.end).line;
            for l in first..=last {
                let lr = self.buf.line_range(l);
                let local = sel.start.max(lr.start) - lr.start..sel.end.min(lr.end) - lr.start;
                for span in self.highlights.get(l).map(Vec::as_slice).unwrap_or(&[]) {
                    // A code block is one span id across every line, but a
                    // cursor in its body must not reveal the fence lines;
                    // only the fence line the cursor is on shows its source.
                    if span.kind != HighlightKind::CodeBlock
                        && preview::touches(std::slice::from_ref(&local), &span.range)
                        && !touched.contains(&span.id)
                    {
                        touched.push(span.id);
                    }
                }
            }
        }
        for s in &selections {
            let sel = s.range();
            if sel.end < range.start || sel.start > range.end {
                continue;
            }
            out.push(
                sel.start.max(range.start) - range.start..sel.end.min(range.end) - range.start,
            );
        }
        for span in self.highlights.get(line).map(Vec::as_slice).unwrap_or(&[]) {
            if touched.contains(&span.id) {
                out.push(span.range.clone());
            }
        }
        out
    }

    /// What `line` shows: its source, or Live Preview's rendering of it.
    fn display_for(&self, line: usize) -> DisplayLine {
        let text = self.buf.line_text(line);
        let display = if self.live_preview {
            let spans = self.highlights.get(line).map(Vec::as_slice).unwrap_or(&[]);
            // An inline formula is a placeholder as wide as it typesets to, at body size.
            let math = |tex: &str, block: bool| -> Option<String> {
                let (size, spaces) = self.spaces.as_ref()?;
                let formula = tft_math::typeset(tex, block).ok()?;
                Some(spaces.placeholder(crate::math::width_px(&formula, *size)).0)
            };
            // A scripted run of an inline HTML element is a placeholder its own width at its own size.
            let script = |own: &str, style: InlineStyle, sc: Script| -> Option<String> {
                let (size, spaces) = self.spaces.as_ref()?;
                let (system, font) = self.script_measure.as_ref()?;
                let (scaled, _) = sc.at(f32::from(*size));
                let mut run_font = font.clone();
                if style.bold {
                    run_font.weight = FontWeight::BOLD;
                }
                if style.italic {
                    run_font.style = FontStyle::Italic;
                }
                if style.code || style.kbd {
                    run_font.family = self.palette.mono.clone();
                }
                let run = TextRun {
                    len: own.len(),
                    font: run_font,
                    color: Hsla::default(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let width = system
                    .shape_line(
                        SharedString::from(own.to_string()),
                        px(scaled),
                        &[run],
                        None,
                    )
                    .width;
                Some(spaces.nearest(width).0)
            };
            preview::display_line_scripted(text, spans, &self.touches_on_line(line), &math, &script)
        } else {
            DisplayLine::verbatim(text, 1.0, Default::default())
        };
        // A dangling internal link keeps its text but fades; the reading view
        // applies the same rule from the same resolver.
        let unresolved: Vec<Range<usize>> = self
            .unresolved_links
            .get(line)
            .map(|ranges| {
                ranges
                    .iter()
                    .filter_map(|range| {
                        let start = display.to_display(range.start);
                        let end = display.to_display(range.end);
                        (end > start).then_some(start..end)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut display = display;
        display.unresolved = unresolved;
        // Live Preview hides a fence line: the flair carries its language, and
        // the raw ``` marker would otherwise read as body text. A cursor on
        // the line reveals it, the way every other marker behaves.
        let display = if self.live_preview
            && self.fence_lines.contains(&line)
            && self.touches_on_line(line).is_empty()
        {
            display.hidden(text.len())
        } else {
            display
        };
        // A folded line shows `…` after its text in both editing views; Source view folds the same.
        if self.folds.is_folded(line) {
            return display.with_fold_placeholder(text.len());
        }
        display
    }

    // ----- folding --------------------------------------------------------------

    /// Folding left the Settings window, fixed on for headings and lists.
    fn fold_options(&self) -> fold::FoldOptions {
        fold::FoldOptions {
            headings: crate::fixed::FOLD_HEADINGS,
            lists: crate::fixed::FOLD_INDENTS,
        }
    }

    /// Settles the folds against the current foldables and recomputes the hidden lines.
    fn refresh_folds(&mut self) {
        self.hidden = self.folds.resolve(&self.foldables);
        // A fold closing over the scroll anchor would leave the pane blank; show the fold's line.
        if let Some(line) = fold::hiding_line(&self.hidden, self.scroll_line) {
            self.scroll_line = line;
            self.scroll_px = px(0.);
        }
    }

    /// A cursor that arrived inside a fold opens what hides it, as a link into a folded section
    /// does; a fold command closing around the caret leaves it where it is.
    fn unfold_at_cursor(&mut self) {
        let line = self.buf.cursor_at(self.buf.head).line;
        if fold::is_hidden(&self.hidden, line) && self.folds.unfold_hiding(&self.foldables, line) {
            self.refresh_folds();
        }
    }

    fn line_hidden(&self, line: usize) -> bool {
        fold::is_hidden(&self.hidden, line)
    }

    /// The foldable starting on `line`, if one does.
    fn foldable_at(&self, line: usize) -> Option<&Foldable> {
        self.foldables.iter().find(|f| f.line == line)
    }

    /// `editor:toggle-fold`: folds or unfolds the caret's line. Obsidian reports success on a
    /// line that starts no fold and changes nothing, and so does this.
    pub fn toggle_fold(&mut self, cx: &mut Context<Self>) {
        let line = self.buf.cursor_at(self.buf.head).line;
        self.toggle_fold_at(line, cx);
    }

    /// Folds or unfolds the foldable starting on `line`, from the command or a click.
    fn toggle_fold_at(&mut self, line: usize, cx: &mut Context<Self>) {
        if self.folds.toggle(&self.foldables, line) {
            self.refresh_folds();
            cx.notify();
        }
    }

    /// `editor:fold-all`.
    pub fn fold_all(&mut self, cx: &mut Context<Self>) {
        self.folds.fold_all(&self.foldables);
        self.refresh_folds();
        cx.notify();
    }

    /// `editor:unfold-all`.
    pub fn unfold_all(&mut self, cx: &mut Context<Self>) {
        self.folds.unfold_all();
        self.refresh_folds();
        cx.notify();
    }

    /// `editor:fold-more` and `editor:fold-less`: one enclosing level out from the caret, or back.
    pub fn fold_step(&mut self, more: bool, cx: &mut Context<Self>) {
        let line = self.buf.cursor_at(self.buf.head).line;
        let changed = if more {
            self.folds.fold_more(&self.foldables, line)
        } else {
            self.folds.fold_less(&self.foldables, line)
        };
        if changed {
            self.refresh_folds();
            cx.notify();
        }
    }

    /// The folds by key, for the reading view to take over on a mode switch.
    pub fn fold_keys(&self) -> Vec<fold::FoldKey> {
        self.folds.keys()
    }

    /// The reading view's folds, on a switch back to editing.
    pub fn set_fold_keys(&mut self, keys: Vec<fold::FoldKey>, cx: &mut Context<Self>) {
        self.folds = fold::Folds::from_keys(keys);
        self.pending_folds = None;
        self.refresh_folds();
        cx.notify();
    }

    /// The note's fold record for the store: the full extents plus `{0,0}` for a folded properties
    /// block. `None` while a restored record's foldables are still pending, keeping the original.
    pub fn fold_record(&self) -> Option<fold::Record> {
        if self.pending_folds.is_some() {
            return None;
        }
        let mut folds: Vec<fold::FoldRange> = self
            .folds
            .record(&self.foldables)
            .into_iter()
            .map(|(from, to)| fold::FoldRange { from, to })
            .collect();
        if self.properties_folded {
            folds.insert(0, fold::PROPERTIES_RANGE);
        }
        Some(fold::Record {
            folds,
            lines: self.buf.line_count(),
        })
    }

    /// Restores a note's record: each `from` line that starts a fold folds once the parse says so.
    pub fn set_fold_record(&mut self, record: &fold::Record, cx: &mut Context<Self>) {
        self.properties_folded = record.folds.contains(&fold::PROPERTIES_RANGE);
        let froms: Vec<usize> = record
            .folds
            .iter()
            .filter(|r| **r != fold::PROPERTIES_RANGE)
            .map(|r| r.from)
            .collect();
        // Before the first parse there is nothing to resolve against; the `from` lines wait for it.
        if self.foldables.is_empty() {
            self.pending_folds = Some(froms);
        } else {
            self.folds = fold::Folds::from_record(&self.foldables, froms);
            self.refresh_folds();
        }
        cx.notify();
    }

    pub fn properties_folded(&self) -> bool {
        self.properties_folded
    }

    pub fn set_properties_folded(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.properties_folded != on {
            self.properties_folded = on;
            cx.notify();
        }
    }

    /// Whether the last frame's layout still names only lines this buffer has.
    /// An edit, a reload or another note can leave the layout measuring text
    /// that is gone; pointer mapping waits for the next paint while that is so.
    fn layout_is_current(&self) -> bool {
        self.layout
            .visible
            .iter()
            .all(|v| v.line < self.buf.line_count())
    }

    /// The line under window point `position`, from the last frame.
    fn line_at_point(&self, position: Point<Pixels>) -> Option<usize> {
        let layout = &self.layout;
        if !layout.bounds.contains(&position) || !self.layout_is_current() {
            return None;
        }
        let y = position.y - layout.bounds.origin.y;
        layout
            .visible
            .iter()
            .find(|v| y >= v.top && y < v.top + v.height())
            .map(|v| v.line)
    }

    /// Forgets the link the pointer was last reported on (page preview).
    pub fn clear_hover(&mut self) {
        self.hovered_link = None;
    }

    /// Remembers the hovered line for the fold indicator, and tells page preview when the pointer
    /// enters or leaves a link. `over` is whether the editor's hitbox has the pointer at all.
    fn hover_at(
        &mut self,
        position: Point<Pixels>,
        over: bool,
        modifiers: gpui::Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let link = if over {
            self.link_under(position, window)
        } else {
            None
        };
        let key = link
            .as_ref()
            .map(|(line, range, _, _)| (*line, range.clone()));
        if key != self.hovered_link {
            self.hovered_link = key;
            cx.emit(EditorEvent::Hover(link.map(|(_, _, target, anchor)| {
                crate::reading::LinkHover {
                    target,
                    anchor,
                    modifiers,
                }
            })));
        }
        let line = if over {
            self.line_at_point(position)
        } else {
            None
        };
        if line != self.hover_line {
            // Only a change that moves an indicator is worth a frame.
            let affects = |l: Option<usize>| l.is_some_and(|l| self.foldable_at(l).is_some());
            let repaint = affects(line) || affects(self.hover_line);
            self.hover_line = line;
            if repaint {
                cx.notify();
            }
        }
    }

    /// The widget covering `line` when Live Preview shows it rendered with nothing selecting it.
    fn folded_widget(&self, line: usize) -> Option<&(Range<usize>, Widget)> {
        if !self.live_preview {
            return None;
        }
        let ix = self.widgets.partition_point(|(l, _)| l.end <= line);
        let entry = self.widgets.get(ix)?;
        if !entry.0.contains(&line) || entry.0.end > self.line_count() {
            return None;
        }
        self.widget_is_folded(entry).then_some(entry)
    }

    /// Whether the note's properties are drawn as the editable table: Live Preview at the default.
    pub fn draws_properties_table(&self) -> bool {
        self.live_preview && self.properties_in_document == PropertiesInDocument::Visible
    }

    /// A widget that takes no room: the properties block under `propertiesInDocument: hidden`,
    /// where Obsidian shows neither table nor YAML; folding it would leave an empty band.
    fn widget_is_hidden(&self, widget: &Widget) -> bool {
        matches!(widget.block, RBlock::Properties(_))
            && self.properties_in_document == PropertiesInDocument::Hidden
    }

    fn widget_is_folded(&self, entry: &(Range<usize>, Widget)) -> bool {
        // The properties block stays a table wherever the cursor is; `Show as source` reveals YAML.
        if matches!(entry.1.block, RBlock::Properties(_)) {
            return self.properties_in_document != PropertiesInDocument::Source;
        }
        // A table stays a grid wherever the cursor is, as Obsidian's `table-editor` does.
        if matches!(entry.1.block, RBlock::Table { .. }) {
            return true;
        }
        let span = self.buf.line_starts()[entry.0.start]..self.buf.line_range(entry.0.end - 1).end;
        let primary = Sel {
            anchor: self.buf.anchor,
            head: self.buf.head,
            goal: None,
        };
        !std::iter::once(&primary)
            .chain(self.buf.extra.iter())
            .any(|s| preview::touches(&[s.range()], &span))
    }

    /// Shapes `line` the way the last frame did (same style and wrap width).
    fn shape(&self, window: &mut Window, line: usize) -> Option<Shaped> {
        let style = self.layout.text_style.as_ref()?;
        let spans = self.highlights.get(line).map(Vec::as_slice).unwrap_or(&[]);
        let code = self.code_runs.get(line).map(Vec::as_slice).unwrap_or(&[]);
        Some(shape_display(
            window,
            style,
            self.layout.font_size,
            self.layout.line_height,
            self.layout.wrap_width,
            self.display_for(line),
            spans,
            code,
            &self.palette,
            self.line_is_rtl(line),
            self.live_preview,
        ))
    }

    /// Whether `line` runs right to left: its first strong character, else the line above's, else setting.
    fn line_is_rtl(&self, line: usize) -> bool {
        use tft_text::bidi::{line_direction, Direction};
        if line >= self.line_count() {
            return false;
        }
        let base = if self.chrome.right_to_left {
            Direction::Rtl
        } else {
            Direction::Ltr
        };
        line_direction(|i| self.buf.line_text(i), line, base, 256) == Direction::Rtl
    }

    fn rows_of(&self, window: &mut Window, line: usize) -> usize {
        self.shape(window, line).map(|l| l.rows()).unwrap_or(1)
    }

    /// Height of `line` on screen: its wrapped rows at its row height, a folded widget's height on
    /// its first line; line 0 carries the header above it as well.
    fn height_of(&self, window: &mut Window, line: usize) -> Pixels {
        let lead = if line == 0 {
            self.header_height()
        } else {
            px(0.)
        };
        lead + self.own_height_of(window, line) + self.trail_of(line)
    }

    /// `height_of` without the header: the line's own rows.
    fn own_height_of(&self, window: &mut Window, line: usize) -> Pixels {
        if self.line_hidden(line) {
            return px(0.);
        }
        if let Some((lines, widget)) = self.folded_widget(line) {
            if line != lines.start || self.widget_is_hidden(widget) {
                return px(0.);
            }
            return self
                .widget_heights
                .get(&lines.start)
                .copied()
                .unwrap_or(self.layout.line_height * lines.len() as f32);
        }
        self.shape(window, line)
            .map(|l| l.height())
            .unwrap_or(self.layout.line_height)
    }

    fn visible_rows(&self) -> usize {
        let h = self.layout.bounds.size.height;
        let lh = self.layout.line_height;
        if lh > px(0.) {
            ((h / lh).floor() as usize).max(1)
        } else {
            40
        }
    }

    /// The blank band [`END_SPACE`] asks for under the last line, in pixels.
    /// It never takes the whole view: at least one line's height stays.
    fn end_space(&self) -> Pixels {
        let h = self.layout.bounds.size.height;
        let lh = self.layout.line_height;
        (h * END_SPACE).min((h - lh).max(px(0.)))
    }

    /// The last line the view can start at: scrolled there, the note's end
    /// sits [`END_SPACE`] above the bottom of the view (what
    /// `clamp_scroll_end` enforces). Zero when the whole note fits. Walks
    /// back from the end over one screenful of lines, so it costs what the
    /// visible lines do.
    fn last_top_line(&self, window: &mut Window) -> usize {
        let h = self.layout.bounds.size.height;
        if h <= px(0.) {
            return 0;
        }
        let target = h - self.end_space();
        let mut filled = px(0.);
        let mut line = self.line_count();
        while line > 0 {
            line -= 1;
            filled += self.height_of(window, line);
            if filled >= target {
                return line;
            }
        }
        0
    }

    // ----- scrolling -----------------------------------------------------------

    /// Brings `scroll_px` back inside `scroll_line`'s rows.
    fn normalize_scroll(&mut self, window: &mut Window) {
        let lh = self.layout.line_height;
        if lh <= px(0.) {
            return;
        }
        while self.scroll_px < px(0.) {
            if self.scroll_line == 0 {
                self.scroll_px = px(0.);
                break;
            }
            self.scroll_line -= 1;
            self.scroll_px += self.height_of(window, self.scroll_line);
        }
        loop {
            let height = self.height_of(window, self.scroll_line);
            if self.scroll_px >= height && self.scroll_line + 1 < self.line_count() {
                self.scroll_px -= height;
                self.scroll_line += 1;
            } else {
                if self.scroll_px >= height {
                    self.scroll_px = (height - lh).max(px(0.));
                }
                break;
            }
        }
    }

    /// Keeps the last line from scrolling above the bottom of the view,
    /// less the [`END_SPACE`] band below it.
    fn clamp_scroll_end(&mut self, window: &mut Window) {
        let lh = self.layout.line_height;
        let h = self.layout.bounds.size.height;
        if lh <= px(0.) || h <= px(0.) {
            return;
        }
        let target = h - self.end_space();
        let mut filled = -self.scroll_px;
        let mut line = self.scroll_line;
        while line < self.line_count() && filled < target {
            filled += self.height_of(window, line);
            line += 1;
        }
        if filled < target {
            self.scroll_px -= target - filled;
            self.normalize_scroll(window);
        }
    }

    /// Scrolls the view down by `dy` (up when negative).
    fn scroll_by(&mut self, dy: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll_px += dy;
        self.normalize_scroll(window);
        if dy > px(0.) {
            self.clamp_scroll_end(window);
        }
        cx.notify();
    }

    /// Puts `line` at the top of the view (clamped so the note's end stays at the bottom).
    pub fn scroll_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll_line = line.min(self.line_count() - 1);
        self.scroll_px = px(0.);
        self.clamp_scroll_end(window);
        cx.notify();
    }

    /// Mouse down on the scrollbar: grabs the thumb, or jumps so it centres on the click.
    fn scrollbar_mouse_down(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(bar) = self.layout.scrollbar else {
            return false;
        };
        if !bar.track.contains(&position) {
            return false;
        }
        if bar.thumb.contains(&position) {
            self.thumb_drag = Some(position.y - bar.thumb.origin.y);
        } else {
            let half = bar.thumb.size.height / 2.;
            self.thumb_drag = Some(half);
            let line = bar.line_for_thumb_top(position.y - half);
            self.scroll_to_line(line, window, cx);
        }
        true
    }

    fn scrollbar_drag(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(grab), Some(bar)) = (self.thumb_drag, self.layout.scrollbar) else {
            return;
        };
        let line = bar.line_for_thumb_top(position.y - grab);
        if line != self.scroll_line || self.scroll_px != px(0.) {
            self.scroll_to_line(line, window, cx);
        }
    }

    /// Scrolls the least amount that puts the cursor's row on screen.
    fn reveal_cursor(&mut self, window: &mut Window) {
        let lh = self.layout.line_height;
        let h = self.layout.bounds.size.height;
        if lh <= px(0.) || h <= px(0.) {
            self.pending_reveal = true;
            return;
        }
        let c = self.buf.cursor_at(self.buf.head);
        let Some(shaped) = self.shape(window, c.line) else {
            self.pending_reveal = true;
            return;
        };
        let (row, _) = shaped.row_and_x(c.col);
        let rh = shaped.row_height;
        // The row's top; line 0's first row brings the header into view too, showing the title.
        let row_px = self.row_top(c.line, rh * row as f32);
        let row_px = if c.line == 0 && row == 0 {
            px(0.)
        } else {
            row_px
        };
        let center = std::mem::take(&mut self.pending_center);
        if center {
            self.scroll_row_to(c.line, row_px, (h - rh) / 2., window);
            return;
        }
        if c.line < self.scroll_line || (c.line == self.scroll_line && row_px < self.scroll_px) {
            self.scroll_line = c.line;
            self.scroll_px = row_px;
            return;
        }
        // Walk down from the anchor; stop once past the viewport.
        let mut y = -self.scroll_px;
        let mut line = self.scroll_line;
        let mut cursor_y = None;
        while line <= c.line && y <= h {
            if line == c.line {
                cursor_y = Some(y + row_px);
                break;
            }
            y += self.height_of(window, line);
            line += 1;
        }
        if let Some(cy) = cursor_y {
            if cy + rh <= h {
                return;
            }
        }
        // Put the cursor's row at the bottom of the view.
        self.scroll_row_to(c.line, row_px, h - rh, window);
    }

    /// Scrolls so the row `row_px` into `line` sits `need` pixels under the top of the view,
    /// walking back over the lines above; `row_px` is in the line's scroll space (line 0 under the header).
    fn scroll_row_to(
        &mut self,
        line: usize,
        row_px: Pixels,
        mut need: Pixels,
        window: &mut Window,
    ) {
        let mut line = line;
        let mut px_in_line = row_px;
        loop {
            if px_in_line >= need {
                self.scroll_line = line;
                self.scroll_px = px_in_line - need;
                break;
            }
            need -= px_in_line;
            if line == 0 {
                self.scroll_line = 0;
                self.scroll_px = px(0.);
                break;
            }
            line -= 1;
            px_in_line = self.height_of(window, line);
        }
    }

    // ----- editing -------------------------------------------------------------

    /// Replaces `range` with `insert` at the primary cursor as one undo step, then refreshes the view.
    fn edit(
        &mut self,
        range: Range<usize>,
        insert: &str,
        kind: EditKind,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.buf.edit(range, insert, kind);
        self.after_edit(window, cx);
    }

    /// One replacement per selection as one undo step; see [`TextBuffer::edit_all`].
    fn edit_all(
        &mut self,
        edits: Vec<(Range<usize>, String)>,
        kind: EditKind,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if self.buf.edit_all(edits, kind) {
            self.after_edit(window, cx);
        }
    }

    /// Inserts `s` at every cursor, replacing what each has selected.
    fn insert_all(&mut self, s: &str, kind: EditKind, window: &mut Window, cx: &mut Context<Self>) {
        if self.buf.insert_all(s, kind) {
            self.after_edit(Some(window), cx);
        }
    }

    /// One typed character: the pair it opens, closes, skips or wraps the selection in, else a plain
    /// insertion. Longer text is not a keystroke and is inserted as it stands. True when the buffer changed.
    fn type_char_in(
        buf: &mut TextBuffer,
        s: &str,
        kind: EditKind,
        opts: autopair::Options,
    ) -> bool {
        let mut chars = s.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if buf.type_pair(c, opts) => true,
            _ => buf.insert_all(s, kind),
        }
    }

    fn type_char(&mut self, s: &str, kind: EditKind, window: &mut Window, cx: &mut Context<Self>) {
        let opts = self.auto_pair();
        if Self::type_char_in(&mut self.buf, s, kind, opts) {
            self.after_edit(Some(window), cx);
        }
    }

    /// Deletes at every cursor: the selection, or what `range` gives for a collapsed one.
    fn delete_all(
        &mut self,
        range: impl Fn(&TextBuffer, usize) -> Range<usize>,
        kind: EditKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buf.delete_all(range, kind) {
            self.after_edit(Some(window), cx);
        }
    }

    fn after_edit(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.after_edit_inner(window, true, cx);
    }

    fn after_edit_preserving_scroll(&mut self, cx: &mut Context<Self>) {
        self.after_edit_inner(None, false, cx);
    }

    fn after_edit_inner(
        &mut self,
        window: Option<&mut Window>,
        reveal_cursor: bool,
        cx: &mut Context<Self>,
    ) {
        // An edit never happens out of sight.
        self.unfold_at_cursor();
        self.request_parse(cx);
        self.refresh_matches(cx);
        self.update_suggest(true, cx);
        if reveal_cursor {
            match window {
                Some(window) => self.reveal_cursor(window),
                None => self.pending_reveal = true,
            }
        }
        cx.emit(EditorEvent::Edited);
        cx.notify();
    }

    /// Applies several non-overlapping replacements as one undo step and puts the cursor at `cursor`
    /// (a selection when `anchor` is given), both in post-edit coordinates; other cursors are dropped.
    fn edit_many(
        &mut self,
        edits: Vec<(Range<usize>, String)>,
        cursor: usize,
        anchor: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.buf.edit_many(edits, cursor, anchor) {
            self.after_edit(Some(window), cx);
        }
    }

    /// Recomputes decorations on the background executor. One parse runs at a time; edits during
    /// a parse queue exactly one more, so fast typing refreshes at the parser's pace.
    fn request_parse(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        if self.pending_parse.is_some() {
            self.parse_queued = true;
            return;
        }
        self.parse_queued = false;
        let generation = self.generation;
        let text = self.buf.text().to_string();
        let requested_at = Instant::now();
        let widget_source = self
            .live_preview
            .then(|| self.embed_source.clone())
            .flatten();
        // Link resolution is decoration too: a dangling link stays faded in
        // Source view, where widgets are off.
        let unresolved_source = self.embed_source.clone();
        let build_options = self.build_options;
        let live = self.live_preview;
        let path = self.name.to_string();
        let fold_options = self.fold_options();
        self.pending_parse = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let started = Instant::now();
                    let doc = tft_markdown::parse(&text);
                    let lines = highlight_lines(&doc);
                    let code = code_highlights(&doc);
                    let foldables = fold::foldables(&doc, &text, fold_options);
                    let widgets = match &widget_source {
                        Some(source) => {
                            let built = build_widgets(&path, &doc, source.as_ref(), build_options);
                            widget_lines(&text, built)
                        }
                        None => Vec::new(),
                    };
                    let flairs = match live {
                        true => code_flairs(&text, &doc),
                        false => Vec::new(),
                    };
                    let fence_lines = match live {
                        true => fence_lines(&text, &doc),
                        false => HashSet::new(),
                    };
                    let unresolved_links = match &unresolved_source {
                        Some(source) => {
                            unresolved_links_per_line(&text, &lines, source.as_ref(), &path)
                        }
                        None => Vec::new(),
                    };
                    let elapsed = started.elapsed();
                    let spans = lines.iter().map(Vec::len).sum();
                    (
                        lines,
                        elapsed,
                        spans,
                        text.len(),
                        widgets,
                        flairs,
                        foldables,
                        code,
                        fence_lines,
                        unresolved_links,
                    )
                })
                .await;
            this.update(cx, |editor, cx| {
                let parse_ms = result.1.as_secs_f64() * 1000.0;
                // A slightly stale decoration set is better than none while typing.
                editor.highlights = Arc::new(result.0);
                editor.code_runs = Arc::new(result.7);
                let widgets = result.4;
                editor
                    .widget_heights
                    .retain(|first, _| widgets.iter().any(|(l, _)| l.start == *first));
                // Widgets change the heights above the cursor: keep it on screen.
                let same_widgets = editor.widgets.len() == widgets.len()
                    && editor
                        .widgets
                        .iter()
                        .zip(&widgets)
                        .all(|((a, _), (b, _))| a == b);
                if !same_widgets {
                    editor.pending_reveal = true;
                }
                editor.widgets = Arc::new(widgets);
                editor.flairs = Arc::new(result.5);
                editor.fence_lines = Arc::new(result.8);
                editor.unresolved_links = Arc::new(result.9);
                // A stale set of foldables is worse than none: resolving folds against another
                // text's lines would drop them, so only the current text's parse settles them.
                if editor.generation == generation {
                    editor.foldables = Arc::new(result.6);
                    if let Some(froms) = editor.pending_folds.take() {
                        editor.folds = fold::Folds::from_record(&editor.foldables, froms);
                    }
                    editor.refresh_folds();
                }
                editor.stats = ParseStats {
                    parse_ms,
                    spans: result.2,
                    bytes: result.3,
                };
                editor.parse_samples.add(parse_ms);
                if editor.generation == generation {
                    editor
                        .parse_latency
                        .add(requested_at.elapsed().as_secs_f64() * 1000.0);
                }
                editor.pending_parse = None;
                if editor.parse_queued {
                    editor.request_parse(cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    // ----- movement ------------------------------------------------------------

    /// Moves the primary cursor to `offset`, extending its selection when `select`; others drop.
    fn move_to(
        &mut self,
        offset: usize,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The field owns the keys only while the caret is in its cell; a jump ends it.
        self.commit_table_field(Some(window), cx, None);
        self.buf.collapse_cursors();
        self.buf.head = self.buf.clamp_offset(offset);
        if !select {
            self.buf.anchor = self.buf.head;
        }
        self.buf.marked = None;
        self.buf.forget_planted();
        // A cursor move refreshes an open popup, closing it once the cursor leaves the query.
        self.update_suggest(false, cx);
        self.reveal_cursor(window);
        self.ensure_cell_at_caret(true, cx);
        cx.notify();
    }

    /// Moves every cursor where `target` sends it, extending the selections when `select`.
    fn move_each(
        &mut self,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        mut target: impl FnMut(&Self, &mut Window, Sel) -> (usize, Option<f32>),
    ) {
        self.commit_table_field(Some(window), cx, None);
        let cursors = self.buf.cursors();
        let mut sels = Vec::with_capacity(cursors.sels.len());
        for s in &cursors.sels {
            let (head, goal) = target(self, window, *s);
            let head = self.buf.clamp_offset(head);
            sels.push(Sel {
                anchor: if select { s.anchor } else { head },
                head,
                goal,
            });
        }
        self.buf.set_cursors(Cursors {
            sels,
            primary: cursors.primary,
        });
        self.buf.marked = None;
        // A cursor move refreshes an open popup, closing it once the cursor leaves the query.
        self.update_suggest(false, cx);
        self.reveal_cursor(window);
        self.ensure_cell_at_caret(true, cx);
        cx.notify();
    }

    fn horizontal(
        &mut self,
        left: bool,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_each(select, window, cx, |this, _, s| {
            let sel = s.range();
            // The arrows follow the text's visual run: on a right-to-left line Left goes forward
            // and Right back, as in Obsidian.
            let left = left != this.line_is_rtl(this.buf.cursor_at(s.head).line);
            let target = if !select && !s.is_empty() {
                // A plain arrow collapses the selection to its edge.
                if left {
                    sel.start
                } else {
                    sel.end
                }
            } else if left {
                this.buf.prev_char_boundary(s.head)
            } else {
                this.buf.next_char_boundary(s.head)
            };
            (target, None)
        });
    }

    /// Moves `delta` wrapped rows up (negative) or down, keeping the goal x.
    fn vertical(
        &mut self,
        delta: isize,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_each(select, window, cx, |this, window, s| {
            this.vertical_target(window, s.head, s.goal, delta)
        });
    }

    /// Where `delta` rows up or down from `head` lands, and the goal x to keep.
    fn vertical_target(
        &self,
        window: &mut Window,
        head: usize,
        goal_x: Option<f32>,
        delta: isize,
    ) -> (usize, Option<f32>) {
        let lh = self.layout.line_height;
        let c = self.buf.cursor_at(head);
        let Some(shaped) = self.shape(window, c.line).filter(|_| lh > px(0.)) else {
            // No layout yet: move by buffer lines.
            let line = (c.line as isize + delta).clamp(0, self.line_count() as isize - 1) as usize;
            let col = self.buf.clamp_col(line, c.col);
            return (self.buf.line_starts()[line] + col, None);
        };
        let (start_row, x) = shaped.row_and_x(c.col);
        let goal = goal_x.map(px).unwrap_or(x);
        let mut line = c.line;
        let mut row = start_row;
        let mut rows = shaped.rows();
        let mut remaining = delta;
        // The lines a fold hides are not on screen, so a vertical step passes over them.
        let above = |l: usize| (0..l).rev().find(|&c| !self.line_hidden(c));
        let below = |l: usize| (l + 1..self.line_count()).find(|&c| !self.line_hidden(c));
        while remaining != 0 {
            if remaining < 0 {
                if row > 0 {
                    row -= 1;
                } else if let Some(prev) = above(line) {
                    line = prev;
                    rows = self.rows_of(window, line);
                    row = rows - 1;
                } else {
                    break;
                }
                remaining += 1;
            } else {
                if row + 1 < rows {
                    row += 1;
                } else if let Some(next) = below(line) {
                    line = next;
                    rows = self.rows_of(window, line);
                    row = 0;
                } else {
                    break;
                }
                remaining -= 1;
            }
        }
        let target = if line == c.line && row == start_row {
            // Nowhere to go: the first row goes to the start, the last to the end.
            if delta < 0 {
                self.buf.line_starts()[line]
            } else {
                self.buf.line_range(line).end
            }
        } else {
            let shaped = if line == c.line {
                shaped
            } else {
                match self.shape(window, line) {
                    Some(s) => s,
                    None => return (head, goal_x),
                }
            };
            let col = self.buf.clamp_col(line, shaped.index_at(goal, row));
            self.buf.line_starts()[line] + col
        };
        (target, Some(f32::from(goal)))
    }

    fn row_boundary(
        &mut self,
        end: bool,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_each(select, window, cx, |this, window, s| {
            let c = this.buf.cursor_at(s.head);
            let target = match this.shape(window, c.line) {
                Some(shaped) if this.layout.line_height > px(0.) => {
                    let (row, _) = shaped.row_and_x(c.col);
                    // The row's logical end, which on a right-to-left line is its left edge.
                    let x = if end != shaped.is_rtl() {
                        px(f32::MAX / 4.)
                    } else {
                        px(f32::MIN / 4.)
                    };
                    let col = this.buf.clamp_col(c.line, shaped.index_at(x, row));
                    this.buf.line_starts()[c.line] + col
                }
                _ => {
                    if end {
                        this.buf.line_range(c.line).end
                    } else {
                        this.buf.line_starts()[c.line]
                    }
                }
            };
            (target, None)
        });
    }

    /// `editor:add-cursor-above` and `below`: a new cursor one row above or below the outermost.
    pub fn add_cursor(&mut self, above: bool, window: &mut Window, cx: &mut Context<Self>) {
        let cursors = self.buf.cursors();
        let from = if above {
            cursors.sels[0]
        } else {
            cursors.sels[cursors.sels.len() - 1]
        };
        let (head, goal) =
            self.vertical_target(window, from.head, from.goal, if above { -1 } else { 1 });
        if self.buf.cursor_at(head).line == self.buf.cursor_at(from.head).line {
            return;
        }
        let mut sels = cursors.sels;
        sels.push(Sel {
            anchor: head,
            head,
            goal,
        });
        self.buf.set_cursors(Cursors {
            sels,
            primary: cursors.primary,
        });
        self.reveal_cursor(window);
        cx.notify();
    }

    fn add_cursor_above(
        &mut self,
        _: &AddCursorAbove,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_cursor(true, window, cx);
    }

    fn add_cursor_below(
        &mut self,
        _: &AddCursorBelow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_cursor(false, window, cx);
    }

    fn page(&mut self, down: bool, select: bool, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.visible_rows() as isize;
        let lh = self.layout.line_height;
        let dy = lh * rows as f32;
        self.scroll_by(if down { dy } else { -dy }, window, cx);
        self.vertical(if down { rows } else { -rows }, select, window, cx);
    }

    fn move_left(&mut self, _: &MoveLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_apply(cx, |f| f.step(false, false)) {
            return;
        }
        if let Some(f) = self.active_field() {
            f.left();
            cx.notify();
            return;
        }
        self.horizontal(true, false, window, cx);
    }

    fn move_right(&mut self, _: &MoveRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_apply(cx, |f| f.step(true, false)) {
            return;
        }
        // At the end of the last cell of the last row Arrow Right leaves the table, as Arrow Down does.
        if let Some(cell) = self.table_field.as_ref() {
            if self.property_field.is_none()
                && cell.field.cursor >= cell.field.text.len()
                && self.cell_is_last_of_table(&cell.span.clone())
            {
                let span = cell.span.clone();
                self.leave_table(span, window, cx);
                return;
            }
        }
        if let Some(f) = self.active_field() {
            f.right();
            cx.notify();
            return;
        }
        self.horizontal(false, false, window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_apply(cx, |f| f.step(false, true)) {
            return;
        }
        self.horizontal(true, true, window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_apply(cx, |f| f.step(true, true)) {
            return;
        }
        self.horizontal(false, true, window, cx);
    }

    fn move_up(&mut self, _: &MoveUp, window: &mut Window, cx: &mut Context<Self>) {
        if self.suggest_step(-1, cx) {
            return;
        }
        // Leaving the line forgets the closers auto-pairing planted on it.
        // In the inline title there is nothing above to go to.
        if self.title_edit.is_some() {
            return;
        }
        // In a table cell the arrows walk the cells, as they walk the source in Obsidian.
        if self.property_field.is_none() {
            if let Some(span) = self.table_field.as_ref().map(|c| c.span.clone()) {
                if !self.step_table_cell(0, -1, window, cx) {
                    self.leave_table_above(span, window, cx);
                }
                return;
            }
        }
        // Arrow Up from the first line enters the inline title with its text selected.
        if self.table_field.is_none()
            && self.property_field.is_none()
            && self.inline_title().is_some()
            && self.buf.extra.is_empty()
            && self.buf.cursor_at(self.buf.head).line == 0
        {
            let head = self.buf.head;
            let goal = self.buf.goal;
            let (target, _) = self.vertical_target(window, head, goal, -1);
            if target == head && self.enter_title_from_above(cx) {
                return;
            }
        }
        self.buf.forget_planted();
        self.vertical(-1, false, window, cx);
    }

    fn move_down(&mut self, _: &MoveDown, window: &mut Window, cx: &mut Context<Self>) {
        if self.suggest_step(1, cx) {
            return;
        }
        // Arrow Down from the inline title goes to the document's first line.
        if self.title_edit.is_some() {
            self.leave_title(window, cx);
            return;
        }
        if self.property_field.is_none() {
            if let Some(span) = self.table_field.as_ref().map(|c| c.span.clone()) {
                if !self.step_table_cell(0, 1, window, cx) {
                    self.leave_table(span, window, cx);
                }
                return;
            }
        }
        self.buf.forget_planted();
        self.vertical(1, false, window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        self.vertical(-1, true, window, cx);
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        self.vertical(1, true, window, cx);
    }

    fn move_word_left(&mut self, _: &MoveWordLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_apply(cx, |f| f.step_word(false, false)) {
            return;
        }
        if let Some(field) = self.active_field() {
            field.move_word(false, false);
            cx.notify();
            return;
        }
        self.move_each(false, window, cx, |this, _, s| {
            (this.buf.word_left(s.head), None)
        });
    }

    fn move_word_right(&mut self, _: &MoveWordRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_apply(cx, |f| f.step_word(true, false)) {
            return;
        }
        if let Some(field) = self.active_field() {
            field.move_word(true, false);
            cx.notify();
            return;
        }
        self.move_each(false, window, cx, |this, _, s| {
            (this.buf.word_right(s.head), None)
        });
    }

    fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.title_apply(cx, |f| f.step_word(false, true)) {
            return;
        }
        if let Some(field) = self.active_field() {
            field.move_word(false, true);
            cx.notify();
            return;
        }
        self.move_each(true, window, cx, |this, _, s| {
            (this.buf.word_left(s.head), None)
        });
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.title_apply(cx, |f| f.step_word(true, true)) {
            return;
        }
        if let Some(field) = self.active_field() {
            field.move_word(true, true);
            cx.notify();
            return;
        }
        self.move_each(true, window, cx, |this, _, s| {
            (this.buf.word_right(s.head), None)
        });
    }

    fn page_up(&mut self, _: &PageUp, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.suggest.as_ref().map_or(0, SuggestState::page) as isize;
        if self.suggest_step(-page, cx) {
            return;
        }
        self.page(false, false, window, cx);
    }

    fn page_down(&mut self, _: &PageDown, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.suggest.as_ref().map_or(0, SuggestState::page) as isize;
        if self.suggest_step(page, cx) {
            return;
        }
        self.page(true, false, window, cx);
    }

    fn select_page_up(&mut self, _: &SelectPageUp, window: &mut Window, cx: &mut Context<Self>) {
        self.page(false, true, window, cx);
    }

    fn select_page_down(
        &mut self,
        _: &SelectPageDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.page(true, true, window, cx);
    }

    fn line_start(&mut self, _: &LineStart, window: &mut Window, cx: &mut Context<Self>) {
        if self.suggest_step(isize::MIN, cx) {
            return;
        }
        if self.title_apply(cx, |f| f.move_to_edge(false, false)) {
            return;
        }
        if let Some(f) = self.active_field() {
            f.home();
            cx.notify();
            return;
        }
        self.row_boundary(false, false, window, cx);
    }

    fn line_end(&mut self, _: &LineEnd, window: &mut Window, cx: &mut Context<Self>) {
        if self.suggest_step(isize::MAX, cx) {
            return;
        }
        if self.title_apply(cx, |f| f.move_to_edge(true, false)) {
            return;
        }
        if let Some(f) = self.active_field() {
            f.end();
            cx.notify();
            return;
        }
        self.row_boundary(true, false, window, cx);
    }

    fn select_line_start(
        &mut self,
        _: &SelectLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.row_boundary(false, true, window, cx);
    }

    fn select_line_end(&mut self, _: &SelectLineEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.row_boundary(true, true, window, cx);
    }

    fn document_start(&mut self, _: &DocumentStart, window: &mut Window, cx: &mut Context<Self>) {
        self.buf.goal = None;
        self.move_to(0, false, window, cx);
    }

    fn document_end(&mut self, _: &DocumentEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.buf.goal = None;
        self.move_to(self.buf.len(), false, window, cx);
    }

    fn select_document_start(
        &mut self,
        _: &SelectDocumentStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buf.goal = None;
        self.move_to(0, true, window, cx);
    }

    fn select_document_end(
        &mut self,
        _: &SelectDocumentEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buf.goal = None;
        self.move_to(self.buf.len(), true, window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all_text(cx);
    }

    /// Ctrl+A, and the context menu's "Select all" row.
    pub fn select_all_text(&mut self, cx: &mut Context<Self>) {
        // The inline title is the one field with a selection to take.
        if self.title_apply(cx, |f| f.select_all()) {
            return;
        }
        // Select inside an open property/table field, never the document behind it.
        if let Some(field) = self.active_field() {
            field.select_all();
            cx.notify();
            return;
        }
        self.buf.select_all();
        cx.notify();
    }

    // ----- editing actions -------------------------------------------------------

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        // A properties field has the pill gesture behind it, so it takes its own path.
        if self.title_apply(cx, |f| f.backspace()) {
            return;
        }
        if self.property_field.is_some() {
            self.backspace_property_field(window, cx);
            return;
        }
        if let Some(f) = self.active_field() {
            let _ = f.backspace(None);
            cx.notify();
            return;
        }
        if self.delete_table_selection(window, cx) {
            return;
        }
        let kind = if self.selection().is_empty() {
            EditKind::Backspace
        } else {
            EditKind::Other
        };
        // Backspace between an empty pair takes both characters.
        let opts = self.auto_pair();
        self.delete_all(
            move |buf, at| autopair::backspace_range(buf.text(), at, opts),
            kind,
            window,
            cx,
        );
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_apply(cx, |f| f.delete()) {
            return;
        }
        if let Some(f) = self.active_field() {
            f.delete();
            cx.notify();
            return;
        }
        if self.delete_table_selection(window, cx) {
            return;
        }
        let kind = if self.selection().is_empty() {
            EditKind::Delete
        } else {
            EditKind::Other
        };
        self.delete_all(|buf, at| at..buf.next_char_boundary(at), kind, window, cx);
    }

    /// Backspace/Delete remove the selected table line, rather than text at
    /// the document caret. A failed last-row/last-column delete keeps the
    /// selection and does not fall through to deleting unrelated text.
    fn delete_table_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(selected) = self.table_select else {
            return false;
        };
        self.table_command(
            match selected.axis {
                TableAxis::Row => TableCommand::RowDelete,
                TableAxis::Col => TableCommand::ColDelete,
            },
            window,
            cx,
        );
        true
    }

    fn delete_to_line_start(
        &mut self,
        _: &DeleteToLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.title_apply(cx, |field| field.delete_to_start()) {
            return;
        }
        if let Some(field) = self.active_field() {
            field.delete_to_start();
            cx.notify();
            return;
        }
        self.delete_all(
            |buf, at| {
                let line = buf.cursor_at(at).line;
                buf.line_starts()[line]..at
            },
            EditKind::Other,
            window,
            cx,
        );
    }

    fn delete_word_left(
        &mut self,
        _: &DeleteWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.title_apply(cx, |f| f.delete_word_back()) {
            return;
        }
        if let Some(field) = self.active_field() {
            field.delete_word(false);
            cx.notify();
            return;
        }
        self.delete_all(|buf, at| buf.word_left(at)..at, EditKind::Other, window, cx);
    }

    fn delete_word_right(
        &mut self,
        _: &DeleteWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(field) = self.active_field() {
            field.delete_word(true);
            cx.notify();
            return;
        }
        self.delete_all(
            |buf, at| at..buf.word_right(at),
            EditKind::Other,
            window,
            cx,
        );
    }

    /// Enter: a newline continuing list and quote markers and ordered-list numbering, clearing or
    /// outdenting an empty item. With several cursors or a selection, a plain newline at each.
    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if self.accept_suggestion(Accept::Whole, window, cx) {
            return;
        }
        // Enter in the inline title takes the name and goes to the document.
        if self.title_edit.is_some() {
            self.commit_title(window, cx);
            return;
        }
        // Enter in a properties field commits it, as Obsidian's does; in a list's trailing input it
        // stays focused for the next item.
        if self.property_field.is_some() {
            self.enter_property_field(window, cx);
            return;
        }
        // In a table cell it commits and drops into the cell below; on the last row it appends a
        // row. Arrow Down is what leaves the table.
        if let Some(span) = self.table_field.as_ref().map(|c| c.span.clone()) {
            if !self.step_table_cell(0, 1, window, cx) {
                self.append_table_row(span, false, window, cx);
            }
            return;
        }
        if self.buf.newline(self.tab_size, self.smart_indent_list) {
            self.after_edit(Some(window), cx);
        }
    }

    /// Shift+Enter: a plain newline.
    fn newline_plain(&mut self, _: &NewlinePlain, window: &mut Window, cx: &mut Context<Self>) {
        if self.accept_suggestion(Accept::Typed, window, cx) {
            return;
        }
        self.insert_all("\n", EditKind::Other, window, cx);
    }

    /// Tab: indents list items and selected lines by one step, renumbering ordered lists; else inserts the step.
    fn tab(&mut self, _: &Tab, window: &mut Window, cx: &mut Context<Self>) {
        if self.accept_suggestion(Accept::Inside, window, cx) {
            return;
        }
        // Tab leaves the inline title for the document without renaming.
        if self.title_edit.is_some() {
            self.leave_title(window, cx);
            return;
        }
        // Tab walks the cells of a table, committing each, and past the last cell appends a row.
        if let Some(span) = self.table_field.as_ref().map(|c| c.span.clone()) {
            if !self.step_table_cell(1, 0, window, cx) {
                self.append_table_row(span, true, window, cx);
            }
            return;
        }
        // Tab commits a key field and moves to that property's value (`enterkeyhint="next"`);
        // from a value field it just commits, since there is nothing after it.
        if let Some(field) = self.property_field.clone() {
            self.commit_property_field(Some(window), cx);
            // The key the commit left behind: what was typed, for both a
            // rename and a newly named row.
            let key = field.text.trim().to_string();
            if field.part == Part::Key && !key.is_empty() {
                if let Some(row) = self.property_rows().into_iter().find(|r| r.key == key) {
                    self.property_field = Some(Field::new(
                        Target::Existing(key),
                        Part::Value,
                        row.edit_text,
                    ));
                }
            }
            cx.notify();
            return;
        }
        if self
            .buf
            .indent(self.use_tab, self.tab_size, self.smart_indent_list)
        {
            self.after_edit(Some(window), cx);
        }
    }

    /// Shift+Tab: removes one indentation step from the selected lines, renumbering ordered lists.
    fn outdent(&mut self, _: &Outdent, window: &mut Window, cx: &mut Context<Self>) {
        if self.table_field.is_some() {
            self.step_table_cell(-1, 0, window, cx);
            return;
        }
        if self
            .buf
            .outdent(self.use_tab, self.tab_size, self.smart_indent_list)
        {
            self.after_edit(Some(window), cx);
        }
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        // The cell was opened on bytes the undo is about to change.
        self.table_field = None;
        if self.buf.undo() {
            self.after_edit(Some(window), cx);
        }
        self.ensure_cell_at_caret(false, cx);
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        self.table_field = None;
        if self.buf.redo() {
            self.after_edit(Some(window), cx);
        }
        self.ensure_cell_at_caret(false, cx);
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_selection(cx);
    }

    /// Ctrl+C, and the context menu's Copy row.
    pub fn copy_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(edit) = self.title_edit.as_ref() {
            let range = edit.field.selection();
            if !range.is_empty() {
                self.write_plain_clipboard(edit.field.text()[range].to_string(), cx);
            }
            return;
        }
        if self.field_kind().is_some() {
            return;
        }
        let ranges = self.buf.copy_ranges();
        if ranges.iter().any(|r| !r.is_empty()) {
            self.write_plain_clipboard(self.buf.clipboard_text(&ranges), cx);
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn write_plain_clipboard(&self, text: String, cx: &mut Context<Self>) {
        let Some(clipboard) = web_sys::window().map(|window| window.navigator().clipboard()) else {
            return;
        };
        let promise = clipboard.write_text(&text);
        cx.spawn(async move |_, _| {
            let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
        })
        .detach();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn write_plain_clipboard(&self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        self.cut_selection(window, cx);
    }

    /// Ctrl+X, and the context menu's Cut row.
    pub fn cut_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_edit.is_some() {
            self.copy_selection(cx);
            self.title_apply(cx, |f| f.insert(""));
            return;
        }
        if self.field_kind().is_some() {
            return;
        }
        let ranges = self.buf.copy_ranges();
        if ranges.iter().any(|r| !r.is_empty()) {
            self.write_plain_clipboard(self.buf.clipboard_text(&ranges), cx);
            let edits = ranges.into_iter().map(|r| (r, String::new())).collect();
            self.edit_all(edits, EditKind::Other, Some(window), cx);
        }
    }

    /// Paste at every cursor; a clipboard with one line per cursor gives each its own line.
    #[cfg(not(target_arch = "wasm32"))]
    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_clipboard(window, cx);
    }

    #[cfg(target_arch = "wasm32")]
    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        self.paste_from_browser_clipboard(cx);
    }

    /// Ctrl+Shift+V: the clipboard's plain text, whatever else it holds.
    fn paste_plain_action(&mut self, _: &PastePlain, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_plain(window, cx);
    }

    /// Ctrl+V, and the context menu's Paste row. Files and images are saved as attachments and
    /// embedded (the workspace saves); anything else is pasted as plain text.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn paste_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let item = cx.read_from_clipboard();
        let text = item.as_ref().and_then(|item| item.text());
        // An open field takes text only, and drops the newlines a row cannot hold.
        if self.title_edit.is_some() || self.active_field().is_some() {
            if let Some(text) = text {
                self.paste_text(&text, window, cx);
            }
            return;
        }
        let files = self
            .clipboard_file_reader
            .as_ref()
            .map(|read| read())
            .unwrap_or_default();
        if !files.is_empty() {
            cx.emit(EditorEvent::Attachments(IncomingAttachments {
                image: None,
                paths: files,
                dropped_at: None,
            }));
            return;
        }
        let image = item.as_ref().and_then(|item| {
            item.entries().iter().find_map(|e| match e {
                gpui::ClipboardEntry::Image(image) => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = image {
            cx.emit(EditorEvent::Attachments(IncomingAttachments {
                image: Some(image),
                paths: Vec::new(),
                dropped_at: None,
            }));
            return;
        }
        if let Some(text) = text {
            self.paste_text(&text, window, cx);
        }
    }

    /// Ctrl+Shift+V, and "Paste as plain text": the clipboard's `text/plain`, verbatim. A clipboard
    /// with only HTML pastes nothing, as in Obsidian.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn paste_plain(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.paste_text(&text, window, cx);
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn paste_plain(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.paste_from_browser_clipboard(cx);
    }

    #[cfg(target_arch = "wasm32")]
    fn paste_from_browser_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(clipboard) = web_sys::window().map(|window| window.navigator().clipboard()) else {
            return;
        };
        let promise = clipboard.read_text();
        cx.spawn(async move |this, cx| {
            if let Ok(value) = wasm_bindgen_futures::JsFuture::from(promise).await {
                if let Some(text) = value.as_string() {
                    this.update(cx, |editor, cx| editor.paste_text_without_window(&text, cx))
                        .ok();
                }
            }
        })
        .detach();
    }

    #[cfg(target_arch = "wasm32")]
    fn paste_text_without_window(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.title_apply(cx, |field| field.insert(text)) {
            return;
        }
        if let Some(field) = self.active_field() {
            field.insert(text);
            cx.notify();
            return;
        }
        if self.buf.paste(text) {
            self.after_edit(None, cx);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn paste_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Into the open field, which drops the newlines a row cannot hold.
        if self.title_apply(cx, |f| f.insert(text)) {
            return;
        }
        if let Some(field) = self.active_field() {
            field.insert(text);
            cx.notify();
            return;
        }
        if self.buf.paste(text) {
            self.after_edit(Some(window), cx);
        }
    }

    /// Files from outside the app dragged over the editor, kept for the release to drop.
    fn drag_paths_over(
        &mut self,
        event: &gpui::DragMoveEvent<gpui::ExternalPaths>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drop_hover = event
            .bounds
            .contains(&event.event.position)
            .then(|| event.drag(cx).paths().to_vec());
    }

    /// Files dropped on the editor: their paths and the offset under the pointer.
    fn drop_paths(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() || self.title_edit.is_some() {
            return;
        }
        let at = self
            .offset_at_point(window, position)
            .unwrap_or_else(|| self.buf.selection().end);
        window.focus(&self.focus_handle, cx);
        cx.emit(EditorEvent::Attachments(IncomingAttachments {
            image: None,
            paths,
            dropped_at: Some(at),
        }));
    }

    /// The embeds of what a paste or a drop brought in, as one undo step. A paste writes them at
    /// every cursor; a drop writes `at_pointer` where it landed and `at_caret` at the caret, which
    /// then sits after the dropped text (Obsidian 1.15.0).
    pub fn insert_attachments(
        &mut self,
        dropped_at: Option<usize>,
        at_pointer: &str,
        at_caret: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = dropped_at else {
            let parts: Vec<&str> = [at_caret, at_pointer]
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect();
            self.insert_at_cursors(&tft_paste::joined_embeds(&parts), window, cx);
            return;
        };
        let at = at.min(self.buf.text().len());
        let caret = self.buf.selection().end;
        let mut edits = Vec::new();
        if !at_caret.is_empty() {
            edits.push((caret..caret, at_caret.to_string()));
        }
        if !at_pointer.is_empty() {
            edits.push((at..at, at_pointer.to_string()));
        }
        if edits.is_empty() {
            return;
        }
        edits.sort_by_key(|(r, _)| r.start);
        let shift = if !at_caret.is_empty() && caret <= at {
            at_caret.len()
        } else {
            0
        };
        let cursor = at + shift + at_pointer.len();
        self.buf
            .apply_edits(edits, Cursors::at(cursor), EditKind::Other);
        self.after_edit(Some(window), cx);
    }

    // ----- find and replace ------------------------------------------------------

    /// Opens the panel (Ctrl+F, or Ctrl+H with the replace row). The selection on one line becomes
    /// the query; an explicit `query` wins; otherwise the previous query stays.
    pub fn open_find(
        &mut self,
        query: &str,
        replace: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.find.open = true;
        if replace {
            self.find.replace_shown = true;
        }
        let sel = self.selection();
        let selected = (sel.start != sel.end && !self.buf.text()[sel.clone()].contains('\n'))
            .then(|| self.buf.text()[sel].to_string());
        let text = if !query.is_empty() {
            Some(query.to_string())
        } else {
            selected
        };
        match text {
            Some(t) => self.find.query.update(cx, |q, cx| q.set_text(t, cx)),
            None => self.refresh_matches(cx),
        }
        // The panel opens on the query whichever command opened it; `replace` only shows the row.
        // The whole query is selected so the first keystroke replaces it instead of appending.
        self.find.query.update(cx, |q, cx| q.select_all(cx));
        window.focus(&self.find.query.focus_handle(cx), cx);
        cx.notify();
    }

    /// Tab and Shift+Tab in the find panel move between query and replacement, when the row shows.
    fn focus_other_field(
        &mut self,
        _: &FocusOtherField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.find.replace_shown {
            return;
        }
        let on_query = self.find.query.focus_handle(cx).is_focused(window);
        let field = if on_query {
            &self.find.replacement
        } else {
            &self.find.query
        };
        // Tabbing into a field selects what it holds, as between two HTML inputs.
        field.update(cx, |f, cx| f.select_all(cx));
        window.focus(&field.focus_handle(cx), cx);
        cx.notify();
    }

    /// Escape: closes the autocompletion popup first, then writes an open
    /// table cell or abandons an open property field, then drops extra cursors, then closes the panel.
    fn close_find(&mut self, _: &CloseFind, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_edit.is_some() {
            // Escape puts the title back and the caret in the document.
            self.leave_title(window, cx);
        } else if self.table_select.take().is_some() {
            cx.notify();
        } else if self.suggest.is_some() {
            self.close_suggest(cx);
        } else if self.table_field.is_some() {
            // Obsidian's cell has no field to abandon: what was typed is already in the note,
            // and Escape leaves it there, so the cell is written, not thrown away.
            self.commit_table_field(Some(window), cx, None);
            self.ensure_cell_at_caret(false, cx);
        } else if self.cancel_property_field(cx) {
            self.buf.collapse_cursors();
            cx.notify();
        } else if self.find.open {
            self.find.open = false;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        } else {
            cx.propagate();
        }
    }

    /// Flips match case or regex and searches again.
    fn toggle_find_option(&mut self, regex: bool, cx: &mut Context<Self>) {
        if regex {
            self.find.opts.regex = !self.find.opts.regex;
        } else {
            self.find.opts.match_case = !self.find.opts.match_case;
        }
        self.query_changed(cx);
    }

    /// Recomputes the matches for the current query; the selected match is kept where it still is.
    fn refresh_matches(&mut self, cx: &mut Context<Self>) {
        if !self.find.open {
            return;
        }
        let query = self.find.query.read(cx).text().to_string();
        self.find.matches = find::find_matches(self.buf.text(), &query, self.find.opts);
        let sel = self.selection();
        self.find.current = self.find.matches.iter().position(|m| *m == sel);
    }

    /// Typing in the query selects the first match from the cursor on.
    fn query_changed(&mut self, cx: &mut Context<Self>) {
        if !self.find.open {
            return;
        }
        self.refresh_matches(cx);
        let from = self.selection().start;
        if let Some(ix) = find::next_from(&self.find.matches, from) {
            self.select_match(ix, cx);
        } else {
            self.find.current = None;
            cx.notify();
        }
    }

    fn select_match(&mut self, ix: usize, cx: &mut Context<Self>) {
        let m = self.find.matches[ix].clone();
        self.buf.collapse_cursors();
        self.buf.anchor = m.start;
        self.buf.head = m.end;
        self.find.current = Some(ix);
        self.buf.goal = None;
        self.pending_reveal = true;
        cx.notify();
    }

    /// Enter and Shift+Enter in the query: the next or previous match.
    fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let sel = self.selection();
        let ix = if forward {
            let from = if self
                .find
                .current
                .is_some_and(|c| self.find.matches[c] == sel)
            {
                sel.end
            } else {
                sel.start
            };
            find::next_from(&self.find.matches, from)
        } else {
            find::previous_from(&self.find.matches, sel.start)
        };
        match ix {
            Some(ix) => self.select_match(ix, cx),
            None => self.find.current = None,
        }
    }

    fn find_next(&mut self, _: &FindNext, _: &mut Window, cx: &mut Context<Self>) {
        self.find_step(true, cx);
    }

    fn find_previous(&mut self, _: &FindPrevious, _: &mut Window, cx: &mut Context<Self>) {
        self.find_step(false, cx);
    }

    /// Find all (Alt+Enter): every match becomes a selection, the panel closes and the editor takes
    /// focus, so typing edits them all at once.
    fn find_all(&mut self, _: &FindAll, window: &mut Window, cx: &mut Context<Self>) {
        self.find_all_matches(window, cx);
    }

    /// [`Editor::find_all`] for the command line (`--find-all`).
    pub fn find_all_matches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A query set in the same update has not reported its change yet.
        self.refresh_matches(cx);
        if self.find.matches.is_empty() {
            return;
        }
        let sels: Vec<Sel> = self
            .find
            .matches
            .iter()
            .map(|m| Sel {
                anchor: m.start,
                head: m.end,
                goal: None,
            })
            .collect();
        let primary = self.find.current.unwrap_or(0).min(sels.len() - 1);
        self.buf.set_cursors(Cursors { sels, primary });
        self.find.open = false;
        window.focus(&self.focus_handle, cx);
        self.pending_reveal = true;
        cx.notify();
    }

    /// What replaces the match at `m` under the current options.
    fn replacement_for(&self, m: &Range<usize>, cx: &Context<Self>) -> String {
        let with = self.find.replacement.read(cx).text().to_string();
        let query = self.find.query.read(cx).text();
        match find::compile(query, self.find.opts) {
            Some(re) => find::replacement_for(self.buf.text(), m, &re, self.find.opts, &with),
            None => with,
        }
    }

    /// Replaces the selected match and moves to the next one; with none selected, only moves.
    fn replace_next(&mut self, cx: &mut Context<Self>) {
        let sel = self.selection();
        if let Some(ix) = self.find.current.filter(|&c| self.find.matches[c] == sel) {
            let m = self.find.matches[ix].clone();
            let with = self.replacement_for(&m, cx);
            self.edit_many_no_window(vec![(m.clone(), with.clone())], m.start + with.len(), cx);
        }
        self.find_step(true, cx);
    }

    /// Replaces every match in one undo step.
    fn replace_all(&mut self, cx: &mut Context<Self>) {
        if self.find.matches.is_empty() {
            return;
        }
        let edits: Vec<(Range<usize>, String)> = self
            .find
            .matches
            .iter()
            .map(|m| (m.clone(), self.replacement_for(m, cx)))
            .collect();
        // The cursor lands after the last replacement in the new text.
        let last_end = edits.last().map(|(r, _)| r.end).unwrap_or(0);
        let cursor = shifted(last_end, &edits);
        self.edit_many_no_window(edits, cursor, cx);
    }

    /// `edit_many` from a field's event, where no window is at hand; the cursor is revealed next frame.
    fn edit_many_no_window(
        &mut self,
        edits: Vec<(Range<usize>, String)>,
        cursor: usize,
        cx: &mut Context<Self>,
    ) {
        self.buf
            .apply_edits(edits, Cursors::at(cursor), EditKind::Other);
        self.after_edit(None, cx);
    }

    // ----- mouse ---------------------------------------------------------------

    /// Reopens, refreshes or closes the autocompletion popup for the text before the cursor.
    /// `opening` is set after an edit; a bare cursor move only refreshes an already-open popup.
    fn update_suggest(&mut self, opening: bool, cx: &mut Context<Self>) {
        if !opening && self.suggest.is_none() {
            return;
        }
        if self.cursor_count() > 1 || self.property_field.is_some() {
            self.close_suggest(cx);
            return;
        }
        let Some(source) = self.suggestion_source.clone() else {
            self.close_suggest(cx);
            return;
        };
        let cursor = self.cursor();
        let line = self.buf.line_text(cursor.line).to_string();
        let Some(trigger) = suggest::trigger(&line, cursor.col) else {
            self.update_slash(&line, cursor, cx);
            return;
        };
        self.slash_commands = None;
        let items = source.suggestions(&trigger, self.name.as_ref());
        if items.is_empty() {
            self.close_suggest(cx);
            return;
        }
        self.suggest = Some(SuggestState {
            line: cursor.line,
            range: trigger.range.clone(),
            items,
            selected: 0,
            slash: false,
        });
        cx.notify();
    }

    /// The slash popup: a `/` at a line start or after whitespace, with the plugin on. The first
    /// keystroke asks the workspace for its commands; rows filter here each keystroke.
    fn update_slash(&mut self, line: &str, cursor: Cursor, cx: &mut Context<Self>) {
        let t = if self.slash_enabled {
            suggest::slash_trigger(line, cursor.col)
        } else {
            None
        };
        let Some(t) = t else {
            self.close_suggest(cx);
            return;
        };
        let Some(commands) = self.slash_commands.as_ref() else {
            if self.suggest.take().is_some() {
                cx.notify();
            }
            cx.emit(EditorEvent::SlashCommands);
            return;
        };
        let items = suggest::slash_rows(
            &commands.entries,
            &commands.pinned,
            &commands.recent,
            t.query,
        );
        if items.is_empty() {
            self.close_suggest(cx);
            return;
        }
        self.suggest = Some(SuggestState {
            line: cursor.line,
            range: t.range.clone(),
            items,
            selected: 0,
            slash: true,
        });
        cx.notify();
    }

    pub fn close_suggest(&mut self, cx: &mut Context<Self>) {
        // The next `/` asks again, for the pins and recent commands as they are then.
        self.slash_commands = None;
        if self.suggest.take().is_some() {
            cx.notify();
        }
    }

    /// Moves the popup's selection, if it is open. Up, down, the page keys and Home and End all
    /// belong to the popup while it is, as Obsidian's popup binds.
    fn suggest_step(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let Some(s) = self.suggest.as_mut() else {
            return false;
        };
        match delta {
            isize::MIN => s.select_first(),
            isize::MAX => s.select_last(),
            delta => s.step(delta),
        }
        cx.notify();
        true
    }

    /// Accepts the selected row, if the popup is open.
    fn accept_suggestion(
        &mut self,
        accept: Accept,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((ix, slash)) = self.suggest.as_ref().map(|s| (s.selected, s.slash)) else {
            return false;
        };
        if slash {
            return match accept {
                Accept::Whole => self.accept_slash(ix, window, cx),
                // Tab does nothing while the slash popup is up; Shift+Enter is a plain newline.
                Accept::Inside => true,
                Accept::Typed => {
                    self.close_suggest(cx);
                    false
                }
            };
        }
        self.accept_suggestion_at(ix, accept, window, cx)
    }

    /// Accepting a slash popup row: the `/query` before the caret comes out, the caret goes where
    /// the `/` was, and the workspace runs the command, after which the two are one undo step.
    fn accept_slash(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((id, at, end)) =
            self.suggest
                .as_ref()
                .and_then(|s| match &s.items.get(ix)?.item {
                    suggest::Item::Command { id, .. } => Some((id.clone(), s.line, s.range.end)),
                    _ => None,
                })
        else {
            return false;
        };
        let line = self.buf.line_text(at).to_string();
        let Some(t) = suggest::slash_trigger(&line, end) else {
            self.close_suggest(cx);
            return false;
        };
        let (range, caret) = suggest::slash_accept_edit(self.buf.line_range(at).start, &t);
        self.close_suggest(cx);
        self.slash_undo_from = Some(self.buf.undo_depth());
        self.edit_many(vec![(range, String::new())], caret, None, window, cx);
        cx.emit(EditorEvent::RunCommand(id));
        true
    }

    /// Accept a host-provided Vault suggestion; slash commands remain local to the editor.
    pub fn accept_suggestion_at(
        &mut self,
        ix: usize,
        accept: Accept,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.suggest.as_ref().is_some_and(|suggest| suggest.slash) {
            return self.accept_slash(ix, window, cx);
        }
        let Some(source) = self.suggestion_source.clone() else {
            return false;
        };
        let Some((item, line_ix, end)) = self.suggest.as_ref().and_then(|state| {
            Some((
                state.items.get(ix)?.item.clone(),
                state.line,
                state.range.end,
            ))
        }) else {
            return false;
        };
        let line_start = self.buf.line_range(line_ix).start;
        let line = self.buf.line_text(line_ix).to_string();
        let Some(trigger) = suggest::trigger(&line, end) else {
            self.close_suggest(cx);
            return false;
        };
        let inserted = match source.insert(
            &trigger,
            &item,
            accept,
            self.name.as_ref(),
            self.buf.text(),
            self.link_options,
            self.buf.crlf(),
        ) {
            Ok(inserted) => inserted,
            Err(error) => {
                self.close_suggest(cx);
                cx.emit(EditorEvent::Reported(error.into()));
                return false;
            }
        };
        let range = line_start + trigger.range.start
            ..line_start + trigger.range.end + inserted.text.consume;
        let mut cursor = range.start + inserted.text.cursor;
        self.suggest = None;
        let mut edits = vec![(range.clone(), inserted.text.text)];
        if let Some(extra) = inserted.own_note {
            if extra.range.start <= range.start {
                let grew = extra.text.len() as isize - extra.range.len() as isize;
                cursor = (cursor as isize + grew).max(0) as usize;
            }
            edits.push((extra.range, extra.text));
        }
        self.edit_many(edits, cursor, None, window, cx);
        true
    }

    /// The ATX heading the caret's line is, which is when `editor:rename-heading` is offered: not
    /// off a heading, and not on either line of a setext heading (Obsidian 1.15.0).
    pub fn heading_to_rename(&self) -> Option<tft_cache::AtxHeading> {
        tft_cache::atx_heading_at(self.buf.text(), self.cursor().line as u32)
    }

    /// Applies a heading rename's edits to the note as one undo step. When the heading line changed,
    /// the caret ends at the start of that line, where Obsidian leaves it; otherwise it stays put.
    pub fn apply_heading_rename(
        &mut self,
        edits: Vec<(Range<usize>, String)>,
        heading: &tft_cache::AtxHeading,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let renamed = edits.iter().any(|(r, _)| *r == heading.span);
        let at = if renamed {
            heading.line_start
        } else {
            self.buf.head
        };
        // The caret in post-edit coordinates: shifted by every edit before it.
        let shift: isize = edits
            .iter()
            .filter(|(r, _)| r.end <= at)
            .map(|(r, t)| t.len() as isize - r.len() as isize)
            .sum();
        let cursor = (at as isize + shift).max(0) as usize;
        self.edit_many(edits, cursor, None, window, cx);
    }

    /// Where the popup is drawn: under the start of the query, in the editor's own coordinates.
    fn suggest_anchor(&self, state: &SuggestState) -> Option<Anchor> {
        let shaped = self.layout.cursor_line.clone()?;
        let (row, x) = shaped.row_and_x(state.range.start.min(state.range.end));
        let rh = shaped.row_height;
        let origin = self.layout.bounds.origin;
        let top = self.layout.cursor_top - origin.y + rh * row as f32;
        Some(Anchor {
            x: self.layout.content_x - origin.x + x,
            top,
            bottom: top + rh,
            width: self.layout.bounds.size.width,
            height: self.layout.bounds.size.height,
        })
    }

    /// Resolves a window point against the last frame's layout.
    fn display_hit(&self, window: &mut Window, position: Point<Pixels>) -> Option<Hit> {
        let layout = &self.layout;
        if layout.line_height <= px(0.) || layout.visible.is_empty() || !self.layout_is_current() {
            return None;
        }
        let y = position.y - layout.bounds.origin.y;
        let x = position.x - layout.content_x;
        // A point above the first line or below the last still names a row, so the caret has
        // somewhere to go, but it is on no line of text: `on_line` carries that down to the glyph.
        let (vl, row, on_line) = match layout
            .visible
            .iter()
            .find(|v| y >= v.top && y < v.top + v.height())
        {
            Some(v) => (*v, ((y - v.top) / v.row_height).floor() as usize, true),
            None if y < layout.visible[0].top => (layout.visible[0], 0, false),
            None => {
                let last = *layout.visible.last()?;
                (last, last.rows - 1, false)
            }
        };
        let shaped = self.shape(window, vl.line)?;
        let display = shaped.display_index_at(x, row);
        let glyph = if on_line {
            shaped.glyph_index_at(x, row)
        } else {
            None
        };
        Some(Hit {
            line: vl.line,
            shaped,
            display,
            glyph,
        })
    }

    /// The buffer offset under a window point, using the last frame's layout.
    fn offset_at_point(&self, window: &mut Window, position: Point<Pixels>) -> Option<usize> {
        if let Some(last) = self.layout.visible.last() {
            let document_last_line = self.buf.line_starts().len().saturating_sub(1);
            let content_bottom = self.layout.bounds.origin.y + last.top + last.height();
            if last.line == document_last_line && position.y >= content_bottom {
                return Some(self.buf.len());
            }
        }
        let hit = self.display_hit(window, position)?;
        let col = self
            .buf
            .clamp_col(hit.line, hit.shaped.to_source(hit.display));
        Some(self.buf.line_starts()[hit.line] + col)
    }

    /// The link under a window point: its line, source range, target, and the window box of its
    /// first glyph for page preview. Internal links only; an external link and a tag preview nothing.
    fn link_under(
        &self,
        position: Point<Pixels>,
        window: &mut Window,
    ) -> Option<(usize, Range<usize>, LinkTarget, Bounds<Pixels>)> {
        let hit = self.display_hit(window, position)?;
        let d = hit.glyph?;
        let col = hit.shaped.to_source(d);
        let (range, target) = self.link_span_at(hit.line, col, false)?;
        if !matches!(target, LinkTarget::Internal(_)) {
            return None;
        }
        let vl = self.layout.visible.iter().find(|v| v.line == hit.line)?;
        let (row, x) = hit.shaped.row_and_x(range.start);
        let top = self.layout.bounds.origin.y + vl.top + vl.row_height * row as f32;
        let anchor = Bounds::new(
            point(self.layout.content_x + x, top),
            size(px(1.), vl.row_height),
        );
        Some((hit.line, range, target, anchor))
    }

    /// The link under source byte `col` of `line`. With `rendered_only`, only a link Live Preview
    /// shows rendered counts (a revealed one is being edited).
    fn link_at(&self, line: usize, col: usize, rendered_only: bool) -> Option<LinkTarget> {
        self.link_span_at(line, col, rendered_only)
            .map(|(_, target)| target)
    }

    /// [`Editor::link_at`] with the source range of the link's span.
    fn link_span_at(
        &self,
        line: usize,
        col: usize,
        rendered_only: bool,
    ) -> Option<(Range<usize>, LinkTarget)> {
        let spans = self.highlights.get(line)?;
        let touch = self.touches_on_line(line);
        let text = self.buf.line_text(line);
        for s in spans {
            if !(s.range.start <= col && col < s.range.end) {
                continue;
            }
            let revealed = preview::touches(&touch, &s.range);
            if rendered_only && revealed {
                continue;
            }
            let t = text.get(s.range.clone())?;
            let target = match s.kind {
                HighlightKind::Wikilink | HighlightKind::Embed => {
                    let inner = t
                        .trim_start_matches('!')
                        .trim_start_matches("[[")
                        .trim_end_matches("]]");
                    let body = inner.split('|').next().unwrap_or(inner);
                    LinkTarget::Internal(body.to_string())
                }
                HighlightKind::Link => {
                    // `[text](dest "title")`; reference links are not followed.
                    let Some(open) = t.rfind("](") else {
                        continue;
                    };
                    let dest = t[open + 2..].trim_end_matches(')');
                    let dest = dest.split_whitespace().next().unwrap_or(dest);
                    let dest = dest.trim_matches(|c| c == '<' || c == '>');
                    if tft_markdown::html::is_vault_destination(dest) {
                        LinkTarget::Internal(tft_markdown::html::percent_decode(dest).into_owned())
                    } else {
                        LinkTarget::External(dest.to_string())
                    }
                }
                HighlightKind::Url => {
                    LinkTarget::External(t.trim_matches(|c| c == '<' || c == '>').to_string())
                }
                HighlightKind::Tag => LinkTarget::Tag(t.trim_start_matches('#').to_string()),
                _ => continue,
            };
            return Some((s.range.clone(), target));
        }
        None
    }

    /// Flips the task marker whose `[` is at `col` on `line`: `[ ]` becomes `[x]` and back, as one
    /// undo step. Both rendered views toggle through here, so a click writes the same bytes either
    /// way; false when those bytes are not a marker (a stale reading view can name a moved position).
    pub fn toggle_task_at(
        &mut self,
        line: usize,
        col: usize,
        _window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(&start) = self.buf.line_starts().get(line) else {
            return false;
        };
        let checked = match self.buf.line_text(line).as_bytes().get(col..col + 3) {
            Some([b'[', status, b']']) => *status != b' ',
            _ => return false,
        };
        let with = if checked { "[ ]" } else { "[x]" };
        let (head, anchor) = (self.buf.head, self.buf.anchor);
        if self.buf.edit_many(
            vec![(start + col..start + col + 3, with.to_string())],
            head,
            Some(anchor),
        ) {
            // Revealing the editor's existing caret after a checkbox click can jump
            // to an unrelated line, often the top of the note.
            self.after_edit_preserving_scroll(cx);
        }
        true
    }

    /// Live Preview clicks on rendered constructs: a checkbox toggles, a link opens (Ctrl+click in
    /// Source view too). Returns true when the click was consumed.
    fn click_rendered(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.click_count != 1 || event.modifiers.shift {
            return false;
        }
        let Some(hit) = self.display_hit(window, event.position) else {
            return false;
        };
        // The left margin, the blank space past a row's end, and the area above and below are on
        // no construct: only what was drawn under the pointer can be worked.
        let Some(d) = hit.glyph else {
            return false;
        };
        let (line, shaped) = (hit.line, &hit.shaped);
        if self.live_preview {
            if let Some((src, HighlightKind::Task)) = shaped.display.sub_at(d) {
                self.toggle_task_at(line, src.start, Some(window), cx);
                return true;
            }
        }
        // Obsidian follows a link on Mod+click: a plain click leaves the
        // caret in the text. Ctrl-click (kept apart from Mod on macOS) opens
        // the target in a new tab, as before.
        let follow = event.modifiers.platform && !event.modifiers.control;
        let new_tab = event.modifiers.control;
        if follow || new_tab {
            let col = shaped.to_source(d);
            if let Some(target) = self.link_at(line, col, false) {
                cx.emit(if follow {
                    EditorEvent::OpenLink(target)
                } else {
                    EditorEvent::OpenLinkInNewTab(target)
                });
                return true;
            }
        }
        false
    }

    // ------------------------------------------------------- properties

    /// The properties block of the note as it stands, or `None` when it has none.
    fn properties(&self) -> Option<props::Properties> {
        tft_cache::note_properties(self.buf.text())
    }

    /// The display rows of the block, with each key's assigned type.
    fn property_rows(&self) -> Vec<properties::Row> {
        let Some(block) = self.properties() else {
            return Vec::new();
        };
        let mut next_id = properties::PROPERTY_ID_BASE;
        properties::rows(
            &block.entries,
            |key| props::type_of(key, &block.entries, &self.property_types),
            &mut next_id,
        )
    }

    fn property_type_of(&self, key: &str) -> props::PropertyType {
        match self.properties() {
            Some(block) => props::type_of(key, &block.entries, &self.property_types),
            None => props::PropertyType::Text,
        }
    }

    /// Plans `changes` against the block and applies them as one undo step.
    fn apply_property_changes(
        &mut self,
        changes: &[props::Change],
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(block) = self.properties() else {
            // No block yet: a new property creates one above the body.
            if let Some(props::Change::Set { key, value }) = changes.first() {
                let nl = if self.buf.crlf() { "\r\n" } else { "\n" };
                let text = props::new_block(key, value, nl);
                // The buffer holds no BOM (it travels in `self.buf.bom()` and is
                // put back on save), so the block goes at offset zero.
                self.edit(0..0, &text, EditKind::Other, window, cx);
            }
            return;
        };
        let Some(edits) = props::plan(self.buf.text(), &block, changes) else {
            return;
        };
        let ranges: Vec<(Range<usize>, String)> = edits
            .into_iter()
            .map(|e| (e.start..e.end, e.text))
            .collect();
        // Keep the cursor where it was, clamped: the block above it may have
        // grown or shrunk, and the caret lives in a field, not the document.
        let head = self.buf.head.min(self.buf.len());
        let after = Cursors {
            sels: vec![Sel::at(head)],
            primary: 0,
        };
        self.buf.apply_edits(ranges, after, EditKind::Other);
        self.after_edit(window, cx);
    }

    /// `markdown:add-metadata-property`: opens an unnamed row at the end of
    /// the block. Obsidian writes nothing to the file until the row is named
    /// (confirmed with a probe: running the command left the note untouched).
    pub fn add_property_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.property_action(PropertyAction::AddRow, window, cx);
    }

    /// `markdown:add-alias`, as Obsidian 1.15.0 runs it (the 2026-11-09
    /// probe, `SCEN=al`): a note with no `aliases` key gets one at once —
    /// the whole block `---\naliases:\n---\n` over a note with none, or
    /// `aliases:` after the last key — and a note that has the key, as `[]`,
    /// a list or a scalar, is left as it is. With `open_field` the caret
    /// then goes into the empty input after the row's pills, where Enter
    /// appends what was typed through [`Editor::enter_property_field`] and
    /// stays there for the next one; that is the same field and the same
    /// writer a click past the last pill uses, and its bytes are the probe's
    /// (`aliases:\n  - foo\n  - NewAlias` from `aliases: foo`). Without
    /// `open_field` only the key is written, which is what Obsidian leaves
    /// behind when the field is left with Escape.
    ///
    /// Returns whether the note changed.
    pub fn add_alias(
        &mut self,
        open_field: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.commit_property_field(Some(window), cx);
        self.property_menu = None;
        self.property_in_pane = false;
        let change = properties::alias_key(&self.property_rows());
        let wrote = change.is_some();
        if let Some(change) = change {
            self.apply_property_changes(&[change], Some(window), cx);
        }
        if open_field {
            // The field has to be on screen to be typed into.
            self.properties_folded = false;
            self.property_field = properties::alias_field(&self.property_rows());
        }
        cx.notify();
        wrote
    }

    /// `markdown:clear-metadata-properties`: removes every property, and with
    /// it the fences, as Obsidian does (`---\na: 1\n---\nbody\n` leaves
    /// `body\n`).
    pub fn clear_properties(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.property_field = None;
        self.selected_pill = None;
        let Some(block) = self.properties() else {
            return;
        };
        let changes = properties::clear_all(&block.entries);
        if !changes.is_empty() {
            self.apply_property_changes(&changes, Some(window), cx);
        }
    }

    /// `editor:toggle-fold-properties`.
    pub fn toggle_properties_fold(&mut self, cx: &mut Context<Self>) {
        self.properties_folded = !self.properties_folded;
        cx.notify();
    }

    /// Drops item `index` of the list property `key`, as one undo step.
    ///
    /// Both rendered views remove a pill through here — Live Preview from
    /// its own remove control, the reading view by way of the workspace —
    /// so the pill writes the same bytes whichever one was clicked. Returns
    /// false, and writes nothing, when the row has no such item: a reading
    /// view built before the note changed can name a pill that is gone.
    pub fn remove_property_item(
        &mut self,
        key: &str,
        index: usize,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.property_field = None;
        let change = self
            .property_rows()
            .into_iter()
            .find(|r| r.key == key)
            .and_then(|row| properties::remove_item(&row, index));
        let Some(change) = change else {
            return false;
        };
        self.apply_property_changes(&[change], window, cx);
        true
    }

    /// What the reader did to a property row.
    fn property_action(
        &mut self,
        action: PropertyAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A click is not a Backspace: whatever pill one selected, it loses
        // the selection.
        self.selected_pill = None;
        match action {
            PropertyAction::Edit { target, part } => {
                self.property_menu = None;
                self.commit_property_field(Some(window), cx);
                // A value opens through `value_field`, which lands in the
                // empty input after the pills when the row holds a list:
                // opening a list whole would commit it back through the
                // joined-string round trip and split an item at its comma.
                let row = match (&target, part) {
                    (Target::Existing(key), Part::Value) => {
                        self.property_rows().into_iter().find(|r| &r.key == key)
                    }
                    _ => None,
                };
                self.property_field = Some(match row {
                    Some(row) => properties::value_field(&row),
                    None => {
                        let text = match (&target, part) {
                            (Target::Existing(key), Part::Key) => key.clone(),
                            _ => String::new(),
                        };
                        Field::new(target, part, text)
                    }
                });
                cx.notify();
            }
            PropertyAction::EditItem { key, index } => {
                self.property_menu = None;
                self.commit_property_field(Some(window), cx);
                // The commit above may have rewritten the block, so the row
                // the field is built from is read after it, not before.
                if let Some(row) = self.property_rows().into_iter().find(|r| r.key == key) {
                    self.property_field = Some(row.item_field(index.min(row.items.len())));
                }
                cx.notify();
            }
            PropertyAction::RemoveItem { key, index } => {
                self.remove_property_item(&key, index, Some(window), cx);
            }
            PropertyAction::Toggle { key } => {
                let on = self
                    .property_rows()
                    .into_iter()
                    .find(|r| r.key == key)
                    .map(|r| matches!(r.value, properties::Display::Checkbox(true)))
                    .unwrap_or(false);
                self.apply_property_changes(
                    &[props::Change::Set {
                        key,
                        value: props::Value::Checkbox(!on),
                    }],
                    Some(window),
                    cx,
                );
            }
            PropertyAction::Remove { key } => {
                self.property_field = None;
                self.apply_property_changes(&[props::Change::Remove { key }], Some(window), cx);
            }
            PropertyAction::Retype { key, ty } => {
                self.property_menu = None;
                if let Some(row) = self.property_rows().into_iter().find(|r| r.key == key) {
                    let change = properties::retype(&row, ty);
                    self.apply_property_changes(&[change], Some(window), cx);
                }
                // The assignment belongs in the vault's `types.json`, which
                // the workspace owns; it writes the file and hands the new
                // table back through `set_property_types`.
                self.property_types
                    .types
                    .insert(key.clone(), ty.as_str().to_string());
                cx.emit(EditorEvent::PropertyTypeAssigned { key, ty });
                cx.notify();
            }
            PropertyAction::AddRow => {
                self.commit_property_field(Some(window), cx);
                self.property_field = Some(Field::new(Target::New, Part::Key, ""));
                cx.notify();
            }
            PropertyAction::OpenTypeMenu { key } => {
                // A second click on the same icon closes the menu.
                self.property_menu = if self.property_menu.as_deref() == Some(key.as_str()) {
                    None
                } else {
                    Some(key)
                };
                cx.notify();
            }
        }
    }

    /// Writes the open field into the document and closes it. Returns whether
    /// a field was open.
    /// The field the keys go to while one is open: a property row's, or a
    /// table cell's.
    ///
    /// Taking the field drops a selected pill: the selection is a step in
    /// the two-press Backspace gesture and survives nothing else, so typing
    /// or moving the caret puts focus back in the input. The gates that only
    /// ask whether a field is open go through [`Editor::field_kind`] instead,
    /// to leave the selection alone.
    fn active_field(&mut self) -> Option<&mut Field> {
        self.selected_pill = None;
        match self.property_field.as_mut() {
            Some(f) => Some(f),
            None => self.table_field.as_mut().map(|c| &mut c.field),
        }
    }

    /// Runs `f` on the open inline title and says whether there was one.
    /// Any edit drops the composition the input method was holding.
    fn title_apply(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut crate::title_field::TitleField),
    ) -> bool {
        match self.title_edit.as_mut() {
            Some(edit) => {
                f(&mut edit.field);
                edit.marked = None;
                cx.notify();
                true
            }
            None => false,
        }
    }

    /// The inline title opened with its text selected, which is where Arrow
    /// Up from the first line leaves it (probe of 2026-11-08).
    fn enter_title_from_above(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(title) = self.inline_title().map(str::to_string) else {
            return false;
        };
        self.title_edit = Some(inline_field::Editing::selected(title));
        cx.notify();
        true
    }

    /// Leaves the inline title for the document: the caret goes to the start
    /// of the first line, and the title is as it was unless it was committed.
    fn leave_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.title_edit = None;
        self.move_to(0, false, window, cx);
    }

    /// Enter in the inline title: a changed, non-empty name asks the workspace
    /// to rename the file, and either way the caret goes to the document.
    fn commit_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.title_edit.take() else {
            return;
        };
        let typed = edit.field.text().trim().to_string();
        let was = self.inline_title().map(str::to_string).unwrap_or_default();
        if !typed.is_empty() && typed != was {
            cx.emit(EditorEvent::RenameTo(typed));
        }
        self.move_to(0, false, window, cx);
    }

    /// A press on the inline title: the caret goes where the pointer landed,
    /// a double click takes the word, and a press past the text puts the
    /// caret at its end. The text is shaped here because the title is
    /// painted as a plain line until it is entered.
    fn click_title(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bounds) = self.title_hit.get() else {
            return;
        };
        let Some(title) = self.inline_title().map(str::to_string) else {
            return;
        };
        let was_open = self.title_edit.is_some();
        let mut edit = self
            .title_edit
            .take()
            .unwrap_or_else(|| inline_field::Editing::new(title.clone()));
        let text = edit.field.text().to_string();
        // An open title was painted as a field, so its own layout measures the
        // press; a resting one is shaped here.
        let measured = if was_open {
            self.title_layout
                .borrow()
                .as_ref()
                .and_then(|layout| layout.offset_for(event.position, &text))
        } else {
            None
        };
        let at = measured.unwrap_or_else(|| {
            self.shaped_title_offset(window, &text, event.position.x - bounds.origin.x)
        });
        edit.field
            .click(at, event.click_count, event.modifiers.shift);
        self.title_edit = Some(edit);
        cx.notify();
    }

    /// The byte offset in `text` nearest `x` (from the title's left edge) when
    /// it is drawn at the title's size and weight.
    fn shaped_title_offset(&self, window: &mut Window, text: &str, x: Pixels) -> usize {
        let Some(style) = self.layout.text_style.as_ref() else {
            return text.len();
        };
        let (scale, weight, _) = crate::theme::heading_style(1);
        let mut run = style.to_run(text.len());
        run.font.weight = FontWeight(weight);
        let line = window.text_system().shape_line(
            SharedString::from(text.to_string()),
            self.layout.font_size * scale,
            &[run],
            None,
        );
        let mut at = line.closest_index_for_x(x).min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }

    /// Opens the cell the caret is in when it has been left in a table's
    /// lines with no field open, so the keys always have somewhere visible
    /// to go (Obsidian's caret is simply in the cell). `first` takes the
    /// row's first cell, which is where an arrow key entering the table
    /// puts it; otherwise it is the cell the caret is in.
    fn ensure_cell_at_caret(&mut self, first: bool, cx: &mut Context<Self>) {
        if !self.live_preview
            || self.table_field.is_some()
            || self.property_field.is_some()
            || self.title_edit.is_some()
            || !self.buf.extra.is_empty()
            || self.buf.anchor != self.buf.head
        {
            return;
        }
        let head = self.buf.head;
        let line = self.buf.cursor_at(head).line;
        let in_table_widget = self
            .widgets
            .iter()
            .any(|(l, w)| l.contains(&line) && matches!(w.block, RBlock::Table { .. }));
        if !in_table_widget {
            return;
        }
        let Some(at) = table::table_at(self.buf.text(), head) else {
            return;
        };
        let col = if first { 0 } else { at.col };
        if let Some(cell) = at.cells.get(at.row).and_then(|r| r.get(col)).cloned() {
            self.open_cell(cell, cx);
        }
    }

    /// A click on a table cell: commit whatever field was open, then take
    /// this cell's text into a new one.
    fn table_action(&mut self, action: TableAction, window: &mut Window, cx: &mut Context<Self>) {
        let (span, cursor) = match action {
            TableAction::Edit { span, cursor } => (span, cursor),
            // A press on a handle selects its line. The open cell is written
            // first so the bytes the move works on are current.
            TableAction::Select { table, axis, index } => {
                self.commit_property_field(Some(window), cx);
                self.commit_table_field(Some(window), cx, None);
                self.table_select = Some(TableSelect { table, axis, index });
                self.table_drag = None;
                cx.notify();
                return;
            }
            TableAction::DragOver {
                table,
                axis,
                from,
                index,
                after,
            } => {
                let view = TableDragView {
                    table,
                    axis,
                    from,
                    target: Some((index, after)),
                };
                if self.table_drag != Some(view) {
                    self.table_drag = Some(view);
                    cx.notify();
                }
                return;
            }
            TableAction::Append { table, axis } => {
                self.append_table_line(table, axis, window, cx);
                return;
            }
        };
        // A click on a cell ends a handle's selection.
        self.table_select = None;
        self.commit_property_field(Some(window), cx);
        // The click arrives in the coordinates the widget was built from,
        // which the commit may shift.
        let span = self
            .commit_table_field(Some(window), cx, Some(span.clone()))
            .unwrap_or(span);
        self.open_cell_at(span, cursor, cx);
    }

    /// Drops the row or column `from` of the table starting at `table` into
    /// the gap `slot` (counted before the move), which is what letting go of
    /// a handle does. The table is rewritten as the move commands rewrite it,
    /// the moved line stays selected, and the cursor opens its first cell.
    fn move_table_line(
        &mut self,
        table: usize,
        axis: TableAxis,
        from: usize,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_table_field(Some(window), cx, None);
        let Some(at) = table::table_at(self.buf.text(), table) else {
            return;
        };
        let columns = axis == TableAxis::Col;
        let Some(edit) = table::move_line(&at, columns, from, slot) else {
            return;
        };
        let start = at.span.start;
        self.edit(
            at.span.clone(),
            &edit.text,
            EditKind::Other,
            Some(window),
            cx,
        );
        let dest = table::move_destination(from, slot);
        self.table_select = Some(TableSelect {
            table,
            axis,
            index: dest,
        });
        if let Some(after) = table::table_at(self.buf.text(), start + edit.cursor) {
            let (row, col) = if columns { (0, dest) } else { (dest, 0) };
            if let Some(cell) = after.cells.get(row).and_then(|r| r.get(col)).cloned() {
                self.open_cell(cell, cx);
            }
        }
    }

    /// A click on a table's "+" bar: the open cell is written, an empty row
    /// is appended under the table (`Row`) or an empty column to its right
    /// (`Col`), the table is re-padded, and the new line's first cell opens
    /// — the new row's first cell, or the new column's header cell, where
    /// Obsidian 1.15.0 puts the cursor (probe of 2026-11-08). The bar is not
    /// a handle, so a line a handle had selected is let go.
    fn append_table_line(
        &mut self,
        table: usize,
        axis: TableAxis,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_property_field(Some(window), cx);
        self.commit_table_field(Some(window), cx, None);
        self.table_select = None;
        self.table_drag = None;
        let Some(at) = table::table_at(self.buf.text(), table) else {
            cx.notify();
            return;
        };
        let columns = axis == TableAxis::Col;
        let Some(edit) = table::append_line(&at, columns) else {
            cx.notify();
            return;
        };
        let start = at.span.start;
        self.edit(
            at.span.clone(),
            &edit.text,
            EditKind::Other,
            Some(window),
            cx,
        );
        if let Some(after) = table::table_at(self.buf.text(), start + edit.cursor) {
            let (row, col) = if columns {
                (0, after.table.columns().saturating_sub(1))
            } else {
                (after.table.rows.len().saturating_sub(1), 0)
            };
            if let Some(cell) = after.cells.get(row).and_then(|r| r.get(col)).cloned() {
                self.open_cell(cell, cx);
            }
        }
    }

    /// Takes the cell's text into a field for typing.
    ///
    /// A ragged table is re-padded first, as one undo step: Obsidian 1.15.0
    /// rewrites the table on the first click into a cell, with nothing
    /// typed, so a table is not left ragged once a caret has been in it
    /// (the `inline-title-and-table-entry` probe of 2026-11-08). The cell
    /// then opens on its padded bytes.
    fn open_cell(&mut self, span: Range<usize>, cx: &mut Context<Self>) {
        self.open_cell_at(span, None, cx);
    }

    fn open_cell_at(&mut self, span: Range<usize>, cursor: Option<usize>, cx: &mut Context<Self>) {
        let span = self.repad_table_at(span, cx);
        let Some(was) = self.buf.text().get(span.clone()).map(str::to_string) else {
            return;
        };
        // The document's caret goes with the cell, as Obsidian's does: it is
        // in the cell's source, so leaving the cell by any other means finds
        // it where the cell was.
        self.buf.collapse_cursors();
        self.buf.head = span.start;
        self.buf.anchor = span.start;
        let mut field = Field::new(Target::New, Part::Value, was.clone());
        if let Some(mut cursor) = cursor {
            cursor = cursor.min(was.len());
            while !was.is_char_boundary(cursor) {
                cursor -= 1;
            }
            field.cursor = cursor;
        }
        self.table_field = Some(CellEdit { span, field, was });
        cx.notify();
    }

    /// Re-pads the table holding the cell `span` when its bytes are not
    /// already what the writer pads them to, and returns the cell's span
    /// afterwards; a padded table and a span outside any table come back
    /// as they were.
    fn repad_table_at(&mut self, span: Range<usize>, cx: &mut Context<Self>) -> Range<usize> {
        let Some(at) = table::table_at(self.buf.text(), span.start) else {
            return span;
        };
        if at.cells.get(at.row).and_then(|r| r.get(at.col)) != Some(&span) {
            return span;
        }
        let edit = table::repad(&at);
        if self.buf.text().get(at.span.clone()) == Some(edit.text.as_str()) {
            return span;
        }
        let (row, col) = (at.row, at.col);
        let start = at.span.start;
        self.edit(at.span, &edit.text, EditKind::Other, None, cx);
        table::table_at(self.buf.text(), start + edit.cursor)
            .and_then(|after| after.cells.get(row)?.get(col).cloned())
            .unwrap_or(span)
    }

    /// Writes the open cell back into the document, if it changed.
    ///
    /// Obsidian re-pads a table only when a table command runs, so a cell
    /// edit replaces that cell's bytes and leaves the rest of the table
    /// exactly as it was. Returns `keep` shifted past the edit, so the cell
    /// a click asked for is still the right bytes afterwards.
    fn commit_table_field(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
        keep: Option<Range<usize>>,
    ) -> Option<Range<usize>> {
        let CellEdit { span, was, field } = self.table_field.take()?;
        let text = table::cell_text(&field.text);
        // The bytes have to be the ones the field was opened on: anything
        // else means the document moved underneath, and the vault is the
        // source of truth.
        if self.buf.text().get(span.clone()) != Some(was.as_str()) || text == was {
            cx.notify();
            return keep;
        }
        let grew = text.len() as isize - was.len() as isize;
        self.edit(span.clone(), &text, EditKind::Other, window, cx);
        cx.notify();
        keep.map(|k| {
            if k.start >= span.end {
                (k.start as isize + grew) as usize..(k.end as isize + grew) as usize
            } else {
                k
            }
        })
    }

    /// Whether `span` is the last cell of the last row of its table, which
    /// is where Arrow Right leaves the table.
    fn cell_is_last_of_table(&self, span: &Range<usize>) -> bool {
        let Some(at) = table::table_at(self.buf.text(), span.start) else {
            return false;
        };
        at.cells
            .last()
            .and_then(|row| row.last())
            .is_some_and(|last| last.start == span.start)
    }

    /// Enter on the last row, or Tab past the last cell: commits the open
    /// cell, appends an empty row, and opens the cell of it in the same
    /// column (`first` false) or the first (`first` true), as Obsidian 1.15.0
    /// does. `span` is the cell it was in, taken before stepping out of it:
    /// the step has already committed and closed the field by the time this
    /// runs. Nothing happens when the table cannot be found again.
    fn append_table_row(
        &mut self,
        span: Range<usize>,
        first: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut at) = table::table_at(self.buf.text(), span.start) else {
            return;
        };
        // The column the cell sits in, in the last row it was stepped out of.
        let Some(col) = at
            .cells
            .last()
            .and_then(|row| row.iter().position(|s| s.start == span.start))
        else {
            return;
        };
        at.row = at.table.rows.len() - 1;
        at.col = col;
        let Some(edit) = table::apply(&at, TableCommand::RowAfter) else {
            return;
        };
        let start = at.span.start;
        self.edit(
            at.span.clone(),
            &edit.text,
            EditKind::Other,
            Some(window),
            cx,
        );
        let Some(after) = table::table_at(self.buf.text(), start + edit.cursor) else {
            return;
        };
        let want = if first { 0 } else { col };
        if let Some(cell) = after.cells.last().and_then(|row| row.get(want)).cloned() {
            self.open_cell(cell, cx);
        }
    }

    /// Arrow Down from the last row, or Arrow Right at the end of its last
    /// cell: the cell is committed and the caret goes to column 0 of the
    /// line after the table — the way out Obsidian 1.15.0 has, since Enter
    /// only appends rows. A table that ends the note without a newline gets
    /// one, so there is a line to go to.
    fn leave_table(&mut self, span: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_table_field(Some(window), cx, None);
        let Some(at) = table::table_at(self.buf.text(), span.start) else {
            return;
        };
        let end = at.span.end;
        let len = self.buf.text().len();
        if end >= len {
            self.edit(len..len, "\n", EditKind::Other, Some(window), cx);
            self.move_to(len + 1, false, window, cx);
        } else {
            // The table's span excludes its newline; the next line starts after it.
            self.move_to(end + 1, false, window, cx);
        }
    }

    /// Arrow Up from the header row: the caret goes to the end of the line
    /// before the table, when there is one.
    fn leave_table_above(
        &mut self,
        span: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_table_field(Some(window), cx, None);
        let Some(at) = table::table_at(self.buf.text(), span.start) else {
            return;
        };
        if at.span.start > 0 {
            self.move_to(at.span.start - 1, false, window, cx);
        }
    }

    /// Opens the next cell in reading order (`dx`) or the cell below
    /// (`dy`), committing the one that is open. `false` when there is no
    /// such cell, so Tab out of the last one falls through to the editor.
    fn step_table_cell(
        &mut self,
        dx: isize,
        dy: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(span) = self.table_field.as_ref().map(|c| c.span.clone()) else {
            return false;
        };
        self.commit_table_field(Some(window), cx, None);
        // The table is re-read after the commit: the cell's own bytes may
        // have changed length.
        let Some(at) = table::table_at(self.buf.text(), span.start) else {
            return false;
        };
        let Some((row, col)) = at.cells.iter().enumerate().find_map(|(r, cells)| {
            cells
                .iter()
                .position(|s| s.start <= span.start && span.start <= s.end)
                .map(|c| (r, c))
        }) else {
            return false;
        };
        let next = if dy != 0 {
            row.checked_add_signed(dy)
                .and_then(|row| at.cells.get(row))
                .and_then(|cells| cells.get(col))
                .cloned()
        } else if dx > 0 {
            // Past the last cell of a row, Tab goes on to the next row.
            match at.cells.get(row).map(|c| c.len()) {
                Some(len) if col + 1 < len => at.cells[row].get(col + 1).cloned(),
                _ => at.cells.get(row + 1).and_then(|c| c.first()).cloned(),
            }
        } else {
            match col.checked_sub(1) {
                Some(c) => at.cells[row].get(c).cloned(),
                None => row
                    .checked_sub(1)
                    .and_then(|r| at.cells.get(r))
                    .and_then(|c| c.last())
                    .cloned(),
            }
        };
        let Some(next) = next else {
            return false;
        };
        self.open_cell(next, cx);
        self.table_field.is_some()
    }

    /// Enter in a properties field. It commits, and in the trailing input of
    /// a list value Obsidian keeps that input focused so the next item can be
    /// typed straight away — "Enter in the trailing input adds an item", with
    /// the caret still there afterwards. The bytes are the commit's alone: a
    /// freshly opened input writes nothing until it is typed into.
    fn enter_property_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let again = match self.property_field.as_ref() {
            Some(field) => match (field.key(), field.list.as_ref()) {
                (Some(key), Some(list)) if list.index >= list.items.len() => Some(key.to_string()),
                _ => None,
            },
            None => None,
        };
        self.commit_property_field(Some(window), cx);
        // The row is read after the commit: its list has just grown by the
        // item that was typed, and the new input appends after it.
        if let Some(row) =
            again.and_then(|key| self.property_rows().into_iter().find(|row| row.key == key))
        {
            self.property_field = Some(row.append_field());
        }
        cx.notify();
    }

    /// Backspace in a properties field: Obsidian's two-press pill gesture in
    /// the trailing input of a list value, and a character delete anywhere
    /// else. The first press moves focus to the last pill and writes
    /// nothing, the second removes it through the same change the pill's own
    /// remove control makes, and repeating walks backwards a pill at a time;
    /// with the list empty the input has focus again and the press does
    /// nothing (see [`properties::PillStep`]).
    fn backspace_property_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.selected_pill;
        let Some(field) = self.property_field.as_mut() else {
            return;
        };
        let key = field.key().map(str::to_string);
        let step = field.backspace(selected);
        self.selected_pill = match step {
            PillStep::Select(ix) => Some(ix),
            _ => None,
        };
        if let (PillStep::Remove(index), Some(key)) = (step, key) {
            let change = self
                .property_rows()
                .into_iter()
                .find(|row| row.key == key)
                .and_then(|row| properties::remove_item(&row, index));
            if let Some(change) = change {
                self.apply_property_changes(&[change], Some(window), cx);
            }
            // The field carries the list as it was before the removal, so it
            // is rebuilt from the row as it now stands: committing the stale
            // snapshot would write the removed item back.
            self.property_field = self
                .property_rows()
                .into_iter()
                .find(|row| row.key == key)
                .map(|row| row.append_field());
        }
        cx.notify();
    }

    fn commit_property_field(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.selected_pill = None;
        let Some(field) = self.property_field.take() else {
            return false;
        };
        let ty = match field.key() {
            Some(key) => self.property_type_of(key),
            None => props::PropertyType::Text,
        };
        if let Some(change) = properties::commit(&field, ty) {
            self.apply_property_changes(&[change], window, cx);
        }
        cx.notify();
        true
    }

    /// Drops the open field without writing it.
    fn cancel_property_field(&mut self, cx: &mut Context<Self>) -> bool {
        self.selected_pill = None;
        let had = self.property_field.take().is_some();
        if had {
            cx.notify();
        }
        had
    }

    /// A click on a Live Preview widget: an embed and a table keep it
    /// (their links and cells take their own clicks), and a math block
    /// opens for editing at the clicked row. Returns true when the click
    /// was consumed.
    /// Whether `position` is on a table's handle strip: the 14 px above its
    /// header or left of its first column, which the table widget paints
    /// outside its own bounds. The handle takes the press, so the editor
    /// must not also put the caret where it landed.
    fn on_table_handle(&self, position: Point<Pixels>) -> bool {
        if !self.live_preview {
            return false;
        }
        let strip = px(14.);
        self.layout.widgets.iter().any(|w| {
            let b = w.bounds;
            let above = position.x >= b.origin.x
                && position.x < b.origin.x + b.size.width
                && position.y >= b.origin.y - strip
                && position.y < b.origin.y;
            let left = position.y >= b.origin.y
                && position.y < b.origin.y + b.size.height
                && position.x >= b.origin.x - strip
                && position.x < b.origin.x;
            (above || left)
                && self.widgets.iter().any(|(l, widget)| {
                    *l == w.lines && matches!(widget.block, RBlock::Table { .. })
                })
        })
    }

    fn click_widget(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(w) = self
            .layout
            .widgets
            .iter()
            .find(|w| w.bounds.contains(&position))
            .cloned()
        else {
            return false;
        };
        if w.embed {
            return true;
        }
        let lh = self.layout.line_height;
        let rows = w.lines.len().max(1);
        let row_h = (w.bounds.size.height / rows as f32).max(lh);
        let row = ((position.y - w.bounds.origin.y) / row_h).floor().max(0.) as usize;
        let line = (w.lines.start + row)
            .min(w.lines.end - 1)
            .min(self.line_count() - 1);
        self.buf.collapse_cursors();
        self.buf.head = self.buf.line_starts()[line];
        self.buf.anchor = self.buf.head;
        self.buf.goal = None;
        self.buf.marked = None;
        cx.notify();
        true
    }

    /// A right click in the text: it places the caret and raises the
    /// editor's context menu, which is the workspace's to draw. The click
    /// leaves a selection it lands inside; the rows are built from the
    /// selection as it stood when the click arrived, so that text goes with
    /// the event even where the caret has just taken it away.
    fn right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .footer_hit
            .get()
            .is_some_and(|b| b.contains(&event.position))
        {
            return;
        }
        window.focus(&self.focus_handle, cx);
        let Some(at) = self.offset_at_point(window, event.position) else {
            return;
        };
        let selection = self.buf.clipboard_text(&[self.buf.selection()]);
        let selected = self.buf.selection();
        let keep = !selected.is_empty() && selected.start <= at && at <= selected.end;
        if !keep {
            self.buf.collapse_cursors();
            self.buf.goal = None;
            self.buf.marked = None;
            self.buf.head = at;
            self.buf.anchor = at;
        }
        // Not `rendered_only`: the caret has just landed in whatever was
        // clicked, which is exactly what reveals a link's source in Live
        // Preview, and the click was on the link either way.
        let cursor = self.buf.cursor_at(at);
        let link = self.link_at(cursor.line, cursor.col, false);
        cx.emit(EditorEvent::ContextMenu {
            position: event.position,
            selection,
            selected: keep,
            link,
        });
        cx.notify();
    }

    /// `editor:context-menu` ("Show context menu under cursor"): the menu a
    /// right click raises, raised at the caret instead of the pointer. The
    /// caret is inside its own selection, so a selection is kept and is
    /// both the Search row's text and what Cut and Copy act on; the link
    /// under the caret decides the rows as a click's does. Drawn at the
    /// caret, by [`caret_menu_point`], from the last frame's layout; with no
    /// frame laid out yet there is nowhere to draw it and nothing opens.
    pub fn context_menu_at_caret(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(shaped) = self.layout.cursor_line.clone() else {
            return false;
        };
        let cursor = self.cursor();
        let (row, x) = shaped.row_and_x(cursor.col);
        let rh = shaped.row_height;
        let top = self.layout.cursor_top + rh * row as f32;
        let (left, top) = caret_menu_point(
            f32::from(self.layout.content_x + x),
            f32::from(top),
            f32::from(top + rh),
        );
        let position = point(px(left), px(top));
        let selection = self.buf.clipboard_text(&[self.buf.selection()]);
        let link = self.link_at(cursor.line, cursor.col, false);
        let selected = !selection.is_empty();
        cx.emit(EditorEvent::ContextMenu {
            position,
            selection,
            selected,
            link,
        });
        true
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A press on the footer is its own rows' and buttons'.
        if self
            .footer_hit
            .get()
            .is_some_and(|b| b.contains(&event.position))
        {
            return;
        }
        window.focus(&self.focus_handle, cx);
        if self.scrollbar_mouse_down(event.position, window, cx) {
            return;
        }
        // The inline title is a field in its resting state.
        if let Some(bounds) = self.title_hit.get() {
            if bounds.contains(&event.position) && event.button == MouseButton::Left {
                self.commit_table_field(Some(window), cx, None);
                self.click_title(event, window, cx);
                return;
            }
        }
        // A press on a table's row or column handle is the handle's alone.
        if self.on_table_handle(event.position) {
            return;
        }
        // A press anywhere else abandons an open title: nothing is renamed.
        if self.title_edit.take().is_some() {
            cx.notify();
        }
        // ...and a selected table row or column.
        if self.table_select.take().is_some() {
            cx.notify();
        }
        if self.click_widget(event.position, cx) {
            return;
        }
        if self.click_rendered(event, window, cx) {
            return;
        }
        let Some(mut at) = self.offset_at_point(window, event.position) else {
            return;
        };
        // A click that is not on a cell ends the open one. Its commit may
        // change the cell's length, so the click's offset moves with it.
        if self.table_field.is_some() {
            if let Some(moved) = self.commit_table_field(Some(window), cx, Some(at..at)) {
                at = moved.start;
            }
        }
        self.buf.goal = None;
        self.buf.marked = None;
        if !event.modifiers.alt && !event.modifiers.shift {
            let line = self.buf.cursor_at(at).line;
            if let Some(marker) = self.highlights.get(line).and_then(|spans| {
                spans
                    .iter()
                    .find(|span| span.kind == HighlightKind::ThematicBreak)
            }) {
                let start = self.buf.line_starts()[line] + marker.range.start;
                let end = self.buf.line_starts()[line] + marker.range.end;
                self.buf.collapse_cursors();
                self.buf.anchor = start;
                self.buf.head = end;
                self.dragging = true;
                cx.notify();
                return;
            }
        }
        if event.modifiers.alt && event.click_count == 1 {
            // Alt+click adds a cursor (or removes the one it lands on).
            let mut cursors = self.buf.cursors();
            if let Some(ix) = cursors
                .sels
                .iter()
                .position(|s| s.is_empty() && s.head == at)
            {
                if cursors.sels.len() > 1 {
                    cursors.sels.remove(ix);
                    cursors.primary = cursors.primary.min(cursors.sels.len() - 1);
                }
            } else {
                cursors.sels.push(Sel::at(at));
                cursors.primary = cursors.sels.len() - 1;
            }
            self.buf.set_cursors(cursors);
            cx.notify();
            return;
        }
        if !event.modifiers.shift {
            self.buf.collapse_cursors();
        }
        // Double- and triple-click establish a selection on mouse down too;
        // keep the same drag lifecycle as a single click so the selection can
        // continue extending until mouse up.
        self.dragging = true;
        match event.click_count {
            2 => {
                let word = self.buf.word_at(at);
                self.buf.anchor = word.start;
                self.buf.head = word.end;
            }
            n if n >= 3 => {
                let line = self.buf.cursor_at(at).line;
                self.buf.anchor = self.buf.line_starts()[line];
                self.buf.head = self
                    .buf
                    .line_starts()
                    .get(line + 1)
                    .copied()
                    .unwrap_or(self.buf.len());
            }
            _ => {
                self.buf.head = at;
                if !event.modifiers.shift {
                    self.buf.anchor = at;
                }
            }
        }
        cx.notify();
    }

    fn mouse_drag(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.thumb_drag.is_some() {
            self.scrollbar_drag(position, window, cx);
            return;
        }
        if !self.dragging {
            return;
        }
        let bounds = self.layout.bounds;
        let lh = self.layout.line_height;
        if position.y < bounds.origin.y {
            self.scroll_by(-lh, window, cx);
        } else if position.y > bounds.bottom_left().y {
            self.scroll_by(lh, window, cx);
        }
        let clamped = point(
            position.x.max(bounds.origin.x).min(bounds.bottom_right().x),
            position
                .y
                .max(bounds.origin.y)
                .min(bounds.bottom_right().y - px(1.)),
        );
        if let Some(at) = self.offset_at_point(window, clamped) {
            self.buf.head = at;
            cx.notify();
        }
    }

    // ----- utf-16 helpers for the input handler (cursor line only) -----------

    fn utf16_to_byte(line: &str, utf16: usize) -> usize {
        let mut units = 0;
        for (i, c) in line.char_indices() {
            if units >= utf16 {
                return i;
            }
            units += c.len_utf16();
        }
        line.len()
    }

    fn byte_to_utf16(line: &str, byte: usize) -> usize {
        line[..byte.min(line.len())]
            .chars()
            .map(char::len_utf16)
            .sum()
    }

    /// A line-relative UTF-16 range on the cursor's line, as an absolute byte range.
    fn line_relative(&self, range_utf16: Range<usize>) -> Range<usize> {
        let c = self.buf.cursor_at(self.buf.head);
        let line_start = self.buf.line_starts()[c.line];
        let line = self.buf.line_text(c.line);
        line_start + Self::utf16_to_byte(line, range_utf16.start)
            ..line_start + Self::utf16_to_byte(line, range_utf16.end)
    }
}

/// Whether a widget is a ```mermaid fence drawn as its diagram.
fn is_mermaid_block(block: &RBlock) -> bool {
    matches!(block, RBlock::Code { language, .. } if tft_mermaid::is_mermaid(language.as_deref()))
}

/// The display of the bytes before a nested embed on its line -- `- `,
/// `1. `, `- [ ] `, `> `, `  ` -- or `None` for a widget that starts its
/// line. Built from the line's own highlight spans with no cursor on it,
/// so the marker reads exactly as it would on a line of text.
fn nested_prefix(line: &str, len: usize, spans: &[HighlightSpan]) -> Option<DisplayLine> {
    if len == 0 || len > line.len() || !line.is_char_boundary(len) {
        return None;
    }
    let spans: Vec<HighlightSpan> = spans
        .iter()
        .filter(|s| s.range.end <= len)
        .cloned()
        .collect();
    let mut display = preview::display_line_with(&line[..len], &spans, &[], &|_, _| None);
    // The marker has no text to strike: a done task's strikethrough would
    // land on the space after its box and read as a stray `-`.
    display.decor.task_done = false;
    Some(display)
}

/// Pairs each widget with the lines its span covers in `text`.
fn widget_lines(text: &str, widgets: Vec<Widget>) -> Vec<(Range<usize>, Widget)> {
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let line_of = |offset: usize| match starts.binary_search(&offset) {
        Ok(i) => i,
        Err(i) => i - 1,
    };
    widgets
        .into_iter()
        .map(|w| {
            let first = line_of(w.span.start);
            let last = line_of(w.span.end.saturating_sub(1).max(w.span.start));
            (first..last + 1, w)
        })
        .collect()
}

/// Obsidian's `span.code-block-flair`: the label at the top right of a
/// fence's opening line in Live Preview, which is also that block's copy
/// button -- clicked, it copies the body and raises the "Copied to your
/// clipboard" notice the reading view's own button never raises. Source
/// mode draws none at all, and an indented code block, having no fence
/// line to carry one, gets none either.
#[derive(Debug, Clone, PartialEq)]
struct Flair {
    /// The line the opening fence is on.
    line: usize,
    /// The language's display name, the info string verbatim when there is
    /// no name for it, empty when the fence carries no info string.
    label: SharedString,
    /// What a click writes: the body with `\n` endings and exactly one
    /// trailing newline removed -- the payload the reading view's own
    /// button carries, by the same rule.
    copy: String,
}

/// The display name a flair shows for an info string. The table behind it
/// is Prism's, of which six names were read out of a running Obsidian;
/// anything else is shown verbatim, which is what an unregistered
/// `tft-made-up` did.
fn language_display_name(info: &str) -> SharedString {
    match info.trim().to_ascii_lowercase().as_str() {
        "js" => "JavaScript".into(),
        "ts" => "TypeScript".into(),
        "python" => "Python".into(),
        "rust" => "Rust".into(),
        "c" => "C".into(),
        "yaml" => "YAML".into(),
        "" => SharedString::default(),
        _ => SharedString::from(info.trim().to_string()),
    }
}

/// Every fenced code block in `doc`, as the flair its opening line carries.
/// Nested blocks count: a fence inside a blockquote or a list item has an
/// opening line of its own.
fn code_flairs(text: &str, doc: &Document<'_>) -> Vec<Flair> {
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let line_of = |offset: usize| match starts.binary_search(&offset) {
        Ok(i) => i,
        Err(i) => i - 1,
    };
    let mut out = Vec::new();
    collect_flairs(&doc.blocks, &line_of, &mut out);
    out.sort_by_key(|f| f.line);
    out
}

/// The opening and closing fence lines of every fenced block in `doc`, so
/// Live Preview can hide the marker when no cursor touches the line.
fn fence_lines(text: &str, doc: &Document<'_>) -> HashSet<usize> {
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let line_of = |offset: usize| match starts.binary_search(&offset) {
        Ok(i) => i,
        Err(i) => i.saturating_sub(1),
    };
    fn walk(
        blocks: &[Block<'_>],
        text: &str,
        starts: &[usize],
        line_of: &dyn Fn(usize) -> usize,
        out: &mut HashSet<usize>,
    ) {
        for block in blocks {
            match &block.kind {
                BlockKind::CodeBlock {
                    fence: Some(fence), ..
                } => {
                    let first = line_of(block.span.start);
                    out.insert(first);
                    let last = line_of(block.span.end.saturating_sub(1).max(block.span.start));
                    if last > first {
                        let line = text
                            .get(starts[last]..)
                            .unwrap_or_default()
                            .split('\n')
                            .next()
                            .unwrap_or_default()
                            .trim_end_matches('\r');
                        if is_closing_fence(line, fence.marker, fence.length) {
                            out.insert(last);
                        }
                    }
                }
                BlockKind::CodeBlock { .. } => {}
                BlockKind::BlockQuote { children } | BlockKind::Callout { children, .. } => {
                    walk(children, text, starts, line_of, out)
                }
                BlockKind::List { items, .. } => {
                    for item in items {
                        walk(&item.children, text, starts, line_of, out);
                    }
                }
                BlockKind::FootnoteDefinition { children, .. } => {
                    walk(children, text, starts, line_of, out)
                }
                _ => {}
            }
        }
    }
    let mut out = HashSet::new();
    walk(&doc.blocks, text, &starts, &line_of, &mut out);
    out
}

/// Per line, the source ranges of internal wikilinks and embeds that do not
/// resolve. The editor and the reading view share `EmbedSource`, so both
/// fade the same links.
fn unresolved_links_per_line(
    text: &str,
    lines: &[Vec<HighlightSpan>],
    source: &dyn EmbedSource,
    source_path: &str,
) -> Vec<Vec<Range<usize>>> {
    let texts: Vec<&str> = text.split('\n').collect();
    let mut out = vec![Vec::new(); lines.len()];
    for (ix, spans) in lines.iter().enumerate() {
        let Some(line) = texts.get(ix) else { continue };
        for span in spans {
            if !matches!(span.kind, HighlightKind::Wikilink | HighlightKind::Embed) {
                continue;
            }
            let Some(t) = line.get(span.range.clone()) else {
                continue;
            };
            let Some(body) = wikilink_body(t) else {
                continue;
            };
            if source.resolve(body, source_path).is_none() {
                out[ix].push(span.range.clone());
            }
        }
    }
    out
}

/// The body between a wikilink's or embed's brackets.
fn wikilink_body(t: &str) -> Option<&str> {
    t.strip_prefix("![[")
        .or_else(|| t.strip_prefix("[["))?
        .strip_suffix("]]")
}

/// Whether `line` is a closing fence: optional blockquote markers and
/// indentation, then `marker` repeated at least `length` times, then nothing
/// but whitespace.
fn is_closing_fence(line: &str, marker: u8, length: usize) -> bool {
    let mut rest = line;
    loop {
        let trimmed = rest.trim_start_matches([' ', '\t']);
        if let Some(after) = trimmed.strip_prefix('>') {
            rest = after;
            continue;
        }
        rest = trimmed;
        break;
    }
    let run = rest.bytes().take_while(|b| *b == marker).count();
    run >= length && rest[run..].bytes().all(|b| b == b' ' || b == b'\t')
}

/// A run of highlighted code on one line, in that line's own offsets —
/// the same frame `HighlightSpan` uses, so the painter reads both the same
/// way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CodeRun {
    pub start: usize,
    pub end: usize,
    pub style: tft_highlight::Style,
}

/// Syntax highlighting for every fenced block, bucketed per line.
///
/// `highlight` is a port of Prism, which is what Obsidian highlights
/// a *rendered* block with. Obsidian's editor uses CodeMirror's own
/// tokenizer instead, and the two disagree in places — a JSON key is
/// `--code-property` in one and `--code-function` in the other — but both
/// resolve to the same eleven `--code-*` of the theme. One tokenizer is the
/// point of the crate, so TFT's two views agree with each other and both
/// match Obsidian's rendered block.
///
/// The body the parser hands back has its fence and indentation stripped,
/// so an offset in it is not an offset in the document. The mapping is done
/// a line at a time: a body line is a suffix of the document line it came
/// from, and the difference in length is the prefix the parser removed.
fn code_highlights(doc: &Document<'_>) -> Vec<Vec<CodeRun>> {
    let lines = tft_markdown::LineIndex::new(doc.source);
    let mut out: Vec<Vec<CodeRun>> = vec![Vec::new(); lines.line_count()];
    collect_code_runs(doc.source, &doc.blocks, &lines, &mut out);
    for line in &mut out {
        line.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
    }
    out
}

fn collect_code_runs(
    source: &str,
    blocks: &[Block<'_>],
    lines: &tft_markdown::LineIndex,
    out: &mut Vec<Vec<CodeRun>>,
) {
    for block in blocks {
        match &block.kind {
            BlockKind::CodeBlock {
                fence: Some(_),
                info,
                content,
            } => {
                let runs = tft_highlight::highlight(content, info.as_deref());
                if runs.is_empty() {
                    continue;
                }
                let first = lines.pos(block.span.start).line as usize;
                let last = lines
                    .pos(block.span.end.saturating_sub(1).max(block.span.start))
                    .line as usize;
                // Each body line, with where it starts in `content`, the
                // document line it came from, and the prefix stripped off it.
                let mut at = 0usize;
                let mut mapped: Vec<(usize, usize, usize, usize)> = Vec::new();
                for (ix, body_line) in content.split_inclusive('\n').enumerate() {
                    let doc_line = first + 1 + ix;
                    let start = at;
                    at += body_line.len();
                    if doc_line > last || doc_line >= lines.line_count() {
                        break;
                    }
                    let ls = lines.line_start(doc_line);
                    let le = if doc_line + 1 < lines.line_count() {
                        lines.line_start(doc_line + 1)
                    } else {
                        source.len()
                    };
                    let doc_text = source[ls..le].trim_end_matches(['\n', '\r']);
                    let body_text = body_line.trim_end_matches(['\n', '\r']);
                    // A body line the parser rebuilt rather than sliced --
                    // a tab expanded, say -- cannot be placed, so it is
                    // left plain rather than placed wrongly.
                    let Some(indent) = doc_text
                        .len()
                        .checked_sub(body_text.len())
                        .filter(|_| doc_text.ends_with(body_text))
                    else {
                        continue;
                    };
                    mapped.push((start, start + body_text.len(), doc_line, indent));
                }
                for run in runs {
                    for (line_start, line_end, doc_line, indent) in &mapped {
                        let from = run.start.max(*line_start);
                        let to = run.end.min(*line_end);
                        if to <= from {
                            continue;
                        }
                        out[*doc_line].push(CodeRun {
                            start: indent + (from - line_start),
                            end: indent + (to - line_start),
                            style: run.style,
                        });
                    }
                }
            }
            BlockKind::CodeBlock { .. } => {}
            BlockKind::BlockQuote { children } | BlockKind::Callout { children, .. } => {
                collect_code_runs(source, children, lines, out)
            }
            BlockKind::List { items, .. } => {
                for item in items {
                    collect_code_runs(source, &item.children, lines, out);
                }
            }
            _ => {}
        }
    }
}

fn collect_flairs(blocks: &[Block<'_>], line_of: &dyn Fn(usize) -> usize, out: &mut Vec<Flair>) {
    for block in blocks {
        match &block.kind {
            BlockKind::CodeBlock {
                fence: Some(_),
                info,
                content,
            } => {
                // The same normalization the reading model does: Obsidian
                // renders and copies with `\n` endings whatever the file
                // holds, and drops exactly one trailing newline.
                let body = match content.contains('\r') {
                    true => content.replace("\r\n", "\n"),
                    false => content.to_string(),
                };
                out.push(Flair {
                    line: line_of(block.span.start),
                    label: language_display_name(info.as_deref().unwrap_or("")),
                    copy: body.strip_suffix('\n').unwrap_or(&body).to_string(),
                });
            }
            BlockKind::CodeBlock { .. } => {}
            BlockKind::BlockQuote { children } | BlockKind::Callout { children, .. } => {
                collect_flairs(children, line_of, out)
            }
            BlockKind::List { items, .. } => {
                for item in items {
                    collect_flairs(&item.children, line_of, out);
                }
            }
            _ => {}
        }
    }
}

impl Focusable for Editor {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        if let Some(edit) = self.title_edit.as_ref() {
            return inline_field::text_for_range(edit, range_utf16, adjusted_range);
        }
        let line = self.buf.line_text(self.cursor().line);
        let start = Self::utf16_to_byte(line, range_utf16.start);
        let end = Self::utf16_to_byte(line, range_utf16.end);
        adjusted_range.replace(Self::byte_to_utf16(line, start)..Self::byte_to_utf16(line, end));
        Some(line[start..end].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        if let Some(edit) = self.title_edit.as_ref() {
            return Some(inline_field::selected_text_range(edit));
        }
        let c = self.cursor();
        let range = self.buf.line_range(c.line);
        let line = &self.buf.text()[range.clone()];
        let sel = self.selection();
        let (start, end) = if sel.start >= range.start && sel.end <= range.end {
            (sel.start - range.start, sel.end - range.start)
        } else {
            (c.col, c.col)
        };
        Some(UTF16Selection {
            range: Self::byte_to_utf16(line, start)..Self::byte_to_utf16(line, end),
            reversed: self.buf.head < self.buf.anchor,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        if let Some(edit) = self.title_edit.as_ref() {
            return inline_field::marked_text_range(edit);
        }
        let c = self.cursor();
        let range = self.buf.line_range(c.line);
        let marked = self.buf.marked.clone()?;
        if marked.start < range.start || marked.end > range.end {
            return None;
        }
        let line = &self.buf.text()[range.clone()];
        Some(
            Self::byte_to_utf16(line, marked.start - range.start)
                ..Self::byte_to_utf16(line, marked.end - range.start),
        )
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        if let Some(edit) = self.title_edit.as_mut() {
            edit.marked = None;
            return;
        }
        self.buf.marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The inline title takes them with its selection, as a field does.
        if let Some(edit) = self.title_edit.as_mut() {
            inline_field::replace_text_in_range(edit, range_utf16, new_text);
            cx.notify();
            return;
        }
        // A properties field takes the keystrokes while it is open; the
        // document changes once, when the field commits.
        if let Some(field) = self.active_field() {
            field.insert(new_text);
            cx.notify();
            return;
        }
        let kind = if new_text.contains('\n') {
            EditKind::Other
        } else {
            EditKind::Typing
        };
        let range = range_utf16
            .map(|r| self.line_relative(r))
            .or_else(|| self.buf.marked.clone());
        match range {
            // A ranged replacement (IME) addresses the primary cursor's line.
            Some(range) => self.edit(range, new_text, kind, Some(window), cx),
            // Auto-pairing is a typed character only: a paste has its own
            // path and an IME commit arrives as a range above.
            None => self.type_char(new_text, kind, window, cx),
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(edit) = self.title_edit.as_mut() {
            inline_field::replace_and_mark_text_in_range(
                edit,
                range_utf16,
                new_text,
                new_selected_range,
            );
            cx.notify();
            return;
        }
        let range = range_utf16
            .map(|r| self.line_relative(r))
            .or_else(|| self.buf.marked.clone())
            .unwrap_or_else(|| self.selection());
        self.edit(range.clone(), new_text, EditKind::Typing, Some(window), cx);
        let marked = range.start..range.start + new_text.len();
        if let Some(sel) = new_selected_range {
            let at = marked.start + Self::utf16_to_byte(new_text, sel.end);
            self.buf.head = self.buf.clamp_offset(at);
            self.buf.anchor = self.buf.head;
        }
        self.buf.marked = Some(marked);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if let Some(edit) = self.title_edit.as_ref() {
            let layout = self.title_layout.borrow();
            let layout = layout.as_ref()?;
            let bounds = self.title_hit.get()?;
            return Some(inline_field::bounds_for_range(
                edit,
                layout,
                range_utf16,
                bounds,
            ));
        }
        let shaped = self.layout.cursor_line.clone()?;
        let line = self.buf.line_text(self.cursor().line);
        let start = Self::utf16_to_byte(line, range_utf16.start);
        let end = Self::utf16_to_byte(line, range_utf16.end);
        let rh = shaped.row_height;
        let (row, x0) = shaped.row_and_x(start);
        let (_, x1) = shaped.row_and_x(end);
        let y = self.layout.cursor_top + rh * row as f32;
        let x = self.layout.content_x;
        Some(Bounds::from_corners(
            point(x + x0, y),
            point(x + x1.max(x0), y + rh),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let edit = self.title_edit.as_ref()?;
        let layout = self.title_layout.borrow();
        let layout = layout.as_ref()?;
        self.title_hit.get()?;
        let at = layout.offset_for(point, edit.field.text())?;
        Some(crate::title_field::byte_to_utf16(edit.field.text(), at))
    }
}

impl Render for Editor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "browser-test")]
        self.publish_browser_test_state();
        let theme = cx.global::<Theme>().clone();
        self.palette = Palette::from_theme(&theme);
        let base = theme.base_font_size;
        let panel = self.find.open.then(|| self.render_find_panel(&theme, cx));
        // offering rows for.
        let popup = self.suggest.take().map(|state| {
            let element = self
                .suggest_anchor(&state)
                .map(|anchor| crate::suggest::render(&state, &anchor, &theme, cx));
            self.suggest = Some(state);
            element
        });
        let editor = div()
            // A second identifier while the popup is up: its own bindings
            // match deeper than the workspace's and so shadow them.
            .key_context(if self.suggest.is_some() {
                "Editor SuggestPopup"
            } else {
                "Editor"
            })
            .track_focus(&self.focus_handle)
            .size_full()
            .font_family(theme.text_font.clone())
            .text_size(px(base))
            .line_height(px(base * 1.5))
            .text_color(theme.tokens.text_normal)
            .on_action(cx.listener(Self::move_left))
            .on_action(cx.listener(Self::move_right))
            .on_action(cx.listener(Self::move_up))
            .on_action(cx.listener(Self::move_down))
            .on_action(cx.listener(Self::move_word_left))
            .on_action(cx.listener(Self::move_word_right))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::line_start))
            .on_action(cx.listener(Self::line_end))
            .on_action(cx.listener(Self::document_start))
            .on_action(cx.listener(Self::document_end))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_line_start))
            .on_action(cx.listener(Self::select_line_end))
            .on_action(cx.listener(Self::select_page_up))
            .on_action(cx.listener(Self::select_page_down))
            .on_action(cx.listener(Self::select_document_start))
            .on_action(cx.listener(Self::select_document_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete_to_line_start))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::newline_plain))
            .on_action(cx.listener(Self::tab))
            .on_action(cx.listener(Self::outdent))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::paste_plain_action))
            .on_drag_move(cx.listener(Self::drag_paths_over))
            .on_action(cx.listener(Self::close_find))
            .on_action(cx.listener(Self::add_cursor_above))
            .on_action(cx.listener(Self::add_cursor_below))
            .child(EditorElement {
                editor: cx.entity(),
            });
        div()
            .relative()
            .size_full()
            .child(editor)
            .children(panel)
            .children(popup.flatten())
    }
}

impl Editor {
    /// Obsidian's search panel: a floating box at the top right of the
    /// editor with the query, previous and next, the match count, and the
    /// replace row with its field and buttons.
    fn render_find_panel(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.find.matches.len();
        let query_empty = self.find.query.read(cx).text().is_empty();
        let status: SharedString = match (query_empty, self.find.current) {
            (true, _) => String::new(),
            (false, Some(ix)) => format!("{} of {count}", ix + 1),
            (false, None) if count == 0 => "No results".to_string(),
            (false, None) => format!("{count} results"),
        }
        .into();
        let replace_shown = self.find.replace_shown;
        let opts = self.find.opts;
        let button = |id: &'static str, label: &'static str, theme: &Theme| {
            div()
                .id(id)
                .px_2()
                .py_px()
                .rounded_sm()
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(theme.tokens.text_normal)
                .bg(theme.tokens.background_modifier_hover)
                .hover(|s| s.bg(theme.tokens.background_modifier_hover))
                .child(label)
        };
        // A toggle shows its state with the accent color.
        let toggle = |id: &'static str, label: &'static str, on: bool, theme: &Theme| {
            let mut b = button(id, label, theme).border_1();
            b = if on {
                b.border_color(theme.tokens.interactive_accent)
                    .text_color(theme.tokens.interactive_accent)
            } else {
                b.border_color(theme.tokens.background_modifier_hover)
            };
            b
        };
        let find_row =
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(div().w(px(220.)).child(self.find.query.clone()))
                .child(
                    toggle("find-match-case", "Aa", opts.match_case, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_find_option(false, cx))),
                )
                .child(
                    toggle("find-regex", ".*", opts.regex, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_find_option(true, cx))),
                )
                .child(
                    button("find-prev", "↑", theme)
                        .on_click(cx.listener(|this, _, _, cx| this.find_step(false, cx))),
                )
                .child(
                    button("find-next", "↓", theme)
                        .on_click(cx.listener(|this, _, _, cx| this.find_step(true, cx))),
                )
                .child(button("find-all", "Find all", theme).on_click(
                    cx.listener(|this, _, window, cx| this.find_all(&FindAll, window, cx)),
                ))
                .child(
                    div()
                        .min_w(px(70.))
                        .text_size(px(11.))
                        .text_color(theme.tokens.text_muted)
                        .child(status),
                )
                .child(
                    button(
                        "find-toggle-replace",
                        if replace_shown {
                            "Replace ▴"
                        } else {
                            "Replace ▾"
                        },
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.find.replace_shown = !this.find.replace_shown;
                        cx.notify();
                    })),
                )
                .child(button("find-close", "×", theme).on_click(
                    cx.listener(|this, _, window, cx| this.close_find(&CloseFind, window, cx)),
                ));
        let replace_row = replace_shown.then(|| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(div().w(px(220.)).child(self.find.replacement.clone()))
                .child(
                    button("replace-one", "Replace", theme)
                        .on_click(cx.listener(|this, _, _, cx| this.replace_next(cx))),
                )
                .child(
                    button("replace-all", "Replace all", theme)
                        .on_click(cx.listener(|this, _, _, cx| this.replace_all(cx))),
                )
        });
        crate::ui::find_panel("find-panel", theme)
            .on_action(cx.listener(Self::find_previous))
            .on_action(cx.listener(Self::find_next))
            .on_action(cx.listener(Self::find_all))
            .on_action(cx.listener(Self::close_find))
            .on_action(cx.listener(Self::focus_other_field))
            .child(find_row)
            .children(replace_row)
    }
}

// ---------------------------------------------------------------------------
// Element

/// Styles one flattened highlight segment on top of the base text style.
/// `done` marks a checked task's line, whose text is muted and struck
/// through; the checkbox glyph keeps its own colour and is left unstruck,
/// since it stands in for Obsidian's `<input>` rather than for text.
fn run_for(
    kinds: &[HighlightKind],
    base: &TextStyle,
    len: usize,
    p: &Palette,
    done: bool,
) -> TextRun {
    let mut font = base.font();
    let mut color: Hsla = base.color;
    let mut background_color = None;
    let mut underline = None;
    let mut strikethrough = None;
    for kind in kinds {
        match kind {
            HighlightKind::Heading(h) => {
                // The setext underline row is the heading's markup: it keeps
                // its own line, but body weight and body size (`line_block`),
                // which is what Obsidian computes for
                // `cm-formatting-header` — 16 px at 400.
                //
                // Headings stay the body's colour: TFT's primary accent on
                // every `#`/`##` row was too loud against the text.
                if !h.underline {
                    font.weight = FontWeight::BOLD;
                }
            }
            HighlightKind::Wikilink | HighlightKind::Embed | HighlightKind::Link => {
                color = p.link;
                underline = Some(UnderlineStyle {
                    color: Some(p.link),
                    thickness: px(1.),
                    wavy: false,
                });
            }
            HighlightKind::Url | HighlightKind::Footnote => color = p.link,
            HighlightKind::Tag => color = p.tag,
            HighlightKind::Code | HighlightKind::CodeBlock => {
                font = Font {
                    family: p.mono.clone(),
                    ..font
                };
                background_color = Some(p.code_bg);
            }
            HighlightKind::Emphasis => font.style = FontStyle::Italic,
            HighlightKind::Strong => font.weight = FontWeight::BOLD,
            HighlightKind::Strikethrough => {
                strikethrough = Some(StrikethroughStyle {
                    thickness: px(1.),
                    color: Some(color),
                });
            }
            HighlightKind::Highlight => background_color = Some(p.highlight_bg),
            HighlightKind::Comment
            | HighlightKind::Frontmatter
            | HighlightKind::BlockId
            | HighlightKind::ThematicBreak
            | HighlightKind::QuoteMarker
            | HighlightKind::Html => color = p.muted,
            HighlightKind::Math => color = p.accent,
            HighlightKind::Callout => color = p.text,
            HighlightKind::ListMarker => {
                color = p.muted;
                color.l = (color.l - 0.1).max(0.0);
            }
            // The source marker is replaced by an invisible-width box placeholder;
            // the visible checkbox is painted separately from `p.checkbox`.
            HighlightKind::Task => color = p.accent,
        }
    }
    if done && !kinds.contains(&HighlightKind::Task) {
        color = p.muted;
        strikethrough = Some(StrikethroughStyle {
            thickness: px(1.),
            color: Some(color),
        });
    }
    TextRun {
        len,
        font,
        color,
        background_color,
        underline,
        strikethrough,
    }
}

/// Builds runs covering the display text: the source's highlighted
/// segments carried through copied pieces, a substitution styled as the
/// construct it stands for.
/// The palette entry a highlighted code run is painted from. The editor's
/// `Palette` is derived from the theme registry, so these are the same
/// `--code-*` the reading view uses.
fn code_colour(paint: tft_highlight::Paint, p: &Palette) -> Hsla {
    use tft_highlight::Paint;
    p.code[match paint {
        Paint::Normal => 0,
        Paint::Comment => 1,
        Paint::Keyword => 2,
        Paint::String => 3,
        Paint::Function => 4,
        Paint::Value => 5,
        Paint::Operator => 6,
        Paint::Punctuation => 7,
        Paint::Property => 8,
        Paint::Tag => 9,
        Paint::Important => 10,
    }]
}

/// GPUI shapes a line by the byte lengths of its runs and slices the text at
/// each cumulative length, so every one of those ends must fall on a char
/// boundary. Highlight spans come from a parse that may be one edit behind
/// the buffer; a range computed on the old Korean text can end inside a glyph
/// of the text now being shaped. Clip each run to the boundary rather than
/// letting `shape_text` abort the app; the style shifts by a glyph at most,
/// until the next parse lands.
fn clip_runs(text: &str, runs: Vec<TextRun>, fallback: TextRun) -> Vec<TextRun> {
    let mut out: Vec<TextRun> = Vec::new();
    let mut at = 0;
    for mut run in runs {
        if run.len == 0 || at >= text.len() {
            continue;
        }
        let mut end = (at + run.len).min(text.len());
        while end > at && !text.is_char_boundary(end) {
            end -= 1;
        }
        // A run shorter than the glyph at `at` has no boundary to stop on;
        // the next run (or the tail) takes that text.
        if end == at {
            continue;
        }
        run.len = end - at;
        out.push(run);
        at = end;
        if at == text.len() {
            break;
        }
    }
    if at < text.len() {
        let mut tail = out.last().cloned().unwrap_or(fallback);
        tail.len = text.len() - at;
        out.push(tail);
    }
    out
}

fn runs_for_display(
    display: &DisplayLine,
    spans: &[HighlightSpan],
    code: &[CodeRun],
    base: &TextStyle,
    p: &Palette,
) -> Vec<TextRun> {
    let flat = flatten(spans);
    let done = display.decor.task_done;
    let mut runs: Vec<TextRun> = Vec::new();
    let mut push = |run: TextRun| {
        if run.len > 0 {
            runs.push(run);
        }
    };
    for piece in &display.pieces {
        match piece {
            Piece::Copy { source, len, .. } => {
                let (s0, s1) = (*source, source + len);
                let mut at = s0;
                let mut emit = |kinds: &[HighlightKind], from: usize, to: usize| {
                    // Inside a fenced block the code runs decide the colour
                    // and the emphasis; everything else about the run --
                    // the mono family, the block's background -- stays what
                    // the markdown span said.
                    let mut cut = from;
                    for run in code.iter().filter(|r| r.end > from && r.start < to) {
                        let (a, b) = (run.start.max(from), run.end.min(to));
                        if b <= a || a < cut {
                            continue;
                        }
                        if a > cut {
                            push(run_for(kinds, base, a - cut, p, done));
                        }
                        let mut text = run_for(kinds, base, b - a, p, done);
                        text.color = code_colour(run.style.paint, p);
                        if run.style.bold {
                            text.font.weight = FontWeight::BOLD;
                        }
                        if run.style.italic {
                            text.font.style = FontStyle::Italic;
                        }
                        push(text);
                        cut = b;
                    }
                    if cut < to {
                        push(run_for(kinds, base, to - cut, p, done));
                    }
                };
                for (range, kinds) in &flat {
                    let start = range.start.max(s0);
                    let end = range.end.min(s1);
                    if end <= start || start < at {
                        continue;
                    }
                    if start > at {
                        emit(&[], at, start);
                    }
                    emit(kinds, start, end);
                    at = end;
                }
                if at < s1 {
                    emit(&[], at, s1);
                }
            }
            Piece::Sub {
                display: at,
                source,
                len,
                kind,
            } => {
                if *len == 0 {
                    continue;
                }
                let kinds = flat
                    .iter()
                    .find(|(r, _)| r.start <= source.start && source.start < r.end)
                    .map(|(_, k)| k.clone())
                    .unwrap_or_else(|| vec![*kind]);
                // An inline HTML element drawn as itself: the constructs
                // around it (a heading, a `**strong**` it sits in) and then
                // its own tags' styles, never the muted colour of its source.
                let element = (*kind == HighlightKind::Html)
                    .then(|| display.html.iter().find(|h| h.display.start == *at))
                    .flatten();
                match element {
                    Some(element) => {
                        let outer: Vec<HighlightKind> = kinds
                            .into_iter()
                            .filter(|k| *k != HighlightKind::Html)
                            .collect();
                        let mut cut = 0;
                        let mut emit = |to: usize, style: InlineStyle| {
                            if to > cut {
                                let mut run = run_for(&outer, base, to - cut, p, done);
                                style_html_run(&mut run, style, p);
                                push(run);
                                cut = to;
                            }
                        };
                        for (range, style) in &element.runs {
                            emit(range.start, InlineStyle::default());
                            emit(range.end, *style);
                        }
                        emit(*len, InlineStyle::default());
                    }
                    None => push(run_for(&kinds, base, *len, p, done)),
                }
            }
        }
    }
    if runs.is_empty() {
        runs.push(base.to_run(0));
    }
    if !display.unresolved.is_empty() {
        let mut at = 0;
        for run in &mut runs {
            let range = at..at + run.len;
            at += run.len;
            if display
                .unresolved
                .iter()
                .any(|u| u.start < range.end && range.start < u.end)
            {
                run.color.a *= 0.5;
                if let Some(underline) = &mut run.underline {
                    if let Some(color) = &mut underline.color {
                        color.a *= 0.5;
                    }
                }
            }
        }
    }
    if done {
        // The gap between a done task's box and its text is not struck: a
        // struck space reads as a stray `-` before the words.
        for task in &display.tasks {
            let rest = &display.text[task.display.end..];
            let gap = rest.len() - rest.trim_start_matches([' ', '\t']).len();
            unstrike(&mut runs, task.display.end..task.display.end + gap);
        }
    }
    runs
}

/// Clears the strikethrough of the display bytes `range` in `runs`,
/// splitting a run that straddles either end.
fn unstrike(runs: &mut Vec<TextRun>, range: Range<usize>) {
    if range.is_empty() {
        return;
    }
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut at = 0;
    for run in runs.drain(..) {
        let (start, end) = (at, at + run.len);
        at = end;
        let (a, b) = (range.start.clamp(start, end), range.end.clamp(start, end));
        if a == b || run.strikethrough.is_none() {
            out.push(run);
            continue;
        }
        for (from, to, strike) in [(start, a, true), (a, b, false), (b, end, true)] {
            if to > from {
                let mut piece = run.clone();
                piece.len = to - from;
                if !strike {
                    piece.strikethrough = None;
                }
                out.push(piece);
            }
        }
    }
    *runs = out;
}

/// Lays an inline HTML element's own style over its run, the way the
/// reading view draws the same tags: `<kbd>` wears inline code's box,
/// `<u>` underlines in the text colour, a raw `<a href>` is a link, and an
/// inline `style`'s colour and background apply. `<mark>` is the one that
/// differs: in Live Preview's widget it is the browser's own yellow behind
/// black text, not the theme's highlight (probe of 2026-11-04, again on
/// 1.15.0 on 2026-11-15). `<sup>`, `<sub>` and `<small>` are painted over
/// placeholders at their own size (`InlineHtml::scripts`).
fn style_html_run(run: &mut TextRun, s: InlineStyle, p: &Palette) {
    if s.bold {
        run.font.weight = FontWeight::BOLD;
    }
    if s.italic {
        run.font.style = FontStyle::Italic;
    }
    if s.code || s.kbd {
        run.font = Font {
            family: p.mono.clone(),
            ..run.font.clone()
        };
        run.background_color = Some(p.code_bg);
    }
    if s.highlight {
        run.background_color = Some(gpui::rgb(0xffff00).into());
        run.color = gpui::black();
    }
    if let Some(c) = s.color {
        run.color = crate::reading::view::rgba_hsla(c);
    }
    if let Some(c) = s.background {
        run.background_color = Some(crate::reading::view::rgba_hsla(c));
    }
    if s.strike {
        run.strikethrough = Some(StrikethroughStyle {
            thickness: px(1.),
            color: Some(run.color),
        });
    }
    if s.underline {
        run.underline = Some(UnderlineStyle {
            color: Some(run.color),
            thickness: px(1.),
            wavy: false,
        });
    }
    if s.link {
        run.color = p.link;
        run.underline = Some(UnderlineStyle {
            color: Some(p.link),
            thickness: px(1.),
            wavy: false,
        });
    }
}

/// Paints each task's box over its placeholder in `shaped`, whose first row
/// starts at `origin`: a rounded square of about an em, at the left of the
/// placeholder and centred on the row, outlined while open and filled with
/// a drawn tick when checked -- the reading view's box, from the same
/// tokens, and nothing a fallback font can turn into an emoji.
fn paint_task_boxes(
    shaped: &Shaped,
    origin: Point<Pixels>,
    em: Pixels,
    p: &Palette,
    window: &mut Window,
) {
    let rh = shaped.row_height;
    for task in &shaped.display.tasks {
        let start = shaped.display_point(task.display.start);
        let end = shaped.display_point(task.display.end);
        let room = if end.y == start.y {
            (end.x - start.x).abs()
        } else {
            em
        };
        // On a right-to-left line the box's start is its right edge.
        let start = if end.y == start.y && end.x < start.x {
            end
        } else {
            start
        };
        let side = (em * 0.9).min(room).max(px(8.));
        let top = origin.y + start.y + (rh - side) / 2.;
        let left = origin.x + start.x + px(1.);
        let bounds = Bounds::new(point(left, top), size(side, side));
        let quad = if task.checked {
            fill(bounds, p.checkbox).border_color(p.checkbox)
        } else {
            fill(bounds, gpui::transparent_black()).border_color(p.checkbox_border)
        };
        window.paint_quad(quad.border_widths(px(1.)).corner_radii(px(3.)));
        if task.checked {
            let at = |x: f32, y: f32| point(left + side * x, top + side * y);
            let mut tick = gpui::PathBuilder::stroke((side * 0.12).max(px(1.5)));
            tick.move_to(at(0.25, 0.52));
            tick.line_to(at(0.43, 0.70));
            tick.line_to(at(0.76, 0.32));
            if let Ok(path) = tick.build() {
                window.paint_path(path, p.checkbox_marker);
            }
        }
    }
}

/// The indentation guides of one painted line, a line `shaped.height()`
/// tall from `top`: one per indent unit of its leading whitespace, each in
/// `--indentation-guide-color`, or the active colour where it is the guide
/// the caret lights.
#[allow(clippy::too_many_arguments)]
fn line_guides(
    shaped: &Shaped,
    source: &str,
    line: usize,
    tab_size: u8,
    live: bool,
    active: Option<&tft_text::gutter::ActiveGuide>,
    content_x: Pixels,
    top: Pixels,
    font_size: Pixels,
    p: &Palette,
) -> Vec<PaintQuad> {
    let units = tft_text::gutter::indent_units(source, tab_size);
    if units.is_empty() {
        return Vec::new();
    }
    let code = shaped.display.decor.code_block;
    // Under the parent's marker: Obsidian's Live Preview bullet stands
    // 0.85 em into its unit and its guide with it; TFT's stands at the
    // start of its marker, a quarter em in, as Source view's dash does.
    let offset = match (live, code) {
        (true, true) => 0.,
        _ => gutter::GUIDE_SOURCE_EM,
    };
    // A wrapped line's further rows start at the text's edge (TFT has
    // no hanging indent), so its guides stop with its first row rather
    // than cross them.
    let height = if shaped.rows() > 1 {
        shaped.row_height
    } else {
        shaped.height()
    };
    // A code block's text is the monospace `--code-size`, 0.875 em.
    let em = font_size * shaped.display.scale * if code { 0.875 } else { 1. };
    let rtl = shaped.is_rtl();
    units
        .iter()
        .enumerate()
        .map(|(level, &byte)| {
            let (_, x) = shaped.row_and_x(byte);
            let lit = active.is_some_and(|a| a.level == level && a.lines.contains(&line));
            let color = if lit { p.guide_active } else { p.guide };
            gutter::guide(content_x + x, top, height, em, offset, rtl, color)
        })
        .collect()
}

/// Shapes a display line at the editor's font, scaled for a heading.
#[allow(clippy::too_many_arguments)]
fn shape_display(
    window: &mut Window,
    style: &TextStyle,
    font_size: Pixels,
    line_height: Pixels,
    wrap_width: Option<Pixels>,
    display: DisplayLine,
    spans: &[HighlightSpan],
    code: &[CodeRun],
    p: &Palette,
    rtl: bool,
    live: bool,
) -> Shaped {
    // A code block's lines run left to right whatever their text (Obsidian
    // 1.15.0 kept them `direction: ltr` under a right-to-left `dir`).
    let rtl = rtl && !display.decor.code_block;
    let runs = clip_runs(
        &display.text,
        runs_for_display(&display, spans, code, style, p),
        style.to_run(0),
    );
    let size = font_size * display.scale;
    // Headings keep Obsidian's tighter line height, never below the body's.
    let row_height = if display.scale > 1.0 {
        (size * 1.2).max(line_height)
    } else {
        line_height
    };
    let line = window
        .text_system()
        .shape_text(
            SharedString::from(display.text.clone()),
            size,
            &runs,
            // A right-to-left line is broken into rows below, not by gpui.
            if rtl { None } else { wrap_width },
            None,
        )
        .ok()
        .and_then(|lines| lines.into_iter().next())
        .unwrap_or_default();
    let rtl = rtl.then(|| rtl_rows(window, &display.text, &line, &runs, size, wrap_width));
    let ltr = if live && rtl.is_none() {
        hanging_marker(&display, spans).and_then(|marker| {
            ltr_rows(
                window,
                &display.text,
                &line,
                &runs,
                size,
                wrap_width,
                marker,
            )
        })
    } else {
        None
    };
    // A line with a tall inline formula (a fraction, a sum with limits)
    // grows to hold it, the way CodeMirror's line grows around an inline
    // widget; every wrapped row of the line shares the height.
    let mut row_height = row_height;
    if !display.math.is_empty() {
        let layout = &line.unwrapped_layout;
        let mut extra = px(0.);
        for m in &display.math {
            if let Ok(formula) = tft_math::typeset(&m.tex, m.block) {
                extra = extra.max(crate::math::inline_overflow(
                    &formula,
                    size,
                    layout.ascent,
                    layout.descent,
                ));
            }
        }
        row_height += extra;
    }
    Shaped {
        display,
        line,
        ltr,
        row_height,
        rtl,
    }
}

/// The display bytes of a list item's marker, when the line is a list item
/// that has text after its marker. A task's checkbox is different: the box
/// is painted from its own placeholder, so a task keeps its wrap as it was.
fn hanging_marker(display: &DisplayLine, spans: &[HighlightSpan]) -> Option<Range<usize>> {
    if !display.tasks.is_empty() {
        return None;
    }
    let span = spans
        .iter()
        .find(|span| span.kind == HighlightKind::ListMarker)?;
    let start = display.to_display(span.range.start);
    let end = display.to_display(span.range.end);
    if end <= start || end >= display.text.len() {
        return None;
    }
    let before = display.text.get(..start)?;
    if before.chars().any(|c| c != ' ' && !c.is_whitespace()) {
        return None;
    }
    display.text.get(start..end)?;
    Some(start..end)
}

struct EditorElement {
    editor: Entity<Editor>,
}

/// A widget laid out for this frame, ready to paint.
struct WidgetPaint {
    lines: Range<usize>,
    visible: VisibleLine,
    bounds: Bounds<Pixels>,
    embed: bool,
    element: AnyElement,
    /// The list or quote marker in front of a nested embed, shaped as the
    /// line's own text, and where it is painted.
    prefix: Option<(Point<Pixels>, Shaped)>,
}

struct Prepaint {
    lines: Vec<(VisibleLine, Shaped)>,
    /// What the mouse listeners ask whether the pointer is really on the
    /// text and not on something painted over it.
    hitbox: Hitbox,
    widgets: Vec<WidgetPaint>,
    /// Live Preview's code-block flairs, painted over the lines.
    flairs: Vec<AnyElement>,
    /// The inline title, when the top of the note is in view.
    header: Option<AnyElement>,
    /// What the host draws under the last line, when the end is reached.
    footer: Option<AnyElement>,
    /// Quote bars, code block bands and rules, behind the text.
    decor: Vec<PaintQuad>,
    /// The find query's matches, over the runs' backgrounds (an inline code
    /// span's is opaque) and under the text.
    matches: Vec<PaintQuad>,
    /// The line numbers, when `showLineNumber` is on.
    numbers: Vec<gutter::Number>,
    /// The indentation guides, over the runs' backgrounds (a code block's
    /// is one) and under the text.
    guides: Vec<PaintQuad>,
    line_height: Pixels,
    font_size: Pixels,
    text_style: TextStyle,
    wrap_width: Option<Pixels>,
    content_x: Pixels,
    selection: Vec<PaintQuad>,
    cursors: Vec<PaintQuad>,
    cursor_line: Option<Arc<Shaped>>,
    cursor_top: Pixels,
    /// `scroll_px` was past the anchor line's rows; the clamped value.
    scroll_px: Pixels,
    scrollbar: Option<Scrollbar>,
    thumb_dragging: bool,
    prepaint_ms: f64,
}

impl IntoElement for EditorElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let started = Instant::now();
        // The listeners this element registers are raw window listeners,
        // which fire for any point inside its bounds; a panel over the text
        // — the find panel, a modal — owns its own clicks, and this hitbox
        // is how a listener asks whether one of those took the point first.
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let lh = window.line_height();
        let theme = cx.global::<Theme>().clone();
        let entity = self.editor.clone();
        // The editor is leased for the frame so widgets (GPUI elements
        // built from the reading renderer) can be laid out with the app
        // at hand while its lines are read.
        self.editor.update(cx, |editor, cx| {
            // Measured before any line is shaped, so this frame's inline
            // formulas already have placeholders.
            editor.spaces = Some((
                font_size,
                SpaceWidths::measure(window.text_system(), &text_style.font(), font_size),
            ));
            editor.script_measure = Some((window.text_system().clone(), text_style.font()));
            // A cursor sent into a fold from outside (a link, a search hit,
            // an outline row) opens it before anything is laid out.
            if editor.pending_reveal {
                editor.unfold_at_cursor();
            }
            let palette = editor.palette.clone();
            let highlights = editor.highlights.clone();
            let code_runs = editor.code_runs.clone();
            let flairs = editor.flairs.clone();
            let count = editor.line_count();
            let scroll_line = editor.scroll_line.min(count - 1);
            let mut scroll_px = editor.scroll_px;
            let cursors = editor.buf.cursors();
            let head = editor.buf.head;
            let focused = editor.focus_handle.is_focused(window);
            let block: Option<usize> = None;
            let thumb_dragging = editor.thumb_drag.is_some();
            let available = (bounds.size.width - px(GUTTER * 2.)).max(px(50.));
            let column_width = if editor.readable_line_length {
                available.min(px(READABLE_WIDTH))
            } else {
                available
            };
            let column_x = bounds.origin.x + (bounds.size.width - column_width) / 2.;
            // The line numbers take their column out of the text's, at the
            // start edge; the inline title, the properties block and the
            // footer keep the whole column.
            let chrome = editor.chrome;
            let gutter_width = chrome
                .line_numbers
                .then(|| gutter::gutter_width(window, &palette.ui_font, count));
            let columns =
                gutter::columns(column_x, column_width, gutter_width, chrome.right_to_left);
            let (content_x, content_width) = (columns.text_x, columns.text_width);
            let mut numbers: Vec<gutter::Number> = Vec::new();
            // The guides the caret lights: its list item's depth, on the
            // lines under it.
            let active_guide = if chrome.indent_guides {
                let head_line = editor.buf.cursor_at(head).line;
                tft_text::gutter::active_guide(
                    |i| (i < count).then(|| editor.buf.line_text(i)),
                    head_line,
                    editor.tab_size,
                )
            } else {
                None
            };
            let wrap_width = Some(content_width);

            let live = editor.live_preview;
            let matches: &[Range<usize>] = if editor.find.open {
                &editor.find.matches
            } else {
                &[]
            };
            let current_match = editor.find.current;
            let on_link: LinkHandler = Rc::new({
                let entity = entity.clone();
                move |target, _, cx| {
                    entity.update(cx, |_, cx| cx.emit(EditorEvent::OpenLink(target)));
                }
            });
            let on_toggle: ToggleHandler = Rc::new({
                let entity = entity.clone();
                move |id, cx| {
                    entity.update(cx, |e, cx| {
                        if id == properties::PROPERTIES_FOLD_ID {
                            e.properties_folded = !e.properties_folded;
                        } else if !e.callout_folds.remove(&id) {
                            e.callout_folds.insert(id);
                        }
                        cx.notify();
                    });
                }
            });
            // The properties block's fold state travels in the toggled set,
            // the same place the reading view keeps callout folds.
            let mut no_toggles = editor.callout_folds.clone();
            if editor.properties_folded {
                no_toggles.insert(properties::PROPERTIES_FOLD_ID);
            }
            let property_types = editor.property_types.clone();
            // Live Preview's properties block is editable: the open field is
            // drawn with its caret, and clicks come back as actions. A field
            // the File properties pane opened is drawn there, not here.
            let own = !editor.property_in_pane;
            let properties_host = PropertiesHost {
                field: editor.property_field.clone().filter(|_| own),
                selected_pill: editor.selected_pill.filter(|_| own),
                mode: editor.properties_in_document,
                menu: editor.property_menu.clone().filter(|_| own),
                heading: true,
                on_action: Rc::new({
                    let entity = entity.clone();
                    move |action, window, cx| {
                        entity.update(cx, |e, cx| {
                            e.property_in_pane = false;
                            e.property_action(action, window, cx)
                        });
                    }
                }),
            };
            let table_host = TableHost {
                cell: editor
                    .table_field
                    .as_ref()
                    .map(|c| (c.span.clone(), c.field.clone())),
                select: editor.table_select,
                drag: editor.table_drag,
                on_action: Rc::new({
                    let entity = entity.clone();
                    move |action, window, cx| {
                        entity.update(cx, |e, cx| e.table_action(action, window, cx));
                    }
                }),
            };
            let renderer = Renderer::new(
                &theme,
                window.text_system().clone(),
                f32::from(content_width),
                &no_toggles,
                &property_types,
                Some(&properties_host),
                Some(&table_host),
                on_link,
                on_toggle,
            );
            let renderer = renderer.with_chrome(chrome);
            let mut lines: Vec<(VisibleLine, Shaped)> = Vec::new();
            let mut widgets: Vec<WidgetPaint> = Vec::new();
            let mut flair_elements: Vec<AnyElement> = Vec::new();
            let mut decor_quads = Vec::new();
            let mut match_quads = Vec::new();
            let mut guide_quads = Vec::new();
            let mut selection_quads = Vec::new();
            let mut cursor_quads = Vec::new();
            let mut cursor_top = px(0.);
            let mut y = bounds.origin.y - scroll_px;
            let mut line = scroll_line;
            // The header above line 0: the top padding and, with
            // `showInlineTitle`, the note's name as an h1 — what the
            // reading view's header row holds, at the same height, so the
            // text does not move on a mode switch. It scrolls with the
            // text as part of line 0, which is why `scroll_px` on that line
            // is measured from the header's top, not the line's.
            let title = editor
                .inline_title()
                .map(|t| SharedString::from(t.to_string()));
            let mut header_h = editor.header_height();
            let mut lead = if scroll_line == 0 { header_h } else { px(0.) };
            let mut header = None;
            editor.title_hit.set(None);
            if scroll_line == 0 {
                if let Some(title) = title {
                    let (scale, weight, line_height) = crate::theme::heading_style(1);
                    let h1 = font_size * scale;
                    let origin = point(column_x, y + px(crate::reading::view::HEADER_TOP));
                    let mut element = match editor.title_edit.clone() {
                        // Entered: the title is a field, painted as a shaped
                        // line with its selection and caret, the way the
                        // view header's is.
                        Some(edit) => {
                            let layout_slot = editor.title_layout.clone();
                            let prev = layout_slot
                                .borrow()
                                .as_ref()
                                .map(|l| l.scroll_x)
                                .unwrap_or(px(0.));
                            let text = SharedString::from(edit.field.text().to_string());
                            let color = palette.text;
                            let mut selection = palette.selection;
                            selection.a = selection.a.max(0.3);
                            let shape_edit = edit.clone();
                            div()
                                .w(column_width)
                                .h(h1 * line_height)
                                .text_size(h1)
                                .font_weight(FontWeight(weight))
                                .text_color(color)
                                .child(
                                    gpui::canvas(
                                        move |bounds, window, _| {
                                            inline_field::shape(
                                                text.clone(),
                                                Some(&shape_edit),
                                                color,
                                                true,
                                                bounds,
                                                prev,
                                                window,
                                            )
                                        },
                                        move |bounds, prepaint, window, cx| {
                                            let layout = inline_field::paint(
                                                prepaint, bounds, selection, color, window, cx,
                                            );
                                            *layout_slot.borrow_mut() = Some(layout);
                                        },
                                    )
                                    .size_full(),
                                )
                                .into_any_element()
                        }
                        None => {
                            *editor.title_layout.borrow_mut() = None;
                            div()
                                .w(column_width)
                                .text_size(h1)
                                .line_height(h1 * line_height)
                                .font_weight(FontWeight(weight))
                                .text_color(palette.text)
                                .child(title)
                                .into_any_element()
                        }
                    };
                    let measured = element.layout_as_root(
                        size(
                            AvailableSpace::Definite(column_width),
                            AvailableSpace::MinContent,
                        ),
                        window,
                        cx,
                    );
                    let title_h = measured.height.max(h1 * line_height);
                    editor.inline_title_height = title_h;
                    header_h = px(crate::reading::view::HEADER_TOP) + title_h + h1 * 0.5;
                    lead = header_h;
                    element.prepaint_at(origin, window, cx);
                    editor
                        .title_hit
                        .set(Some(Bounds::new(origin, size(column_width, title_h))));
                    header = Some(element);
                }
                y += header_h;
            }
            let hidden = editor.hidden.clone();
            let foldables = editor.foldables.clone();
            let hover_line = editor.hover_line;
            while line < count && y < bounds.bottom_left().y {
                if let Some(end) = fold::hidden_end(&hidden, line) {
                    // Inside a fold: these lines are not on screen at all.
                    line = end + 1;
                    continue;
                }
                if let Some((wlines, widget)) = editor.folded_widget(line) {
                    let wlines = wlines.clone();
                    if line != wlines.start || editor.widget_is_hidden(widget) {
                        // Scrolled into a folded widget: its lines take no
                        // room. A hidden properties block takes none at all.
                        line = wlines.end;
                        continue;
                    }
                    // An embed keeps its clicks so its links work, and a
                    // table keeps them because its cells take their own:
                    // neither ever unfolds to its source.
                    let embed = matches!(widget.block, RBlock::Paragraph(_) | RBlock::Table { .. });
                    // An embed alone in a list item or a quote starts after
                    // the line's marker, which is painted beside it the way
                    // the line would show it: `- ` as its bullet, `- [ ] `
                    // as its box, `> ` as nothing (its bar is a decoration).
                    let first_spans = highlights
                        .get(wlines.start)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    let prefix = nested_prefix(
                        editor.buf.line_text(wlines.start),
                        // Saturating: a widget list one parse behind the
                        // buffer can hold a span from before an edit.
                        widget
                            .span
                            .start
                            .saturating_sub(editor.buf.line_starts()[wlines.start]),
                        first_spans,
                    )
                    .map(|display| {
                        shape_display(
                            window,
                            &text_style,
                            font_size,
                            lh,
                            None,
                            display,
                            first_spans,
                            &[],
                            &palette,
                            false,
                            false,
                        )
                    });
                    let indent = prefix
                        .as_ref()
                        .map(|p| p.line.unwrapped_layout.width)
                        .unwrap_or_default();
                    // The properties block keeps the whole column, gutter
                    // or not, and has no number; every other widget sits
                    // with the text and shows its first line's.
                    let properties = matches!(widget.block, RBlock::Properties(_));
                    let (content_x, content_width) = if properties {
                        (column_x, column_width)
                    } else {
                        (content_x, content_width)
                    };
                    let width = (content_width - indent).max(px(0.));
                    let mut element = if is_mermaid_block(&widget.block) {
                        // Obsidian's `embed-action edit-block-button` over
                        // a Mermaid diagram: `lucide-code-2` (the current
                        // `code-xml`), 28 by 24, 8 px down and 4 px in from
                        // the embed's top-right, tooltip "Edit this block".
                        let first = wlines.start;
                        let entity = entity.clone();
                        div()
                            .w(width)
                            .relative()
                            .child(renderer.block(&widget.block, false))
                            .child(
                                div()
                                    .id(("edit-block", first))
                                    .absolute()
                                    .top(px(8.))
                                    .right(px(4.))
                                    .w(px(28.))
                                    .h(px(24.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    // On the note's own ground: the embed's
                                    // toolbar runs to the same right edge, so
                                    // the button sits over its *New* button.
                                    .bg(theme.tokens.background_primary)
                                    .hover(|s| s.bg(theme.tokens.background_modifier_hover))
                                    // Over the toolbar's New: a press on the
                                    // button must not reach the button under it.
                                    .occlude()
                                    .tooltip(crate::ui::tooltip("Edit this block"))
                                    .child(crate::assets::icon(
                                        "code-xml",
                                        16.,
                                        theme.tokens.text_muted,
                                    ))
                                    .on_click(move |_, _, cx| {
                                        entity.update(cx, |e, cx| e.edit_block(first, cx));
                                    }),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .w(width)
                            .child(renderer.block(&widget.block, false))
                            .into_any_element()
                    };
                    let measured = element.layout_as_root(
                        size(AvailableSpace::Definite(width), AvailableSpace::MinContent),
                        window,
                        cx,
                    );
                    let height = measured.height.max(lh);
                    let trail = if wlines.end >= count {
                        editor.trail_of(count - 1)
                    } else {
                        px(0.)
                    };
                    if line == scroll_line && scroll_px - lead >= height + trail {
                        scroll_px = lead;
                        y = bounds.origin.y;
                    }
                    element.prepaint_at(point(content_x + indent, y), window, cx);
                    if let (Some(g), false) = (columns.gutter, properties) {
                        numbers.push(gutter::number(
                            window,
                            &palette.ui_font,
                            palette.faint,
                            g,
                            wlines.start,
                            y,
                            lh,
                        ));
                    }
                    // The marker sits at the widget's foot, on the line the
                    // picture stands on, as Obsidian's bullet does; a quote's
                    // bars run the widget's whole height.
                    let prefix = prefix.map(|shaped| {
                        let depth = shaped.display.decor.quote_depth;
                        for level in 0..depth {
                            let x = content_x - px(10.) * (depth - level) as f32;
                            let mut bar = palette.muted;
                            bar.a = 0.6;
                            decor_quads
                                .push(fill(Bounds::new(point(x, y), size(px(2.), height)), bar));
                        }
                        (point(content_x, y + height - lh), shaped)
                    });
                    widgets.push(WidgetPaint {
                        lines: wlines.clone(),
                        visible: VisibleLine {
                            line,
                            top: y - bounds.origin.y,
                            rows: 1,
                            row_height: height,
                        },
                        bounds: Bounds::new(point(content_x + indent, y), size(width, height)),
                        embed,
                        element,
                        prefix,
                    });
                    y += height;
                    line = wlines.end;
                    continue;
                }
                let spans = highlights.get(line).map(Vec::as_slice).unwrap_or(&[]);
                let code = code_runs.get(line).map(Vec::as_slice).unwrap_or(&[]);
                let shaped = shape_display(
                    window,
                    &text_style,
                    font_size,
                    lh,
                    wrap_width,
                    editor.display_for(line),
                    spans,
                    code,
                    &palette,
                    editor.line_is_rtl(line),
                    live,
                );
                let rows = shaped.rows();
                let rh = shaped.row_height;
                let height = shaped.height();
                if line == scroll_line && scroll_px - lead >= height + editor.trail_of(line) {
                    scroll_px = lead + (height - rh).max(px(0.));
                    y = bounds.origin.y - scroll_px + lead;
                }
                if live {
                    let d = shaped.display.decor;
                    if d.code_block || d.frontmatter {
                        decor_quads.push(fill(
                            Bounds::new(
                                point(content_x - px(8.), y),
                                size(content_width + px(16.), height),
                            ),
                            palette.code_bg,
                        ));
                    }
                    for level in 0..d.quote_depth {
                        // The bars stand at the line's start edge.
                        let inset = px(10.) * (d.quote_depth - level) as f32;
                        let x = if shaped.is_rtl() {
                            content_x + content_width + inset - px(2.)
                        } else {
                            content_x - inset
                        };
                        let mut bar = palette.muted;
                        bar.a = 0.6;
                        decor_quads.push(fill(Bounds::new(point(x, y), size(px(2.), height)), bar));
                    }
                    if d.rule {
                        decor_quads.push(fill(
                            Bounds::new(point(content_x, y + rh / 2.), size(content_width, px(1.))),
                            palette.border,
                        ));
                    }
                    if let Ok(ix) = flairs.binary_search_by_key(&line, |f| f.line) {
                        let flair = &flairs[ix];
                        let label = flair.label.clone();
                        let payload = flair.copy.clone();
                        let entity = entity.clone();
                        let mut element = div()
                            .id(("code-flair", line))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(4.))
                            .font_family(theme.ui_font.clone())
                            .text_size(px(theme.base_font_size * 0.8))
                            .text_color(palette.muted)
                            .cursor(CursorStyle::Arrow)
                            .hover(|s| s.bg(theme.tokens.background_secondary))
                            // The editor's own window listener runs ahead
                            // of this element and would put the caret on
                            // the fence line; Obsidian's flair leaves the
                            // caret where it was, so the mouse stops here.
                            .block_mouse_except_scroll()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                // An empty fence copies nothing at all, the
                                // same rule the reading view's button
                                // follows -- and with nothing copied there
                                // is nothing to announce.
                                if payload.is_empty() {
                                    return;
                                }
                                cx.write_to_clipboard(ClipboardItem::new_string(payload.clone()));
                                entity.update(cx, |_, cx| {
                                    cx.emit(EditorEvent::Reported(
                                        "Copied to your clipboard".into(),
                                    ))
                                });
                            })
                            .child(label)
                            .into_any_element();
                        let measured = element.layout_as_root(
                            size(AvailableSpace::MinContent, AvailableSpace::MinContent),
                            window,
                            cx,
                        );
                        // Obsidian's rule is `right: 6px; top: 6px` against
                        // a line box with padding of its own, which comes
                        // out very nearly centred on the fence line: its
                        // flair is 26 px tall on a 29 px line. Centring it
                        // here is that picture without the padding.
                        element.prepaint_at(
                            point(
                                content_x + content_width - measured.width - px(6.),
                                y + (rh - measured.height).max(px(0.)) / 2.,
                            ),
                            window,
                            cx,
                        );
                        flair_elements.push(element);
                    }
                }
                if let Some(g) = columns.gutter {
                    numbers.push(gutter::number(
                        window,
                        &palette.ui_font,
                        palette.faint,
                        g,
                        line,
                        y,
                        rh,
                    ));
                }
                if chrome.indent_guides {
                    guide_quads.extend(line_guides(
                        &shaped,
                        editor.buf.line_text(line),
                        line,
                        editor.tab_size,
                        live,
                        active_guide.as_ref(),
                        content_x,
                        y,
                        font_size,
                        &palette,
                    ));
                }
                // The fold indicator: Obsidian's `cm-fold-indicator`, a
                // hover-revealed chevron at `left: -15px` on a heading line
                // and `-10px` on a list line, shown whenever the line is
                // folded. Mouse-down rather than click, blocking the mouse,
                // for the reason the callout chevron gives.
                if let Some(f) = foldables.iter().find(|f| f.line == line) {
                    let folded = editor.folds.is_folded(line);
                    if folded || hover_line == Some(line) {
                        let entity = entity.clone();
                        let offset = match f.kind {
                            fold::FoldKind::Heading(_) => px(15.),
                            fold::FoldKind::List => px(10.),
                        };
                        let glyph = if folded {
                            "chevron-right"
                        } else {
                            "chevron-down"
                        };
                        let mut element = div()
                            .id(("fold-indicator", line))
                            .size(px(16.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .block_mouse_except_scroll()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                entity.update(cx, |e, cx| e.toggle_fold_at(line, cx));
                            })
                            .child(crate::assets::icon(glyph, 14., palette.muted))
                            .into_any_element();
                        element.layout_as_root(
                            size(AvailableSpace::MinContent, AvailableSpace::MinContent),
                            window,
                            cx,
                        );
                        // At the line's start edge: the right one on a
                        // right-to-left line (`inset-inline-start`).
                        let centre = if shaped.is_rtl() {
                            content_x + content_width + offset
                        } else {
                            content_x - offset
                        };
                        element.prepaint_at(
                            point(centre - px(8.), y + (rh - px(16.)).max(px(0.)) / 2.),
                            window,
                            cx,
                        );
                        flair_elements.push(element);
                    }
                }
                let range = editor.buf.line_range(line);
                if !matches.is_empty() {
                    // Matches touching this line, by binary search on their starts.
                    let first = matches.partition_point(|m| m.end < range.start);
                    for (ix, m) in matches.iter().enumerate().skip(first) {
                        if m.start > range.end {
                            break;
                        }
                        let s = shaped
                            .display
                            .to_display(m.start.max(range.start) - range.start);
                        let e = shaped
                            .display
                            .to_display(m.end.min(range.end) - range.start);
                        let color = if current_match == Some(ix) {
                            palette.find_current
                        } else {
                            palette.find_match
                        };
                        for (r, x0, x1) in shaped.range_boxes(s, e, content_width) {
                            if x1 > x0 {
                                match_quads.push(fill(
                                    Bounds::new(
                                        point(content_x + x0, y + rh * r as f32),
                                        size(x1 - x0, rh),
                                    ),
                                    color,
                                ));
                            }
                        }
                    }
                }
                for sel in &cursors.sels {
                    let selection = sel.range();
                    if selection.start != selection.end
                        && selection.start <= range.end
                        && selection.end > range.start
                    {
                        let s = shaped
                            .display
                            .to_display(selection.start.max(range.start) - range.start);
                        let e = shaped
                            .display
                            .to_display(selection.end.min(range.end) - range.start);
                        let boxes = shaped.range_boxes(s, e, content_width);
                        let last = boxes.last().map(|b| b.0);
                        for (r, mut x0, mut x1) in boxes {
                            // A selection running on past the line shows
                            // the newline it takes, at the line's end edge.
                            if Some(r) == last && selection.end > range.end {
                                if shaped.is_rtl() {
                                    x0 -= font_size * 0.4;
                                } else {
                                    x1 += font_size * 0.4;
                                }
                            }
                            if x1 > x0 {
                                selection_quads.push(fill(
                                    Bounds::new(
                                        point(content_x + x0, y + rh * r as f32),
                                        size(x1 - x0, rh),
                                    ),
                                    palette.selection,
                                ));
                            }
                        }
                    }
                    let caret = match block {
                        Some(at) if sel.head == head => at,
                        _ => sel.head,
                    };
                    if caret >= range.start && caret <= range.end {
                        let (row, x) = shaped.row_and_x(caret - range.start);
                        let (x, width, color) = match block {
                            Some(_) => {
                                let next = editor.buf.next_grapheme_boundary(caret).min(range.end);
                                let (next_row, next_x) = shaped.row_and_x(next - range.start);
                                // A right-to-left character runs from the
                                // next caret leftwards.
                                let (x, width) = if next_row == row && next_x > x {
                                    (x, next_x - x)
                                } else if next_row == row && next_x < x {
                                    (next_x, x - next_x)
                                } else {
                                    (x, font_size * 0.5)
                                };
                                (x, width, palette.text.opacity(0.45))
                            }
                            // The bar stands inside the line on the side it
                            // starts from.
                            None if shaped.is_rtl() => (x - px(2.), px(2.), palette.text),
                            None => (x, px(2.), palette.text),
                        };
                        cursor_quads.push(fill(
                            Bounds::new(point(content_x + x, y + rh * row as f32), size(width, rh)),
                            color,
                        ));
                        if sel.head == head {
                            cursor_top = y;
                        }
                    }
                }
                lines.push((
                    VisibleLine {
                        line,
                        top: y - bounds.origin.y,
                        rows,
                        row_height: rh,
                    },
                    shaped,
                ));
                y += height;
                line += 1;
            }
            for w in &widgets {
                let height = w.bounds.size.height;
                let previous = editor.widget_heights.insert(w.lines.start, height);
                // Whatever the reveal that got us here was computed from
                // has to be what the measurement is checked against, or the
                // first jump over a widget never gets its correction: a
                // widget nothing had measured yet was estimated by
                // `height_of` at one line each, and a table or a code fence
                // is nothing like that tall. A widget that grew later -- an
                // image that has just loaded -- is the same case with a real
                // previous height.
                let estimate = previous.unwrap_or(editor.layout.line_height * w.lines.len() as f32);
                if estimate != height {
                    editor.pending_reveal = true;
                }
            }
            let cursor_line_ix = editor.cursor().line;
            let cursor_line = lines
                .iter()
                .any(|(v, _)| v.line == cursor_line_ix)
                .then(|| {
                    // The input handler needs the cursor line's layout between
                    // frames; shaping it again hits GPUI's per-frame layout cache.
                    Arc::new(shape_display(
                        window,
                        &text_style,
                        font_size,
                        lh,
                        wrap_width,
                        editor.display_for(cursor_line_ix),
                        highlights
                            .get(cursor_line_ix)
                            .map(Vec::as_slice)
                            .unwrap_or(&[]),
                        code_runs
                            .get(cursor_line_ix)
                            .map(Vec::as_slice)
                            .unwrap_or(&[]),
                        &palette,
                        editor.line_is_rtl(cursor_line_ix),
                        live,
                    ))
                });
            // The caret is in the inline title while that is open, and a
            // document caret drawn as well would be a second one.
            if !focused || editor.title_edit.is_some() {
                cursor_quads.clear();
            }
            // The footer under the last line: laid out whenever the end of
            // the note was reached, on screen or just under it, so its
            // height is known to the scroll maths before it is scrolled to.
            let mut footer = None;
            editor.footer_hit.set(None);
            if line >= count {
                if let Some(build) = editor.footer.clone() {
                    match build(f32::from(column_width), window, cx) {
                        Some(mut element) => {
                            let measured = element.layout_as_root(
                                size(
                                    AvailableSpace::Definite(column_width),
                                    AvailableSpace::MinContent,
                                ),
                                window,
                                cx,
                            );
                            if measured.height < editor.footer_height {
                                editor.footer_shrank = true;
                            }
                            editor.footer_height = measured.height;
                            element.prepaint_at(point(column_x, y), window, cx);
                            editor
                                .footer_hit
                                .set(Some(Bounds::new(point(column_x, y), measured)));
                            y += measured.height;
                            footer = Some(element);
                        }
                        None => {
                            if editor.footer_height > px(0.) {
                                editor.footer_shrank = true;
                            }
                            editor.footer_height = px(0.);
                        }
                    }
                }
            }
            let fits = scroll_line == 0
                && scroll_px == px(0.)
                && line >= count
                && y <= bounds.bottom_left().y;
            let track = Bounds::new(
                point(
                    bounds.bottom_right().x - px(SCROLLBAR_WIDTH),
                    bounds.origin.y,
                ),
                size(px(SCROLLBAR_WIDTH), bounds.size.height),
            );
            // The part of the first line scrolled off the top moves the
            // thumb between lines, so it does not step. Line 0's extent
            // includes the header.
            let first = lines
                .first()
                .filter(|(v, _)| v.line == scroll_line)
                .map(|(v, _)| v.row_height * v.rows as f32 + lead)
                .or_else(|| {
                    widgets
                        .first()
                        .filter(|w| w.visible.line == scroll_line)
                        .map(|w| w.bounds.size.height + lead)
                })
                .filter(|height| *height > px(0.))
                .map_or(scroll_line as f32, |height| {
                    scroll_line as f32 + (scroll_px / height).clamp(0., 1.)
                });
            let last_top = editor.last_top_line(window);
            let scrollbar = Scrollbar::layout(track, count, first, last_top, fits);
            Prepaint {
                lines,
                hitbox,
                widgets,
                flairs: flair_elements,
                header,
                footer,
                decor: decor_quads,
                matches: match_quads,
                numbers,
                guides: guide_quads,
                line_height: lh,
                font_size,
                text_style,
                wrap_width,
                content_x,
                selection: selection_quads,
                cursors: cursor_quads,
                cursor_line,
                cursor_top,
                scroll_px,
                scrollbar,
                thumb_dragging,
                prepaint_ms: started.elapsed().as_secs_f64() * 1000.0,
            }
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.editor.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.editor.clone()),
            cx,
        );
        let line_height = prepaint.line_height;
        let content_x = prepaint.content_x;
        let font_size = prepaint.font_size;
        let palette = self.editor.read(cx).palette.clone();
        let text_color = palette.text;
        let text_font = window.text_style().font();
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            for quad in prepaint.decor.drain(..) {
                window.paint_quad(quad);
            }
            if let Some(header) = prepaint.header.as_mut() {
                header.paint(window, cx);
            }
            gutter::paint_numbers(&prepaint.numbers, window, cx);
            // Run backgrounds (code, highlights) are a pass of their own,
            // under the guides.
            for (visible, shaped) in prepaint.lines.iter() {
                let origin = point(content_x, bounds.origin.y + visible.top);
                if let Some(rtl) = &shaped.rtl {
                    for (r, row) in rtl.rows.iter().enumerate() {
                        let at = rtl_row_origin(origin, rtl, r, visible.row_height);
                        let _ = row.line.paint_background(
                            at,
                            visible.row_height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                    continue;
                }
                if let Some(ltr) = &shaped.ltr {
                    for (r, row) in ltr.rows.iter().enumerate() {
                        let at = point(
                            origin.x + ltr.offset(r),
                            origin.y + visible.row_height * r as f32,
                        );
                        let _ = row.line.paint_background(
                            at,
                            visible.row_height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                    continue;
                }
                let _ = shaped.line.paint_background(
                    origin,
                    visible.row_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            // Selection and the find query's matches sit over those
            // backgrounds: an inline code span's is opaque, so painting
            // them earlier would hide both.
            for quad in prepaint.selection.drain(..) {
                window.paint_quad(quad);
            }
            for quad in prepaint.matches.drain(..) {
                window.paint_quad(quad);
            }
            for quad in prepaint.guides.drain(..) {
                window.paint_quad(quad);
            }
            for (visible, shaped) in prepaint.lines.iter() {
                let origin = point(content_x, bounds.origin.y + visible.top);
                match (&shaped.rtl, &shaped.ltr) {
                    (Some(rtl), _) => {
                        for (r, row) in rtl.rows.iter().enumerate() {
                            let at = rtl_row_origin(origin, rtl, r, visible.row_height);
                            let _ = row.line.paint(
                                at,
                                visible.row_height,
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );
                        }
                    }
                    (None, Some(ltr)) => {
                        for (r, row) in ltr.rows.iter().enumerate() {
                            let at = point(
                                origin.x + ltr.offset(r),
                                origin.y + visible.row_height * r as f32,
                            );
                            let _ = row.line.paint(
                                at,
                                visible.row_height,
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );
                        }
                    }
                    (None, None) => {
                        let _ = shaped.line.paint(
                            origin,
                            visible.row_height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                }
                // Inline formulas over their placeholders, on the text
                // baseline and centred in the placeholder's slack, in the
                // text colour: rendered math is not markup.
                for m in &shaped.display.math {
                    let Ok(formula) = tft_math::typeset(&m.tex, m.block) else {
                        continue;
                    };
                    let em = font_size * shaped.display.scale;
                    let rh = visible.row_height;
                    let layout = &shaped.line.unwrapped_layout;
                    let start = shaped.display_point(m.display.start);
                    let width = crate::math::width_px(&formula, em);
                    let end = shaped.display_point(m.display.end);
                    // On a right-to-left line the placeholder's start is
                    // its right edge.
                    let (start, end_x) = if end.y != start.y {
                        (start, start.x + width)
                    } else if end.x < start.x {
                        (end, start.x)
                    } else {
                        (start, end.x)
                    };
                    let slack = (end_x - start.x - width).max(px(0.));
                    let baseline = point(
                        origin.x + start.x + slack / 2.,
                        origin.y
                            + start.y
                            + (rh - layout.ascent - layout.descent) / 2.
                            + layout.ascent,
                    );
                    crate::math::paint(&formula, baseline, em, text_color, window, cx);
                }
                // Scripted runs of inline HTML over their placeholders, at
                // their own size, raised or lowered from the text baseline.
                for html in &shaped.display.html {
                    for sc in &html.scripts {
                        let at = html.display.start + sc.display.start;
                        let start = shaped.display_point(at);
                        let end = shaped.display_point(html.display.start + sc.display.end);
                        // On a right-to-left line the placeholder's start is
                        // its right edge.
                        let (start, slot) = if end.y != start.y {
                            (start, px(0.))
                        } else if end.x < start.x {
                            (end, start.x - end.x)
                        } else {
                            (start, end.x - start.x)
                        };
                        let em = font_size * shaped.display.scale;
                        let (own, rise) = sc.script.at(f32::from(em));
                        let layout = &shaped.line.unwrapped_layout;
                        let rh = visible.row_height;
                        let baseline = origin.y
                            + start.y
                            + (rh - layout.ascent - layout.descent) / 2.
                            + layout.ascent
                            - px(rise);
                        let mut run = TextRun {
                            len: sc.text.len(),
                            font: text_font.clone(),
                            color: text_color,
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        if shaped.display.scale > 1.0 {
                            run.font.weight = FontWeight::BOLD;
                        }
                        style_html_run(&mut run, sc.style, &palette);
                        crate::math::paint_script_run(
                            &SharedString::from(sc.text.clone()),
                            run,
                            px(own),
                            point(origin.x + start.x, baseline),
                            slot,
                            window,
                            cx,
                        );
                    }
                }
                paint_task_boxes(
                    shaped,
                    origin,
                    font_size * shaped.display.scale,
                    &palette,
                    window,
                );
            }
            for w in prepaint.widgets.iter_mut() {
                if let Some((origin, shaped)) = &w.prefix {
                    let _ =
                        shaped
                            .line
                            .paint(*origin, line_height, TextAlign::Left, None, window, cx);
                    paint_task_boxes(shaped, *origin, font_size, &palette, window);
                }
                w.element.paint(window, cx);
            }
            if let Some(footer) = prepaint.footer.as_mut() {
                footer.paint(window, cx);
            }
            // Over the lines: a flair sits on its fence line's text.
            for flair in prepaint.flairs.iter_mut() {
                flair.paint(window, cx);
            }
            for cursor in prepaint.cursors.drain(..) {
                window.paint_quad(cursor);
            }
            if let Some(bar) = prepaint.scrollbar {
                let mut color = self.editor.read(cx).palette.muted;
                color.a = if prepaint.thumb_dragging { 0.6 } else { 0.35 };
                window.paint_quad(fill(bar.thumb, color).corner_radii(px(3.)));
            }
        });

        let editor = self.editor.clone();
        let hitbox = prepaint.hitbox.clone();
        let footer_hit = self.editor.read(cx).footer_hit.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                return;
            }
            // The footer's rows take their own presses, right clicks too.
            if footer_hit
                .get()
                .is_some_and(|b| b.contains(&event.position))
            {
                return;
            }
            match event.button {
                MouseButton::Left => {
                    editor.update(cx, |editor, cx| editor.mouse_down(event, window, cx));
                }
                MouseButton::Right => {
                    // The right click is the editor's: a rendered block's
                    // `InteractiveText` takes a mouse down of any button
                    // and would follow its link on the mouse up, which is
                    // not what a right click does anywhere.
                    cx.stop_propagation();
                    editor.update(cx, |editor, cx| editor.right_mouse_down(event, window, cx));
                }
                _ => {}
            }
        });
        let editor = self.editor.clone();
        let hover_box = prepaint.hitbox.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            if event.pressed_button == Some(MouseButton::Left) {
                editor.update(cx, |editor, cx| {
                    editor.mouse_drag(event.position, window, cx)
                });
            } else if event.pressed_button.is_none() {
                let over = hover_box.is_hovered(window);
                editor.update(cx, |editor, cx| {
                    editor.hover_at(event.position, over, event.modifiers, window, cx)
                });
            }
        });
        let editor = self.editor.clone();
        let entity_for_drop = self.editor.clone();
        let drop_box = prepaint.hitbox.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            // Files let go over the text. gpui's own `on_drop` asks whether
            // the element is hovered, which it never is after a keystroke
            // (a platform drop does not count as pointer input), so the
            // drop is caught here by the bounds instead.
            if phase == DispatchPhase::Bubble
                && cx.has_active_drag()
                && drop_box.bounds.contains(&event.position)
            {
                let dropped = editor.update(cx, |editor, _| editor.drop_hover.take());
                if let Some(paths) = dropped {
                    cx.stop_active_drag(window);
                    editor.update(cx, |editor, cx| {
                        editor.drop_paths(paths, event.position, window, cx)
                    });
                    cx.stop_propagation();
                    return;
                }
            }
            if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                editor.update(cx, |editor, cx| {
                    editor.dragging = false;
                    if editor.thumb_drag.take().is_some() {
                        cx.notify();
                    }
                    // A handle let go anywhere ends its drag, and the line moves
                    // to the gap the bar was last on: the release need not be
                    // over the table.
                    if let Some(drag) = editor.table_drag.take() {
                        cx.notify();
                        if let Some((index, after)) = drag.target {
                            let entity = entity_for_drop.clone();
                            window.defer(cx, move |window, cx| {
                                entity.update(cx, |editor, cx| {
                                    editor.move_table_line(
                                        drag.table,
                                        drag.axis,
                                        drag.from,
                                        index + usize::from(after),
                                        window,
                                        cx,
                                    )
                                });
                            });
                        }
                    }
                });
            }
        });
        let editor = self.editor.clone();
        let hitbox = prepaint.hitbox.clone();
        window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
            // `should_handle_scroll` rather than `is_hovered`: a wheel event
            // is not an interaction with what is directly under the pointer.
            if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
                let delta = event.delta.pixel_delta(line_height).y;
                editor.update(cx, |editor, cx| editor.scroll_by(-delta, window, cx));
            }
        });

        let mut visible: Vec<VisibleLine> = prepaint
            .lines
            .iter()
            .map(|(v, _)| *v)
            .chain(prepaint.widgets.iter().map(|w| w.visible))
            .collect();
        visible.sort_by_key(|v| v.line);
        let layout = Layout {
            bounds,
            widgets: prepaint
                .widgets
                .iter()
                .map(|w| WidgetBox {
                    lines: w.lines.clone(),
                    bounds: w.bounds,
                    embed: w.embed,
                })
                .collect(),
            line_height,
            font_size: prepaint.font_size,
            text_style: Some(prepaint.text_style.clone()),
            wrap_width: prepaint.wrap_width,
            content_x,
            visible,
            cursor_line: prepaint.cursor_line.take(),
            cursor_top: prepaint.cursor_top,
            scrollbar: prepaint.scrollbar,
            prepaint_ms: prepaint.prepaint_ms,
        };
        let scroll_px = prepaint.scroll_px;
        self.editor.update(cx, |editor, cx| {
            editor.frame_samples.add(layout.prepaint_ms);
            editor.layout = layout;
            editor.scroll_px = scroll_px;
            if editor.pending_reveal {
                editor.pending_reveal = false;
                editor.reveal_cursor(window);
                // A notify during paint is dropped; ask for the next frame.
                let id = cx.entity_id();
                window.on_next_frame(move |_, cx| cx.notify(id));
            }
            // A footer that shrank or went away can leave the view scrolled
            // past the note's new end: it is pulled back, as a scroll is.
            if std::mem::take(&mut editor.footer_shrank) {
                editor.clamp_scroll_end(window);
                let id = cx.entity_id();
                window.on_next_frame(move |_, cx| cx.notify(id));
            }
        });
    }
}

impl crate::document_state::DocumentState for Editor {
    fn path(&self, _cx: &App) -> Option<String> {
        (!self.name.is_empty()).then(|| self.name.to_string())
    }

    fn is_dirty(&self, _cx: &App) -> bool {
        Editor::is_dirty(self)
    }

    fn text_to_write(&self, _cx: &App) -> String {
        self.file_contents()
    }

    fn unchanged(&self, _cx: &App, on_disk: &str) -> bool {
        self.disk_unchanged(on_disk)
    }

    fn mark_saved(&mut self, _cx: &mut App, on_disk: &str) {
        Editor::mark_saved(self, on_disk);
    }
}

/// Where `editor:context-menu` puts the menu's top-left corner for a caret
/// at `left` on a line box from `top` to `bottom`. Obsidian 1.15.0 opened
/// it 1 to 2 px right of and below the caret's left and its line's middle
/// (not under the line), which over the five readings of the 2026-11-09
/// observation is that point a pixel on, rounded up.
fn caret_menu_point(left: f32, top: f32, bottom: f32) -> (f32, f32) {
    let middle = (top + bottom) / 2.;
    ((left + 1.).ceil(), (middle + 1.).ceil())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The probe's five carets (`coordsAtPos` left, top and bottom) and the
    /// menu corner each gave, Live Preview and Source view alike.
    #[test]
    fn the_caret_menu_opens_a_pixel_past_the_caret_at_its_lines_middle() {
        for (left, top, bottom, corner) in [
            (638.94, 229.5, 251.5, (640., 242.)),
            (685.83, 229.5, 251.5, (687., 242.)),
            (806.75, 229.5, 251.5, (808., 242.)),
            (752.84, 277.5, 299.5, (754., 290.)),
            (638.94, 213.5, 235.5, (640., 226.)),
        ] {
            assert_eq!(caret_menu_point(left, top, bottom), corner, "{left}");
        }
    }

    #[test]
    fn a_done_task_leaves_the_gap_after_its_box_unstruck() {
        let d = display("- [x] done");
        let runs = runs_for_display(&d, &[], &[], &TextStyle::default(), &Palette::default());
        let gap = d.tasks[0].display.end;
        let mut at = 0;
        let mut struck = Vec::new();
        for run in &runs {
            struck.push((at..at + run.len, run.strikethrough.is_some()));
            at += run.len;
        }
        assert_eq!(at, d.text.len(), "the runs cover the text");
        for (range, strike) in struck {
            if range.start > gap {
                assert!(strike, "the words are struck: {range:?}");
            } else if range.start >= gap {
                assert!(!strike, "the space after the box is not: {range:?}");
            }
        }
    }

    /// The display line for the first line of `src`, nothing touched.
    fn display(src: &str) -> DisplayLine {
        let doc = tft_markdown::parse(src);
        let lines = highlight_lines(&doc);
        preview::display_line(src.lines().next().unwrap_or(""), &lines[0], &[])
    }

    /// A highlight range from a parse one edit behind can end inside a
    /// Korean glyph. gpui slices the shaped line at every cumulative run
    /// length, so the runs are clipped to char boundaries before shaping.
    #[test]
    fn a_run_inside_a_multibyte_glyph_is_clipped() {
        let text = "2025_07_17_정점";
        let style = TextStyle::default();
        let runs = vec![
            TextRun {
                len: 13,
                ..style.to_run(0)
            },
            TextRun {
                len: text.len() - 13,
                ..style.to_run(0)
            },
        ];
        let clipped = clip_runs(text, runs, style.to_run(0));
        let mut at = 0;
        for run in &clipped {
            at += run.len;
            assert!(
                text.is_char_boundary(at),
                "a run ended inside a glyph at {at}"
            );
        }
        assert_eq!(at, text.len());
    }

    /// The marker a nested image widget paints beside itself is the line's
    /// own Live Preview display of the bytes before the embed: a bullet, a
    /// number, a task's box, nothing for a quote but its bar.
    #[test]
    fn a_nested_embed_paints_its_lines_marker() {
        let shown = |src: &str| {
            let doc = tft_markdown::parse(src);
            let lines = highlight_lines(&doc);
            let line = src.lines().next().unwrap_or("");
            let at = line.find('!').expect("an embed");
            nested_prefix(line, at, &lines[0]).map(|d| (d.text, d.decor.quote_depth))
        };
        assert_eq!(shown("- ![[pic.png]]\n"), Some(("• ".to_string(), 0)));
        assert_eq!(shown("1. ![[pic.png]]\n"), Some(("1. ".to_string(), 0)));
        assert_eq!(
            shown("- [ ] ![[pic.png]]\n"),
            Some((format!("{} ", preview::TASK_BOX), 0))
        );
        assert_eq!(shown("> > ![[pic.png]]\n"), Some((String::new(), 2)));
        assert_eq!(
            shown("![[pic.png]]\n"),
            None,
            "a top-level embed has no marker"
        );
    }

    /// Every code run of `src`, as `(line, start, end, paint)`, which is
    /// the frame the painter reads them in.
    fn code_runs(src: &str) -> Vec<(usize, usize, usize, tft_highlight::Paint)> {
        let doc = tft_markdown::parse(src);
        code_highlights(&doc)
            .into_iter()
            .enumerate()
            .flat_map(|(line, runs)| {
                runs.into_iter()
                    .map(move |r| (line, r.start, r.end, r.style.paint))
            })
            .collect()
    }

    /// The editor highlights a fenced block's body, and the runs land on
    /// the document's own lines and columns.
    #[test]
    fn a_fenced_block_is_highlighted_at_its_own_offsets() {
        use tft_highlight::Paint;
        let src = "# Note\n\n```json\n{ \"a\": 1 }\n```\n";
        let runs = code_runs(src);
        // Line 3 is the body. `{` and `}` punctuation, `"a"` the property,
        // `:` the operator, `1` the value.
        assert_eq!(
            runs,
            vec![
                (3, 0, 1, Paint::Punctuation),
                (3, 2, 5, Paint::Property),
                (3, 5, 6, Paint::Operator),
                (3, 7, 8, Paint::Value),
                (3, 9, 10, Paint::Punctuation),
            ]
        );
        // The fence lines themselves carry none.
        assert!(!runs.iter().any(|(line, ..)| *line == 2 || *line == 4));
    }

    /// A fence inside a list has its indentation stripped from the body the
    /// parser hands back, so an offset in that body is not an offset in the
    /// line. The mapping has to put the runs back where the text is.
    #[test]
    fn an_indented_fence_s_runs_are_moved_back_over_its_indent() {
        use tft_highlight::Paint;
        let src = "- item\n\n  ```json\n  { \"a\": 1 }\n  ```\n";
        let runs = code_runs(src);
        assert!(!runs.is_empty(), "the indented fence was not highlighted");
        // The same tokens as above, each two columns further along.
        assert_eq!(
            runs,
            vec![
                (3, 2, 3, Paint::Punctuation),
                (3, 4, 7, Paint::Property),
                (3, 7, 8, Paint::Operator),
                (3, 9, 10, Paint::Value),
                (3, 11, 12, Paint::Punctuation),
            ]
        );
    }

    /// A language with no ported grammar, and a fence with no language at
    /// all, leave the body plain — which is what Obsidian does for a name
    /// Prism has no grammar for.
    #[test]
    fn an_unported_language_leaves_the_body_plain() {
        assert!(code_runs("```\nplain\n```\n").is_empty());
        assert!(code_runs("```tft-made-up\nplain\n```\n").is_empty());
        assert!(code_runs("```c#\nplain\n```\n").is_empty());
        // An indented code block is not a fence and carries no language.
        assert!(code_runs("    plain = 1\n").is_empty());
    }

    /// A multi-line token keeps its colour on every line it covers.
    #[test]
    fn a_token_that_spans_lines_is_cut_at_each_one() {
        use tft_highlight::Paint;
        let src = "```python\ns = \"\"\"one\ntwo\"\"\"\n```\n";
        let runs = code_runs(src);
        let strings: Vec<_> = runs
            .iter()
            .filter(|(.., paint)| *paint == Paint::String)
            .collect();
        assert_eq!(strings.len(), 2, "{runs:?}");
        assert_eq!(strings[0].0, 1, "the first line of the string");
        assert_eq!(strings[1].0, 2, "and the second");
    }

    /// Every flair in `src`, as `(line, label, copied)`.
    fn flairs(src: &str) -> Vec<(usize, String, String)> {
        let doc = tft_markdown::parse(src);
        code_flairs(src, &doc)
            .into_iter()
            .map(|f| (f.line, f.label.to_string(), f.copy))
            .collect()
    }

    #[test]
    fn a_flair_per_fence_with_references_label() {
        // The six display names that were read out of a running Obsidian,
        // an unregistered info string kept verbatim, and a fence with none
        // at all, whose flair is there with an empty label.
        let src = "```js\nconst CASE_LANG = 1;\n```\n\n```tft-made-up\nunregistered info\n```\n\n```\nno info string\n```\n";
        assert_eq!(
            flairs(src),
            vec![
                (0, "JavaScript".into(), "const CASE_LANG = 1;".into()),
                (4, "tft-made-up".into(), "unregistered info".into()),
                (8, String::new(), "no info string".into()),
            ]
        );
        for (info, want) in [
            ("ts", "TypeScript"),
            ("python", "Python"),
            ("rust", "Rust"),
            ("c", "C"),
            ("yaml", "YAML"),
            ("YAML", "YAML"),
        ] {
            assert_eq!(language_display_name(info), want, "{info}");
        }
    }

    #[test]
    fn an_indented_block_has_no_flair_and_a_nested_fence_has_one() {
        // A note of eight blocks whose only indented one was the fifth
        // showed seven flairs, so the fence line is what carries it.
        assert_eq!(flairs("    four space indented\n    second line\n"), vec![]);
        assert_eq!(
            flairs("> ```\n> in a blockquote\n> ```\n"),
            vec![(0, String::new(), "in a blockquote".into())]
        );
        assert_eq!(
            flairs("- item\n\n  ```js\n  in a list\n  ```\n"),
            vec![(2, "JavaScript".into(), "in a list".into())]
        );
        // A CRLF file's block copies as LF, and exactly one trailing
        // newline comes off -- the rule the reading view's button follows.
        assert_eq!(
            flairs("```\r\none\r\ntwo\r\n\r\n```\r\n"),
            vec![(0, String::new(), "one\ntwo\n".into())]
        );
        // An empty fence carries a flair that copies nothing; the click
        // path writes nothing rather than emptying the clipboard.
        assert_eq!(
            flairs("```\n```\n"),
            vec![(0, String::new(), String::new())]
        );
    }

    #[test]
    fn fence_lines_are_the_opening_and_closing_markers_only() {
        fn fences(src: &str) -> Vec<usize> {
            let doc = tft_markdown::parse(src);
            let mut lines: Vec<usize> = fence_lines(src, &doc).into_iter().collect();
            lines.sort();
            lines
        }
        assert_eq!(fences("```python\nprint(1)\n```\n"), vec![0, 2]);
        // A four-backtick fence may carry a three-backtick line as body.
        assert_eq!(fences("````\n```\n````\n"), vec![0, 2]);
        // A nested fence's markers are stripped of their quote markers.
        assert_eq!(fences("> ```\n> body\n> ```\n"), vec![0, 2]);
        assert_eq!(fences("- item\n\n  ```js\n  body\n  ```\n"), vec![2, 4]);
        // An unterminated fence has only its opening line.
        assert_eq!(fences("```\nbody\n"), vec![0]);
        // An indented code block has no fence at all.
        assert!(fences("    plain\n").is_empty());
    }

    #[test]
    fn a_dangling_wikilink_is_marked_unresolved_on_its_line() {
        struct Links;
        impl EmbedSource for Links {
            fn resolve(&self, linktext: &str, _: &str) -> Option<String> {
                let path = tft_markdown::parse_linktext(linktext).path;
                (path == "Here").then(|| "Here.md".to_string())
            }
            fn read(&self, _: &str) -> Option<String> {
                None
            }
            fn absolute(&self, path: &str) -> std::path::PathBuf {
                std::path::PathBuf::from(path)
            }
        }
        let src = "[[Missing]] and [[Here]]\n";
        let doc = tft_markdown::parse(src);
        let lines = highlight_lines(&doc);
        let ranges = unresolved_links_per_line(src, &lines, &Links, "Note.md");
        assert_eq!(ranges[0].len(), 1);
        assert_eq!(&src[ranges[0][0].clone()], "[[Missing]]");
    }

    #[test]
    fn an_unresolved_link_run_is_faded() {
        let src = "[[Missing]]";
        let doc = tft_markdown::parse(src);
        let lines = highlight_lines(&doc);
        let spans = &lines[0];
        let mut display = preview::display_line(src, spans, &[]);
        let full = 0..display.text.len();
        display.unresolved = vec![full];
        let palette = Palette::default();
        let runs = runs_for_display(&display, spans, &[], &TextStyle::default(), &palette);
        let link = runs
            .iter()
            .find(|run| run.underline.is_some())
            .expect("the link run");
        assert!((link.color.a - palette.link.a * 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn a_hidden_fence_shows_nothing_and_maps_the_click_to_its_end() {
        let hidden = DisplayLine::verbatim("```python", 1.0, Default::default()).hidden(9);
        assert_eq!(hidden.text, "");
        assert_eq!(hidden.to_display(0), 0);
        assert_eq!(
            hidden.to_source(0),
            9,
            "a click lands after the marker, which reveals the line"
        );
    }

    #[test]
    fn end_of_display_is_the_end_of_the_source_line() {
        // Trailing markup displays nothing, so `to_source` has no piece to
        // match at the end and walks back into the link text; the click
        // path must land after the `]]` instead.
        let d = display("see [[Welcome]]");
        assert_eq!(d.text, "see Welcome");
        assert_eq!(d.to_source(d.text.len()), 13);
        assert_eq!(source_index(&d, d.text.len()), 15);

        let d = display("ab `cd`");
        assert_eq!(d.text, "ab cd");
        assert_eq!(source_index(&d, d.text.len()), 7);

        let d = display("- [ ] task");
        assert_eq!(d.text, format!("{} task", preview::TASK_BOX));
        assert_eq!(source_index(&d, d.text.len()), 10);
    }

    /// The control socket's `type` writes through the same insertion a
    /// keystroke takes, so a string typed one character at a time must
    /// leave what pressing those keys leaves: `*` over a selection wraps
    /// the word rather than replacing it, and the `]]` the editor itself
    /// closed is stepped over rather than doubled.
    #[test]
    fn a_typed_character_pairs_whether_it_arrives_as_a_key_or_in_a_string() {
        let opts = autopair::Options::default();
        let mut buf = TextBuffer::new();
        buf.load("alpha beta gamma");
        buf.anchor = 0;
        buf.head = 5;
        assert!(Editor::type_char_in(&mut buf, "*", EditKind::Typing, opts));
        assert_eq!(buf.text(), "*alpha* beta gamma");
        assert_eq!((buf.anchor, buf.head), (1, 6));

        let mut buf = TextBuffer::new();
        let mut utf8 = [0u8; 4];
        for ch in "[[Welcome]]".chars() {
            Editor::type_char_in(&mut buf, ch.encode_utf8(&mut utf8), EditKind::Typing, opts);
        }
        assert_eq!(buf.text(), "[[Welcome]]");
        assert_eq!(buf.head, 11);

        // A string that is not one character is not a keystroke: it goes
        // in as it stands, the way a paste does.
        let mut buf = TextBuffer::new();
        assert!(Editor::type_char_in(&mut buf, "((", EditKind::Typing, opts));
        assert_eq!(buf.text(), "((");
    }

    #[test]
    fn inside_the_display_still_maps_through_the_pieces() {
        let d = display("see [[Welcome]]");
        for i in 0..d.text.len() {
            assert_eq!(source_index(&d, i), d.to_source(i), "display byte {i}");
        }
        // The last glyph of the link text is still inside the link's span,
        // which is what makes a click on it follow the link.
        assert!(source_index(&d, 10) < 15);

        let d = display("plain line");
        assert_eq!(source_index(&d, 4), 4);
        assert_eq!(source_index(&d, d.text.len()), 10);
    }

    /// A parked buffer keeps its undo history, which is what makes Cmd+Z work after a
    /// tab switch restored the note.
    #[test]
    fn a_parked_buffer_still_undoes_what_was_typed_before_the_switch() {
        let mut parked = ParkedBuffers::default();
        let mut note = TextBuffer::from_file("one\n");
        note.set_cursor(3, None);
        assert!(note.insert_at_cursors("two"));
        parked.park(SharedString::from("Note.md"), note);

        let mut back = parked
            .take("Note.md", "onetwo\n")
            .expect("the saved note comes back");
        assert!(back.undo(), "the edit before the switch is undoable");
        assert_eq!(back.text(), "one\n");
        assert!(back.redo(), "and redo puts it back");
        assert_eq!(back.text(), "onetwo\n");
    }

    #[test]
    fn a_clean_parked_buffer_yields_to_a_file_that_changed_while_it_was_away() {
        let mut parked = ParkedBuffers::default();
        parked.park(
            SharedString::from("Note.md"),
            TextBuffer::from_file("old\n"),
        );
        assert!(parked.take("Note.md", "new\n").is_none());
    }

    #[test]
    fn a_dirty_parked_buffer_survives_a_file_that_changed_while_it_was_away() {
        let mut parked = ParkedBuffers::default();
        let mut note = TextBuffer::from_file("old\n");
        note.set_cursor(3, None);
        assert!(note.insert_at_cursors(" draft"));
        parked.park(SharedString::from("Note.md"), note);
        let back = parked.take("Note.md", "new\n");
        assert!(
            back.is_some(),
            "edits nothing else has seen must not be dropped"
        );
    }

    #[test]
    fn parking_a_note_twice_keeps_the_newer_buffer() {
        let mut parked = ParkedBuffers::default();
        let mut first = TextBuffer::from_file("first\n");
        first.set_cursor(5, None);
        assert!(first.insert_at_cursors("!"));
        parked.park(SharedString::from("Note.md"), first);
        parked.park(
            SharedString::from("Note.md"),
            TextBuffer::from_file("second\n"),
        );
        let back = parked
            .take("Note.md", "second\n")
            .expect("the newer buffer is the one kept");
        assert_eq!(back.text(), "second\n");
        assert!(!back.can_undo(), "the older copy's history went with it");
    }

    #[test]
    fn the_editor_reserves_the_reading_views_header_above_line_zero() {
        use crate::reading::view::{header_height, HEADER_TOP};
        // The reading view's header row and the editor's lead above line 0
        // come from the same function, so a mode switch leaves the first
        // line where it was: 24 px of padding, and under `showInlineTitle`
        // an h1 line (31.07 px at 16 px) with its 12.944 px margin.
        let base = 16.;
        let with_title = header_height(base, true);
        let without = header_height(base, false);
        assert_eq!(without, HEADER_TOP);
        assert!((with_title - 68.0096).abs() < 0.01, "{with_title}");
        // A scroll position on line 0 is measured from the header's top: the
        // row `r` of the first line starts `header + r * line height` in,
        // and the very top of the note is `scroll_px == 0` whether or not a
        // title is shown, so toggling the setting at the top keeps it there.
        let row_height = base * 1.5;
        let row_top = |header: f32, row: usize| header + row_height * row as f32;
        assert_eq!(row_top(with_title, 0), with_title);
        assert_eq!(row_top(without, 0), HEADER_TOP);
        assert!(row_top(with_title, 1) - row_top(with_title, 0) == row_height);
    }
}
