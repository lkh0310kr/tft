# Document UI architecture

TFT's document stack is split by **what a piece is**, not by which mode is on
screen. The Editor always renders Markdown inline; there is no separate
source-only editing mode and no read-only tab mode.

## Terms

| Term | Meaning | Code today | Avoid |
|---|---|---|---|
| **Render model** | Owned tree built from the Markdown parser; no GPUI. | `tft_render::model` (`crates/render-model`) | "reading model" when the renderer is meant |
| **DocumentRenderer** | Turns a render model into GPUI elements. Shared by the Editor and the read-only document view. | `render::view::DocumentRenderer` | "Renderer" when another renderer could be meant |
| **DocumentView** | Read-only GPUI view over the renderer. Not a tab mode; used by previews and as a model/event host. | `DocumentView` | "Reading view", "Reading mode" |
| **Editor** | Editing surface: buffer, caret, selection, IME, undo, commands, and inline rendering. | `Editor` | "reading view", "Live Preview" |
| **Display model** | Source → display mapping for one line: markers hidden or replaced, source revealed under the cursor/selection. | `display::{DisplayLine, Piece}`, `display_line*` | "preview", "Live Preview" |
| **Page preview** | Hover preview of a note. | `page_preview` | "preview" alone |
| **File preview** | Hover preview opened from a file row. | desktop `previews` | "preview" alone |
| **Media view** | The media plugin's tab (`PaneKind::MEDIA`). | `media-plugin` | "preview" |

## Layers

```
render model (headless)
    ↓
DocumentRenderer (GPUI)
    ↓
┌─────────────────┬──────────────────┐
│ DocumentView    │ Editor            │
│ read-only       │ editing, inline   │
└─────────────────┴──────────────────┘
```

- The **DocumentRenderer** may not know either surface.
- The **Editor** depends on the renderer because it always renders inline.
- The **DocumentView** is a thin read-only surface over the renderer; it is
  not a peer of the renderer and not a tab mode.
- The **display model** (`display`) belongs to the rendering layer, not to a
  separate mode.

## Document contracts

| Contract | Owner | Meaning |
|---|---|---|
| `DocumentBinding` | `workspace-model` | Vault path plus the file text a view last read or wrote. |
| `DocumentState` | `workspace-model` | View-side save contract: path, dirty, text to write, unchanged, mark saved. |
| `PaneDocument` | `plugin-api` | Pane lifecycle: load, reload, rename, open. Uses `gpui::App`. |
| `PendingDocumentWrite` | desktop `document_session` | A delayed write task for the active Markdown buffer. |
| Document session | desktop `document_session` | Mode/history/reader-edit coordination for a workspace. |

`DocumentState` does not need `gpui::App`; `PaneDocument` does. Do not merge
them: one is the view's save state, the other is the pane's document
lifecycle.

## Naming rules

- Do not use **Reading view** or **Reading mode**. TFT has no read-only tab
  mode; the read-only GPUI view is **DocumentView** and previews use it.
- Use **render model** and **DocumentRenderer** for the model → elements path.
- Do not use **Live Preview**. It names Obsidian's mode, not a TFT concept.
  Say **Editor** / **Editing**, or **inline rendering** when the behavior
  matters.
- Qualify every **preview** that remains: page preview, file preview. The
  editing surface is the Editor, and the media surface is the Media view.
- Use **defaults** for values whose Settings rows were removed
  (`formats::defaults`), not `fixed`.
- A crate's name should say what it owns: `document-render` owns rendering;
  `editor-ui` owns editing.

## Target crates

| Target | Contents |
|---|---|
| `render-model` | Render tree, embeds, footnote/task model. Headless. |
| `document-render` | `DocumentRenderer`, `DocumentView`, display model (`display`), properties, math, mermaid, callout, fold/gutter/rtl. |
| `editor-ui` | `Editor`, suggestion popup. Depends on `document-render`. |

`document-ui` becomes a facade, or disappears once hosts name the crates above.

## Refactor order

1. **Terms** — this document and module docs. No code moves.
2. **Names** — done: `ReadingView` → `DocumentView`,
   `ReadingEvent` → `DocumentEvent`, `ReadingHost` → `DocumentHost`,
   `reading` module → `render`, `preview` module → `display`,
   `Renderer` → `DocumentRenderer`,
   `DocumentSaveState` → `PendingDocumentWrite`,
   `reading-model` crate → `render-model` (`tft_render`),
   `PaneKind::PREVIEW` → `MEDIA`. Comments no longer say Live Preview or
   reading view.
3. **Split `render/view.rs`** — renderer + shared widgets from the
   `DocumentView` shell.
4. **Extract crates** — `document-render`, `editor-ui`; then retire
   `document-ui`.
