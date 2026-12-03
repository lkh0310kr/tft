//! Live Preview's view of one line: the source with formatting markers
//! hidden or replaced, except in constructs the cursor or selection
//! touches, which show their source. Pure functions over one line and its
//! highlight spans, so the editor shapes exactly what these return and
//! maps clicks back through the same pieces.

use crate::reading::model::{html_inline_widget, InlineStyle, RichText, Script};
use std::borrow::Cow;
use std::ops::Range;
use tft_markdown::highlight::{HighlightKind, HighlightSpan};

/// One run of the display text: copied from the source, or substituted
/// for a source range (a hidden marker is a substitution of nothing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Copy {
        display: usize,
        source: usize,
        len: usize,
    },
    Sub {
        display: usize,
        source: Range<usize>,
        len: usize,
        /// The construct that was rendered, for styling and clicks.
        kind: HighlightKind,
    },
}

/// Block decorations a line carries in Live Preview, painted by the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Decor {
    /// Quote nesting depth: one bar per level.
    pub quote_depth: u8,
    /// The line is a thematic break: draw a rule instead of text.
    pub rule: bool,
    /// Inside a fenced or indented code block.
    pub code_block: bool,
    /// Inside the frontmatter.
    pub frontmatter: bool,
    /// The line is a checked task: its text is struck through and muted, the
    /// way Obsidian styles `.cm-line.HyperMD-task-line` of a done item (see
    /// [[Specification#A checked task is struck through and muted]]).
    pub task_done: bool,
}

/// An inline formula drawn over its placeholder: `$x$` (or a one-line
/// `$$x$$`, `block`) substituted by a run of no-break spaces the width of
/// the typeset formula, which the editor paints on top of after the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineMath {
    /// The placeholder's bytes in the display text.
    pub display: Range<usize>,
    /// The TeX between the dollars.
    pub tex: String,
    pub block: bool,
}

/// A task's checkbox drawn over its placeholder: `[ ]` or `[x]`
/// substituted by [`TASK_BOX`], on which the editor paints a box from the
/// `--checkbox-*` tokens, the way the reading view draws it. A glyph such
/// as `☑` would come from whatever fallback font has it, and on Windows
/// that is a colour emoji.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskBox {
    /// The placeholder's bytes in the display text.
    pub display: Range<usize>,
    pub checked: bool,
}

/// What a task's `[ ]` is shaped as: two figure spaces, a little over an
/// em in the text font, room for the box and its gap to the text.
pub const TASK_BOX: &str = "\u{2007}\u{2007}";

#[derive(Debug, Clone, PartialEq)]
pub struct DisplayLine {
    pub text: String,
    /// In display order, covering the whole display text.
    pub pieces: Vec<Piece>,
    /// Font size multiplier (headings).
    pub scale: f32,
    pub decor: Decor,
    /// Formulas standing in for runs of the display text.
    pub math: Vec<InlineMath>,
    /// Inline HTML elements drawn in place of their source.
    pub html: Vec<InlineHtml>,
    /// Task checkboxes drawn in place of their source.
    pub tasks: Vec<TaskBox>,
    /// Display ranges of internal links whose target does not exist. The
    /// host resolves them; the editor fades these runs (`--link-unresolved`).
    pub unresolved: Vec<Range<usize>>,
}

/// One inline HTML element, `<b>bold</b>`, drawn as what it renders to
/// while no cursor touches it, the way Obsidian's `span.cm-html-embed`
/// stands in for the element (probe of 2026-11-04).
#[derive(Debug, Clone, PartialEq)]
pub struct InlineHtml {
    /// The rendered text's bytes in the display text.
    pub display: Range<usize>,
    /// Styled runs relative to `display.start`; gaps are plain.
    pub runs: Vec<(Range<usize>, InlineStyle)>,
    /// The runs set at another size (`<sup>`, `<sub>`, `<small>`): each is
    /// shaped as a placeholder in the display text, relative to
    /// `display.start` like `runs`, and painted over it.
    pub scripts: Vec<InlineScript>,
}

/// A run of an inline HTML element drawn at its own size and baseline.
#[derive(Debug, Clone, PartialEq)]
pub struct InlineScript {
    /// The placeholder's bytes, relative to the element's display start.
    pub display: Range<usize>,
    pub text: String,
    pub style: InlineStyle,
    pub script: Script,
}

/// Lays out a scripted run for the display text: its text, its style and
/// its script, to the placeholder shaped in its place, or `None` to draw it
/// at the line's size (nothing can measure one yet).
pub type ScriptPlaceholder<'a> = dyn Fn(&str, InlineStyle, Script) -> Option<String> + 'a;

/// Lays out an inline formula for the display text: given the TeX and
/// whether it is `$$`-delimited, the placeholder text to shape in its
/// place, or `None` to show the source with its dollars hidden (the
/// formula does not parse, or nothing can measure a placeholder yet).
pub type MathPlaceholder<'a> = dyn Fn(&str, bool) -> Option<String> + 'a;

impl DisplayLine {
    /// The `…` a folded line shows after its text, Obsidian's
    /// `cm-foldPlaceholder`: display text only, mapping to the end of the
    /// source line, so a click on it lands after the heading.
    pub fn with_fold_placeholder(mut self, source_len: usize) -> DisplayLine {
        let display = self.text.len();
        self.text.push('\u{2026}');
        self.pieces.push(Piece::Sub {
            display,
            source: source_len..source_len,
            len: '\u{2026}'.len_utf8(),
            kind: HighlightKind::Comment,
        });
        self
    }

    /// The source line unchanged (Source view, or nothing to hide).
    pub fn verbatim(text: &str, scale: f32, decor: Decor) -> DisplayLine {
        DisplayLine {
            text: text.to_string(),
            pieces: vec![Piece::Copy {
                display: 0,
                source: 0,
                len: text.len(),
            }],
            scale,
            decor,
            math: Vec::new(),
            html: Vec::new(),
            tasks: Vec::new(),
            unresolved: Vec::new(),
        }
    }

    /// A Live Preview fence line with its whole source hidden: the flair
    /// carries the language and copy action, and a click on the empty row
    /// maps to the end of the marker so the cursor reveals the source.
    pub fn hidden(mut self, source_len: usize) -> DisplayLine {
        self.text.clear();
        self.pieces = vec![Piece::Sub {
            display: 0,
            source: 0..source_len,
            len: 0,
            kind: HighlightKind::CodeBlock,
        }];
        self.math.clear();
        self.html.clear();
        self.tasks.clear();
        self.unresolved.clear();
        self
    }

    #[cfg(test)]
    pub fn is_verbatim(&self) -> bool {
        matches!(self.pieces.as_slice(), [Piece::Copy { .. }])
    }

    /// Display offset of source byte `s` (the start of a substitution when
    /// `s` falls inside one, its end when `s` is at its end).
    pub fn to_display(&self, s: usize) -> usize {
        for p in &self.pieces {
            match p {
                Piece::Copy {
                    display,
                    source,
                    len,
                } => {
                    if s >= *source && s <= source + len {
                        return display + (s - source);
                    }
                }
                Piece::Sub {
                    display,
                    source,
                    len,
                    ..
                } => {
                    if s >= source.start && s < source.end {
                        return *display;
                    }
                    if s == source.end {
                        return display + len;
                    }
                }
            }
        }
        self.text.len()
    }

    /// Source offset of display byte `d`; a point inside a substitution
    /// maps to its start (its end past the midpoint). At a boundary the
    /// later piece wins, so a click before text lands after a hidden
    /// opening marker.
    pub fn to_source(&self, d: usize) -> usize {
        let mut last_end = 0;
        for p in self.pieces.iter().rev() {
            match p {
                Piece::Copy {
                    display,
                    source,
                    len,
                } => {
                    if d >= *display && d <= display + len {
                        return source + (d - display);
                    }
                    last_end = last_end.max(source + len);
                }
                Piece::Sub {
                    display,
                    source,
                    len,
                    ..
                } => {
                    if d >= *display && d < display + len {
                        return if d - display < len.div_ceil(2) {
                            source.start
                        } else {
                            source.end
                        };
                    }
                    last_end = last_end.max(source.end);
                }
            }
        }
        last_end
    }

    /// The substitution under display byte `d`, if any.
    pub fn sub_at(&self, d: usize) -> Option<(Range<usize>, HighlightKind)> {
        self.pieces.iter().find_map(|p| match p {
            Piece::Sub {
                display,
                source,
                len,
                kind,
            } if d >= *display && d < display + len => Some((source.clone(), *kind)),
            _ => None,
        })
    }
}

/// Obsidian's heading sizes relative to the body (`--h1-size` and so on).
pub fn heading_scale(level: u8) -> f32 {
    crate::theme::heading_style(level).0
}

/// Offset inside an ATX heading's text where its closing `#` sequence
/// begins, whitespace included, when it has one. The parser drops the same
/// run when it takes the heading's text, so Live Preview hides it.
fn atx_closing(text: &str) -> Option<usize> {
    let kept = text.trim_end_matches([' ', '\t']);
    let stripped = kept.trim_end_matches('#');
    if stripped.len() == kept.len() {
        return None;
    }
    if stripped.is_empty() {
        Some(0)
    } else if stripped.ends_with([' ', '\t']) {
        Some(stripped.trim_end_matches([' ', '\t']).len())
    } else {
        None
    }
}

/// Block decorations and font scale of a line, from its spans.
pub fn line_block(spans: &[HighlightSpan]) -> (f32, Decor) {
    let mut scale = 1.0;
    let mut decor = Decor::default();
    for s in spans {
        match s.kind {
            // A setext underline is the heading's markup, so the row it
            // sits on keeps the body size.
            HighlightKind::Heading(h) if !h.underline => {
                scale = heading_scale(h.level);
            }
            HighlightKind::QuoteMarker => decor.quote_depth += 1,
            HighlightKind::ThematicBreak => decor.rule = true,
            HighlightKind::CodeBlock => decor.code_block = true,
            HighlightKind::Frontmatter => decor.frontmatter = true,
            _ => {}
        }
    }
    (scale, decor)
}

/// Whether a selection or cursor at `touch` (line-relative) reveals the
/// construct at `range`: it does when the two meet, ends included.
pub fn touches(touch: &[Range<usize>], range: &Range<usize>) -> bool {
    touch
        .iter()
        .any(|t| t.start <= range.end && t.end >= range.start)
}

/// Hides the delimiters an inline construct carries at either end of its
/// span: `**`/`__` for strong, `*`/`_` for emphasis, and so on.
///
/// The two ends are independent because a construct may cross a soft line
/// break: `*italic across` on one line carries the opener, and the closer
/// `*` is on the line that ends it. Each line's span is the clipped part of
/// the construct, so it has only its own end's delimiter — requiring both
/// on the same span (the old rule) left both lines raw.
fn hide_edges(
    t: &str,
    r: &Range<usize>,
    delimiters: &[&str],
    kind: HighlightKind,
    hides: &mut Vec<(Range<usize>, Cow<'static, str>, HighlightKind)>,
) {
    let hide = |range: Range<usize>, hides: &mut Vec<_>| {
        if !range.is_empty() {
            hides.push((range, Cow::Borrowed(""), kind));
        }
    };
    if let Some(d) = delimiters.iter().find(|d| t.starts_with(*d)) {
        hide(r.start..r.start + d.len(), hides);
    }
    if let Some(d) = delimiters.iter().find(|d| t.ends_with(*d)) {
        hide(r.end - d.len()..r.end, hides);
    }
}

/// Builds the Live Preview text of `line`. `touch` holds the parts of the
/// selections on this line (collapsed cursors included), line-relative;
/// any construct one of them touches keeps its source.
#[cfg(test)]
pub fn display_line(line: &str, spans: &[HighlightSpan], touch: &[Range<usize>]) -> DisplayLine {
    display_line_with(line, spans, touch, &|_, _| None)
}

/// [`display_line`] with inline math typeset: `math` answers the
/// placeholder each formula is shaped as.
pub fn display_line_with(
    line: &str,
    spans: &[HighlightSpan],
    touch: &[Range<usize>],
    math: &MathPlaceholder<'_>,
) -> DisplayLine {
    display_line_scripted(line, spans, touch, math, &|_, _, _| None)
}

/// An inline HTML element's rendered text with each scripted run swapped
/// for the placeholder `script` answers, the runs moved with the edits, and
/// the swapped runs listed.
fn scripted(rich: RichText, script: &ScriptPlaceholder<'_>) -> (RichText, Vec<InlineScript>) {
    let mut text = String::with_capacity(rich.text.len());
    let mut runs = Vec::with_capacity(rich.runs.len());
    let mut scripts = Vec::new();
    let mut at = 0;
    for (range, style) in &rich.runs {
        let own = &rich.text[range.clone()];
        text.push_str(&rich.text[at..range.start]);
        let start = text.len();
        let placeholder = style
            .script()
            .and_then(|sc| script(own, *style, sc).map(|p| (p, sc)));
        match placeholder {
            Some((placeholder, sc)) => {
                text.push_str(&placeholder);
                scripts.push(InlineScript {
                    display: start..text.len(),
                    text: own.to_string(),
                    style: *style,
                    script: sc,
                });
            }
            None => {
                text.push_str(own);
                runs.push((start..text.len(), *style));
            }
        }
        at = range.end;
    }
    text.push_str(&rich.text[at..]);
    (RichText { text, runs, ..rich }, scripts)
}

/// [`display_line_with`] with the runs an inline HTML element sets at
/// another size (`<sup>`, `<sub>`, `<small>`) shaped as the placeholders
/// `script` answers, to be painted over them.
pub fn display_line_scripted(
    line: &str,
    spans: &[HighlightSpan],
    touch: &[Range<usize>],
    math: &MathPlaceholder<'_>,
    script: &ScriptPlaceholder<'_>,
) -> DisplayLine {
    let (scale, mut decor) = line_block(spans);
    // The rule stands in for the `---` source. When a cursor reveals that
    // source, the rule has to go with it, or the raw line and the preview
    // are drawn on top of each other.
    if decor.rule {
        decor.rule = spans
            .iter()
            .any(|s| s.kind == HighlightKind::ThematicBreak && !touches(touch, &s.range));
    }
    let mut formulas: Vec<(Range<usize>, String, bool)> = Vec::new();
    decor.task_done = spans.iter().any(|s| {
        s.kind == HighlightKind::Task
            && line
                .get(s.range.clone())
                .is_some_and(|t| t.as_bytes().get(1).is_some_and(|b| *b != b' '))
    });
    let mut hides: Vec<(Range<usize>, Cow<'static, str>, HighlightKind)> = Vec::new();
    for (ix, span) in spans.iter().enumerate() {
        let revealed = touches(touch, &span.range);
        if revealed {
            continue;
        }
        let r = span.range.clone();
        let Some(t) = line.get(r.clone()) else {
            continue;
        };
        let k = span.kind;
        match k {
            // A setext underline is *not* hidden: the `=====` or `-----` row
            // keeps its characters and its own line, at body size and weight
            // (see [[Specification#The setext underline row stays, at body
            // size]]). Its size is `line_block`'s business; there is nothing
            // to hide here, and the arm below finds no hash run on it.
            HighlightKind::Heading(_) => {
                let hashes = t.bytes().take_while(|&b| b == b'#').count();
                let ws = t[hashes..]
                    .bytes()
                    .take_while(|&b| b == b' ' || b == b'\t')
                    .count();
                if hashes > 0 && ws > 0 {
                    hides.push((r.start..r.start + hashes + ws, "".into(), k));
                    let after = r.start + hashes + ws;
                    if let Some(close) = atx_closing(&t[hashes + ws..]) {
                        hides.push((after + close..r.end, "".into(), k));
                    }
                }
            }
            HighlightKind::Strong => hide_edges(t, &r, &["**", "__"], k, &mut hides),
            HighlightKind::Emphasis => hide_edges(t, &r, &["*", "_"], k, &mut hides),
            HighlightKind::Strikethrough => hide_edges(t, &r, &["~~"], k, &mut hides),
            HighlightKind::Highlight => hide_edges(t, &r, &["=="], k, &mut hides),
            HighlightKind::Code => {
                let n = t.bytes().take_while(|&b| b == b'`').count();
                if n > 0 && t.len() >= 2 * n && t.ends_with(&t[..n]) {
                    hides.push((r.start..r.start + n, "".into(), k));
                    hides.push((r.end - n..r.end, "".into(), k));
                }
            }
            HighlightKind::Wikilink | HighlightKind::Embed => {
                let open = if t.starts_with("![[") {
                    3
                } else if t.starts_with("[[") {
                    2
                } else {
                    0
                };
                if open > 0 && t.ends_with("]]") && t.len() >= open + 2 {
                    let inner = &t[open..t.len() - 2];
                    match inner.find('|') {
                        // `[[target|alias]]` shows the alias.
                        Some(p) if p + 1 < inner.len() => {
                            hides.push((r.start..r.start + open + p + 1, "".into(), k));
                        }
                        _ => {
                            hides.push((r.start..r.start + open, "".into(), k));
                            // A subpath reads `Note > Heading`, the label the
                            // reading view already gives it; a link into this
                            // note has no path, so its leading `#` just goes.
                            for (i, _) in inner.match_indices('#') {
                                let at = r.start + open + i;
                                let with = if i == 0 { "" } else { " > " };
                                hides.push((at..at + 1, with.into(), k));
                            }
                        }
                    }
                    hides.push((r.end - 2..r.end, "".into(), k));
                }
            }
            HighlightKind::Link => {
                let open = if t.starts_with("![") {
                    2
                } else if t.starts_with('[') {
                    1
                } else {
                    0
                };
                if open > 0 {
                    // The `]` closing the text, counting nested brackets.
                    let mut depth = 0usize;
                    let mut close = None;
                    for (i, b) in t.bytes().enumerate().skip(open) {
                        match b {
                            b'[' => depth += 1,
                            b']' if depth == 0 => {
                                close = Some(i);
                                break;
                            }
                            b']' => depth -= 1,
                            _ => {}
                        }
                    }
                    if let Some(close) = close {
                        hides.push((r.start..r.start + open, "".into(), k));
                        hides.push((r.start + close..r.end, "".into(), k));
                    }
                }
            }
            HighlightKind::Url => {
                if t.starts_with('<') && t.ends_with('>') && t.len() >= 2 {
                    hides.push((r.start..r.start + 1, "".into(), k));
                    hides.push((r.end - 1..r.end, "".into(), k));
                }
            }
            HighlightKind::Comment | HighlightKind::QuoteMarker | HighlightKind::ThematicBreak => {
                hides.push((r.clone(), "".into(), k));
            }
            HighlightKind::BlockId => {
                // Take the space before the id along with it.
                let start = if r.start > 0 && line.as_bytes()[r.start - 1] == b' ' {
                    r.start - 1
                } else {
                    r.start
                };
                hides.push((start..r.end, "".into(), k));
            }
            HighlightKind::ListMarker => {
                // The parser accepts one to four spaces or a tab between
                // the marker and the checkbox, and all of it is markup.
                let task_after = spans.iter().skip(ix + 1).find(|s| {
                    s.kind == HighlightKind::Task
                        && s.range.start >= r.end
                        && line
                            .get(r.end..s.range.start)
                            .is_some_and(|gap| gap.bytes().all(|b| b == b' ' || b == b'\t'))
                });
                match task_after {
                    // A task shows its checkbox in place of the bullet.
                    Some(task) => hides.push((r.start..task.range.start, "".into(), k)),
                    None if t.len() == 1 && matches!(t, "-" | "*" | "+") => {
                        hides.push((r.clone(), "•".into(), k));
                    }
                    None => {}
                }
            }
            HighlightKind::Task => hides.push((r.clone(), TASK_BOX.into(), k)),
            HighlightKind::Callout => {
                // `> [!type]- Title`: the type block goes, an empty title
                // shows the type instead.
                if let Some(open) = t.find("[!") {
                    if let Some(close) = t[open..].find(']') {
                        let mut end = open + close + 1;
                        if matches!(t.as_bytes().get(end), Some(b'+' | b'-')) {
                            end += 1;
                        }
                        let title_empty = t[end..].trim().is_empty();
                        if title_empty {
                            // Shared with the reading view: this used to leave
                            // the tail of the type as written, so `[!NOTE]`
                            // read "NOTE" here and "Note" there.
                            let name =
                                tft_markdown::callout_default_title(&t[open + 2..open + close]);
                            hides.push((r.start + open..r.start + end, name.into(), k));
                        } else {
                            let ws = t[end..].bytes().take_while(|&b| b == b' ').count();
                            hides.push((r.start + open..r.start + end + ws, "".into(), k));
                        }
                    }
                }
            }
            HighlightKind::Footnote => {
                // `[^ref]` and inline `^[text]` both lose their brackets.
                if (t.starts_with("[^") || t.starts_with("^[")) && t.ends_with(']') && t.len() >= 3
                {
                    hides.push((r.start..r.start + 2, "".into(), k));
                    hides.push((r.end - 1..r.end, "".into(), k));
                }
            }
            HighlightKind::Math => {
                // `$x$` and `$$x$$` on one line are typeset over a
                // placeholder when they can be, and otherwise lose their
                // dollars; a block's lines are a widget when it is not being
                // edited, so only the delimiters on this line go.
                let n = t.bytes().take_while(|&b| b == b'$').count().min(2);
                if n > 0 && t.len() >= 2 * n && t.ends_with(&t[..n]) {
                    let tex = &t[n..t.len() - n];
                    match math(tex, n == 2).filter(|p| !p.is_empty()) {
                        Some(placeholder) => {
                            hides.push((r.clone(), placeholder.into(), k));
                            formulas.push((r.clone(), tex.to_string(), n == 2));
                        }
                        None => {
                            hides.push((r.start..r.start + n, "".into(), k));
                            hides.push((r.end - n..r.end, "".into(), k));
                        }
                    }
                }
            }
            HighlightKind::CodeBlock
            | HighlightKind::Frontmatter
            | HighlightKind::Html
            | HighlightKind::Tag => {}
        }
    }
    // Each inline HTML element no cursor touches is drawn as what it
    // renders to; a touched one keeps its source, nested elements and all.
    let mut widgets: Vec<(Range<usize>, RichText, Vec<InlineScript>)> = Vec::new();
    for range in html_elements(line, spans) {
        if touches(touch, &range) {
            continue;
        }
        if let Some(rich) = html_inline_widget(&line[range.clone()]) {
            let (rich, scripts) = scripted(rich, script);
            hides.push((range.clone(), rich.text.clone().into(), HighlightKind::Html));
            widgets.push((range, rich, scripts));
        }
    }
    if hides.is_empty() {
        return DisplayLine::verbatim(line, scale, decor);
    }
    hides.sort_by(|a, b| a.0.start.cmp(&b.0.start).then(b.0.end.cmp(&a.0.end)));
    let mut text = String::with_capacity(line.len());
    let mut pieces = Vec::new();
    let mut at = 0;
    for (range, with, kind) in hides {
        if range.start < at
            || range.end > line.len()
            || !line.is_char_boundary(range.start)
            || !line.is_char_boundary(range.end)
        {
            // Inside an earlier hide (a comment swallows its contents).
            continue;
        }
        if range.start > at {
            pieces.push(Piece::Copy {
                display: text.len(),
                source: at,
                len: range.start - at,
            });
            text.push_str(&line[at..range.start]);
        }
        pieces.push(Piece::Sub {
            display: text.len(),
            source: range.clone(),
            len: with.len(),
            kind,
        });
        text.push_str(&with);
        at = range.end;
    }
    if at < line.len() {
        pieces.push(Piece::Copy {
            display: text.len(),
            source: at,
            len: line.len() - at,
        });
        text.push_str(&line[at..]);
    }
    let math = formulas
        .into_iter()
        .filter_map(|(source, tex, block)| {
            pieces.iter().find_map(|p| match p {
                Piece::Sub {
                    display,
                    source: s,
                    len,
                    kind: HighlightKind::Math,
                } if *s == source => Some(InlineMath {
                    display: *display..display + len,
                    tex: tex.clone(),
                    block,
                }),
                _ => None,
            })
        })
        .collect();
    let html = widgets
        .into_iter()
        .filter_map(|(source, rich, scripts)| {
            pieces.iter().find_map(|p| match p {
                Piece::Sub {
                    display,
                    source: s,
                    len,
                    kind: HighlightKind::Html,
                } if *s == source => Some(InlineHtml {
                    display: *display..display + len,
                    runs: rich.runs.clone(),
                    scripts: scripts.clone(),
                }),
                _ => None,
            })
        })
        .collect();
    let tasks = pieces
        .iter()
        .filter_map(|p| match p {
            Piece::Sub {
                display,
                source,
                len,
                kind: HighlightKind::Task,
            } => Some(TaskBox {
                display: *display..display + len,
                checked: line
                    .as_bytes()
                    .get(source.start + 1)
                    .is_some_and(|b| *b != b' '),
            }),
            _ => None,
        })
        .collect();
    DisplayLine {
        text,
        pieces,
        scale,
        decor,
        math,
        html,
        tasks,
        unresolved: Vec::new(),
    }
}

/// The outermost inline HTML elements of `line`: an opening tag and the
/// closing tag of the same name that balances it, both on this line, as one
/// byte range. Each tag is its own inline HTML span; a span holding more
/// than one tag is a line of an HTML block, which is the block's business.
fn html_elements(line: &str, spans: &[HighlightSpan]) -> Vec<Range<usize>> {
    // (range, lowercase name, closing)
    let mut tags: Vec<(Range<usize>, String, bool)> = Vec::new();
    for span in spans.iter().filter(|s| s.kind == HighlightKind::Html) {
        let Some(t) = line.get(span.range.clone()) else {
            continue;
        };
        let Some(inner) = t.strip_prefix('<').and_then(|r| r.strip_suffix('>')) else {
            continue;
        };
        if inner.contains(['<', '>']) || inner.ends_with('/') || inner.starts_with(['!', '?']) {
            continue;
        }
        let (closing, rest) = match inner.strip_prefix('/') {
            Some(rest) => (true, rest),
            None => (false, inner),
        };
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        tags.push((span.range.clone(), name, closing));
    }
    let mut out: Vec<Range<usize>> = Vec::new();
    for (i, (open, name, closing)) in tags.iter().enumerate() {
        if *closing || out.last().is_some_and(|r| open.start < r.end) {
            continue;
        }
        let mut depth = 0usize;
        for (range, other, other_closing) in &tags[i + 1..] {
            if other != name {
                continue;
            }
            if !other_closing {
                depth += 1;
            } else if depth > 0 {
                depth -= 1;
            } else {
                out.push(open.start..range.end);
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tft_markdown::highlight::highlight_lines;

    fn render(src: &str, touch: Option<Range<usize>>) -> DisplayLine {
        render_at(src, 0, touch)
    }

    fn render_at(src: &str, at: usize, touch: Option<Range<usize>>) -> DisplayLine {
        let doc = tft_markdown::parse(src);
        let lines = highlight_lines(&doc);
        let line = src.lines().nth(at).unwrap_or("");
        let touch: Vec<Range<usize>> = touch.into_iter().collect();
        display_line(line, &lines[at], &touch)
    }

    #[test]
    fn inline_markers_hide_unless_touched() {
        assert_eq!(
            render("a **b** *c* ~~d~~ ==e== `f`", None).text,
            "a b c d e f"
        );
        assert_eq!(render("**b** and __c__", None).text, "b and c");
        assert_eq!(render("so $x^2$ and $$y$$", None).text, "so x^2 and y");
        assert_eq!(render("so $x^2$ and", Some(4..4)).text, "so $x^2$ and");
        // The cursor right after the bold reveals it; elsewhere not.
        assert_eq!(render("**b** *c*", Some(5..5)).text, "**b** c");
        assert_eq!(render("**b** *c*", Some(0..0)).text, "**b** c");
        assert_eq!(render("**b** *c*", Some(6..6)).text, "b *c*");
    }

    /// A construct that crosses a soft line break carries its opener on the
    /// first line and its closer on the last. Each line's span is the clipped
    /// part, so each hides its own end; a middle line has no delimiter to
    /// hide. This used to leave both lines raw, since `both_ends` wanted the
    /// opener and the closer on one span.
    #[test]
    fn markers_across_a_soft_break_hide_on_their_own_lines() {
        for (src, first, last) in [
            ("*a\nb*", "a", "b"),
            ("**a\nb**", "a", "b"),
            ("~~a\nb~~", "a", "b"),
            ("==a\nb==", "a", "b"),
        ] {
            assert_eq!(render_at(src, 0, None).text, first, "{src:?} first line");
            assert_eq!(render_at(src, 1, None).text, last, "{src:?} last line");
        }
        assert_eq!(render_at("*a\nmid\nb*", 1, None).text, "mid");
        // A cursor on one line keeps that line's source, as any construct's does.
        assert_eq!(render_at("*a\nb*", 0, Some(0..0)).text, "*a");
    }

    /// The rule is the preview of `---`, so it yields to the raw source while
    /// a cursor is on the line: drawing both put the rule through the text.
    #[test]
    fn a_revealed_thematic_break_drops_its_rule() {
        let preview = render_at("a\n\n---", 2, None);
        assert_eq!(preview.text, "");
        assert!(preview.decor.rule);
        let raw = render_at("a\n\n---", 2, Some(0..0));
        assert_eq!(raw.text, "---");
        assert!(!raw.decor.rule);
    }

    /// A `<sup>`, `<sub>` or `<small>` run inside an inline HTML element is
    /// shaped as the placeholder the measure answers and listed to be
    /// painted at its own size; the runs after it move with it, and with
    /// nothing to measure (`display_line`) the text stays as it is.
    #[test]
    fn scripted_runs_of_an_inline_element_stand_as_placeholders() {
        let src = "H<sub>2</sub>O and <b>x<sup>2</sup>y</b> end";
        let doc = tft_markdown::parse(src);
        let lines = highlight_lines(&doc);
        let measure = |own: &str, _: InlineStyle, _: Script| Some("~".repeat(own.len() + 1));
        let d = display_line_scripted(src, &lines[0], &[], &|_, _| None, &measure);
        assert_eq!(d.text, "H~~O and x~~y end");
        assert_eq!(d.html.len(), 2);
        let sub = &d.html[0];
        assert_eq!(sub.display, 1..3);
        assert!(sub.runs.is_empty());
        assert_eq!(sub.scripts.len(), 1);
        assert_eq!(sub.scripts[0].display, 0..2);
        assert_eq!(sub.scripts[0].text, "2");
        assert!(sub.scripts[0].style.sub);
        let bold = &d.html[1];
        assert_eq!(bold.display, 9..13);
        let b = |sup: bool| InlineStyle {
            bold: true,
            sup,
            ..InlineStyle::default()
        };
        assert_eq!(bold.runs, vec![(0..1, b(false)), (3..4, b(false))]);
        assert_eq!(bold.scripts[0].display, 1..3);
        assert_eq!(bold.scripts[0].style, b(true));
        assert_eq!(render(src, None).text, "H2O and x2y end");
    }

    /// An inline HTML element no cursor touches is drawn as what it renders
    /// to, one element from its opener to the closer that balances it; a
    /// cursor anywhere in it, its edges included, brings the whole element's
    /// source back (probe of 2026-11-04).
    #[test]
    fn inline_html_elements_render_unless_touched() {
        let src = "a <b>bold</b> and <u>u</u> end";
        let d = render(src, None);
        assert_eq!(d.text, "a bold and u end");
        let bold = InlineStyle {
            bold: true,
            ..InlineStyle::default()
        };
        assert_eq!(d.html.len(), 2);
        assert_eq!(d.html[0].display, 2..6);
        assert_eq!(d.html[0].runs, vec![(0..4, bold)]);
        // Each element on its own: the cursor in one keeps the other drawn.
        let inside_b = src.find("bold").unwrap() + 1;
        assert_eq!(
            render(src, Some(inside_b..inside_b)).text,
            "a <b>bold</b> and u end"
        );
        // Right before the opener and right after the closer both touch.
        assert_eq!(render(src, Some(2..2)).text, "a <b>bold</b> and u end");
        let after = src.find("</b>").unwrap() + 4;
        assert_eq!(
            render(src, Some(after..after)).text,
            "a <b>bold</b> and u end"
        );
        // A selection ending short of the element leaves it drawn.
        assert_eq!(render(src, Some(0..1)).text, "a bold and u end");
    }

    #[test]
    fn inline_html_widgets_nest_and_keep_markdown_literal() {
        // Nested tags are one element, the outer one.
        let d = render("x <b><i>both</i></b> y", None);
        assert_eq!(d.text, "x both y");
        assert_eq!(d.html.len(), 1);
        // Markdown between the tags is not parsed in the widget.
        assert_eq!(render("x <b>**md** in</b> y", None).text, "x **md** in y");
        // What the overlay cannot draw keeps its source: a script, an
        // unclosed opener, a lone `<br>`, a comment.
        for src in [
            "x <script>s</script> y",
            "x <b>never closed",
            "a<br>b",
            "x <!-- c --> y",
        ] {
            let d = render(src, None);
            assert_eq!(d.text, src, "{src:?}");
            assert!(d.html.is_empty());
        }
        // A heading keeps its scale around a widget.
        let d = render("## H <sup>2</sup>", None);
        assert_eq!(d.text, "H 2");
    }

    #[test]
    fn inline_math_is_shaped_as_its_placeholder() {
        let src = "so $x^2$ and $$y$$ or $a";
        let doc = tft_markdown::parse(src);
        let lines = highlight_lines(&doc);
        // The placeholder is whatever the measurer answers; a formula it
        // declines keeps the dollar-hiding fallback.
        let math = |tex: &str, block: bool| match (tex, block) {
            ("x^2", false) => Some("\u{a0}\u{a0}".to_string()),
            ("y", true) => None,
            _ => panic!("unexpected {tex:?}"),
        };
        let d = display_line_with(src, &lines[0], &[], &math);
        assert_eq!(d.text, "so \u{a0}\u{a0} and y or $a");
        assert_eq!(
            d.math,
            vec![InlineMath {
                display: 3..7,
                tex: "x^2".into(),
                block: false
            }]
        );
        // The whole `$x^2$` maps onto the placeholder: a click lands at
        // its start, which reveals the source.
        assert_eq!(d.to_source(4), 3);
        assert_eq!(d.to_display(5), 3);
        assert_eq!(d.to_display(8), 7);
        // Touched, the source shows and nothing is typeset.
        let d = display_line_with(src, &lines[0], std::slice::from_ref(&(5..5)), &math);
        assert_eq!(d.text, "so $x^2$ and y or $a");
        assert!(d.math.is_empty());
    }

    #[test]
    fn links_show_their_text() {
        assert_eq!(
            render("[[Note]] [[Note|alias]] [[Note#H]]", None).text,
            "Note alias Note > H"
        );
        assert_eq!(render("![[pic.png]]", None).text, "pic.png");
        assert_eq!(render("![[Note#H]]", None).text, "Note > H");
        // A block id keeps its caret, and a link into this note has no
        // path to separate from.
        assert_eq!(
            render("[[Note#A#B]] [[Note#^id]] [[#Local]]", None).text,
            "Note > A > B Note > ^id Local"
        );
        assert_eq!(render("[[Note#H]]", Some(0..0)).text, "[[Note#H]]");
        assert_eq!(
            render("[text](https://x.y) ![alt](a.png)", None).text,
            "text alt"
        );
        assert_eq!(
            render("<https://x.y> and https://z", None).text,
            "https://x.y and https://z"
        );
        assert_eq!(
            render("see[^1] and ^[inline]", None).text,
            "see1 and inline"
        );
    }

    #[test]
    fn a_checked_task_marks_its_line_done() {
        // The styling is the element's, but the flag is this module's: the
        // line of a done item is muted and struck through, an open one is not,
        // and `[X]` counts the same as `[x]`.
        assert!(!render("- [ ] open", None).decor.task_done);
        assert!(render("- [x] done", None).decor.task_done);
        assert!(render("- [X] done", None).decor.task_done);
        // A revealed line keeps the flag: the cursor shows the source, it
        // does not reopen the task.
        assert!(render("- [x] done", Some(0..0)).decor.task_done);
        // Only `[x]` and `[X]` were observed, and any other non-space marker
        // follows the rule the checkbox glyph and the reading view already
        // use (`reading::view`, `item.task.is_some_and(|c| c != ' ')`), so
        // the three agree rather than each guessing.
        assert!(render("- [/] partial", None).decor.task_done);
        assert!(!render("plain line", None).decor.task_done);
    }

    #[test]
    fn block_markers_render() {
        let h = render("## Title", None);
        assert_eq!(h.text, "Title");
        assert_eq!(h.scale, heading_scale(2));
        assert_eq!(render("- item", None).text, "• item");
        assert_eq!(render("1. item", None).text, "1. item");
        assert_eq!(render("- [ ] open", None).text, format!("{TASK_BOX} open"));
        assert_eq!(render("- [x] done", None).text, format!("{TASK_BOX} done"));
        // Every padding the parser accepts between bullet and checkbox.
        assert_eq!(
            render("-  [x] padded", None).text,
            format!("{TASK_BOX} padded")
        );
        assert_eq!(
            render("-    [ ] four", None).text,
            format!("{TASK_BOX} four")
        );
        assert_eq!(
            render("-\t[x] tabbed", None).text,
            format!("{TASK_BOX} tabbed")
        );
        assert_eq!(
            render("> -  [ ] quoted", None).text,
            format!("{TASK_BOX} quoted")
        );
        // The box is painted over the placeholder, open or checked.
        assert_eq!(
            render("- [ ] open", None).tasks,
            vec![TaskBox {
                display: 0..TASK_BOX.len(),
                checked: false
            }]
        );
        assert!(render("- [X] done", None).tasks[0].checked);
        assert!(render("> -  [x] quoted", None).tasks[0].checked);
        // A revealed task shows its source and has no box.
        assert!(render("- [x] done", Some(3..3)).tasks.is_empty());
        let q = render("> > deep", None);
        assert_eq!(q.text, "deep");
        assert_eq!(q.decor.quote_depth, 2);
        assert_eq!(render("> [!note] Title", None).text, "Title");
        // An empty title shows the capitalised type, foldable or not.
        assert_eq!(render("> [!tip]", None).text, "Tip");
        assert_eq!(render("> [!warning]-", None).text, "Warning");
        assert_eq!(render("> [!tip]", Some(0..0)).text, "> [!tip]");
        let hr = render("---\n", None);
        assert_eq!(hr.text, "");
        assert!(hr.decor.rule);
        assert_eq!(
            render("text %%hidden **x**%% end ^id", None).text,
            "text  end"
        );
    }

    #[test]
    fn closed_atx_headings_drop_their_trailing_hashes() {
        assert_eq!(render("## Title ##", None).text, "Title");
        assert_eq!(render("## Title ##   ", None).text, "Title");
        assert_eq!(
            render("## Closing ## sequence ##", None).text,
            "Closing ## sequence"
        );
        assert_eq!(render("## ##", None).text, "");
        // Not a closing sequence: no space before the run.
        assert_eq!(render("## Title#", None).text, "Title#");
        assert_eq!(render("## Title ##", Some(0..0)).text, "## Title ##");
    }

    #[test]
    fn a_setext_underline_stays_at_body_size() {
        // Obsidian keeps the underline row's characters and gives the row
        // body size, where the title line above it is heading-sized.
        let src = "Setext title\n============\n";
        let title = render_at(src, 0, None);
        assert_eq!(title.text, "Setext title");
        assert_eq!(title.scale, heading_scale(1));
        let underline = render_at(src, 1, None);
        assert_eq!(underline.text, "============");
        assert_eq!(underline.scale, 1.0);
        // Nothing is hidden, so the cursor on the row changes nothing.
        assert_eq!(render_at(src, 1, Some(0..0)).text, "============");
        let h2 = render_at("Setext two\n---\n", 1, None);
        assert_eq!(h2.text, "---");
        assert_eq!(h2.scale, 1.0);
        // A title that is itself a run of the underline character: the
        // parser marks which row is the markup, so the title row is the
        // heading and the row below it is body-sized.
        let title = render_at("==\n==\n", 0, None);
        assert_eq!(title.text, "==");
        assert_eq!(title.scale, heading_scale(1));
        let underline = render_at("==\n==\n", 1, None);
        assert_eq!(underline.text, "==");
        assert_eq!(underline.scale, 1.0);
        // The same for the level 2 shape, whose title reads as a break.
        let title = render_at("--\n--\n", 0, None);
        assert_eq!(title.text, "--");
        assert_eq!(title.scale, heading_scale(2));
        assert_eq!(render_at("--\n--\n", 1, None).text, "--");
    }

    #[test]
    fn offsets_map_both_ways() {
        let d = render("a **b** c", None);
        assert_eq!(d.text, "a b c");
        assert_eq!(d.to_display(0), 0);
        assert_eq!(d.to_display(2), 2); // start of `**`
        assert_eq!(d.to_display(4), 2); // after `**`
        assert_eq!(d.to_display(5), 3);
        assert_eq!(d.to_display(9), 5);
        assert_eq!(d.to_source(2), 4);
        assert_eq!(d.to_source(3), 7);
        assert_eq!(d.to_source(5), 9);
        let t = render("- [ ] open", None);
        assert_eq!(t.sub_at(0), Some((2..5, HighlightKind::Task)));
        assert_eq!(t.to_source(TASK_BOX.len() + 1), 6);
        assert!(render("plain", None).is_verbatim());
    }
}
