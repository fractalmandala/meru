//! The native Meru Canvas window's state and editing logic (sprint 007, piece A).
//!
//! [`CanvasUi`] owns the open design document, the camera (pan/zoom), the
//! selection, the inspector field drafts, and the undo stack. It knows nothing
//! about `winit` or painting: `app::canvas` forwards window events here, and
//! `view::canvas` draws from here. Every edit is a typed
//! [`Transaction`](meru_canvas_model::Transaction) applied through
//! [`CanvasService`](meru_canvas_db::service::CanvasService) and persisted to
//! the Canvas database, so a window edit and an agent edit undo the same way.
//!
//! Layout comes from the taken CSS cascade and Taffy layout
//! (`meru-canvas-css` / `meru-canvas-layout`); boxes are flattened once per
//! document revision into [`PaintBox`]es the view draws verbatim.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use cpui_render::{Font, FontSet, FontSystem, Rect};
use meru_canvas_css::cascade::{Env, StyledTree};
use meru_canvas_css::color::Rgba;
use meru_canvas_db::service::CanvasService;
use meru_canvas_layout::{Content, Host, LaidBox, Layout, TextRun, layout};
use meru_canvas_model::ops::{NodePatch, Operation};
use meru_canvas_model::{
    Document, ElementNode, NAME_ATTRIBUTE, Namespace, Node, NodeId, Transaction,
};

/// The inspector fields the user can edit for the selected node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum InspectorField {
    /// The frame's `data-name`.
    Name,
    /// X position in page coordinates.
    X,
    /// Y position in page coordinates.
    Y,
    /// Width in points.
    W,
    /// Height in points.
    H,
    /// The text of a text node (or of a frame's text).
    Text,
}

impl InspectorField {
    /// The label the inspector shows.
    pub(crate) fn label(self) -> &'static str {
        match self {
            InspectorField::Name => "Name",
            InspectorField::X => "X",
            InspectorField::Y => "Y",
            InspectorField::W => "W",
            InspectorField::H => "H",
            InspectorField::Text => "Text",
        }
    }
}

/// A key press the window forwards to the inspector/camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CanvasKey {
    /// Apply the focused field.
    Enter,
    /// Leave the focused field without applying.
    Escape,
    /// Delete one character before the caret (or the selection) in the focused field.
    Backspace,
    /// Delete one character at the caret (or the selection) in the focused field.
    Delete,
    /// Move the caret one character left; `true` extends the selection.
    Left(bool),
    /// Move the caret one character right; `true` extends the selection.
    Right(bool),
    /// Move the caret to the start of the focused field; `true` extends the selection.
    Home(bool),
    /// Move the caret to the end of the focused field; `true` extends the selection.
    End(bool),
    /// Select all text of the focused field.
    SelectAll,
    /// Move focus to the next field (`true`: the previous one), applying the current field.
    Tab(bool),
    /// Undo the last Canvas edit.
    Undo,
    /// Redo an undone Canvas edit.
    Redo,
    /// One typed character.
    Char(char),
}

/// One Export Svelte press from the inspector (B15, B16): the frame to
/// export and the name for the written file. The window hands it to the
/// application layer, which runs the export in the project's code window and
/// opens the file there; the UI itself knows no paths.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CanvasExportPress {
    /// The selected frame's node id, or `None` to export the whole design.
    pub root: Option<String>,
    /// The selected frame's inspector name (its `data-name` or tag), for
    /// `<project>/src/<name>.svelte`.
    pub frame_name: String,
}

/// How a laid-out box paints.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PaintKind {
    /// A plain box (background and border).
    Box,
    /// A run of text.
    Text(String),
    /// An image: drawn as a labelled placeholder in this sprint.
    Image(String),
    /// An inline SVG: drawn as a labelled placeholder in this sprint.
    Svg,
}

/// One laid-out box, flattened for painting and hit-testing.
#[derive(Debug, Clone)]
pub(crate) struct PaintBox {
    /// The document node this box belongs to, when it has one.
    pub node: Option<NodeId>,
    /// Border box `[x, y, w, h]` in page coordinates.
    pub rect: [f32; 4],
    /// Background colour, when the style paints one.
    pub bg: Option<Rgba>,
    /// Border colour and width, when the style paints one.
    pub border: Option<(Rgba, f32)>,
    /// First corner radius in points.
    pub radius: f32,
    /// Text colour (for [`PaintKind::Text`]).
    pub fg: Rgba,
    /// Font size in points (for [`PaintKind::Text`]).
    pub font_size: f32,
    /// What to draw.
    pub kind: PaintKind,
}

/// The camera: page point `p` shows at screen `pan + p * zoom` inside the canvas area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Camera {
    /// Screen offset in logical pixels, relative to the canvas area.
    pub pan: (f32, f32),
    /// Points per logical pixel.
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Camera {
        Camera {
            pan: (24.0, 24.0),
            zoom: 1.0,
        }
    }
}

impl Camera {
    /// Page coordinates of a screen point inside an area at `origin`.
    pub(crate) fn to_page(self, origin: (f32, f32), x: f32, y: f32) -> (f32, f32) {
        (
            ((x - origin.0) - self.pan.0) / self.zoom,
            ((y - origin.1) - self.pan.1) / self.zoom,
        )
    }

    /// The screen rect (inside an area at `origin`) of a page rect.
    pub(crate) fn to_screen(self, origin: (f32, f32), rect: [f32; 4]) -> Rect {
        Rect::new(
            origin.0 + self.pan.0 + rect[0] * self.zoom,
            origin.1 + self.pan.1 + rect[1] * self.zoom,
            rect[2] * self.zoom,
            rect[3] * self.zoom,
        )
    }

    /// Zooms to `zoom` keeping the page point under the screen point fixed.
    pub(crate) fn zoom_at(&mut self, origin: (f32, f32), x: f32, y: f32, zoom: f32) {
        let zoom = zoom.clamp(0.1, 4.0);
        let (px, py) = self.to_page(origin, x, y);
        self.zoom = zoom;
        self.pan = ((x - origin.0) - px * zoom, (y - origin.1) - py * zoom);
    }
}

/// A drag in progress (page coordinates at press time).
#[derive(Debug, Clone)]
enum Drag {
    Pan {
        start: (f32, f32),
        pan0: (f32, f32),
    },
    Move {
        node: NodeId,
        rect0: [f32; 4],
        start: (f32, f32),
    },
    Resize {
        node: NodeId,
        rect0: [f32; 4],
        start: (f32, f32),
    },
}

/// The native Canvas window's state. The webview canvas in `app::canvas` is
/// untouched; this is the mode `Canvas: Open` uses now.
pub(crate) struct CanvasUi {
    /// The project whose design is open.
    pub project: Option<PathBuf>,
    /// The linked design id, when one is open.
    pub design_id: Option<String>,
    /// The design's persisted revision.
    pub revision: i64,
    /// The open document, when it loaded.
    pub document: Option<Document>,
    /// Why the design did not load (shown with a Retry button, B20).
    pub error: Option<String>,
    /// Pan and zoom.
    pub camera: Camera,
    /// The selected node.
    pub selected: Option<NodeId>,
    /// Laid-out boxes in paint order (parents before children).
    pub boxes: Vec<PaintBox>,
    /// Each node's border box in page coordinates.
    pub node_rects: HashMap<NodeId, [f32; 4]>,
    /// The page box the document lays out in.
    pub page_size: (f32, f32),
    /// Inspector drafts, synced from the selection and applied on Enter.
    pub drafts: BTreeMap<InspectorField, String>,
    /// The text node the Text field edits, when the selection has text.
    pub text_target: Option<NodeId>,
    /// The inspector field with keyboard focus.
    pub focused_field: Option<InspectorField>,
    /// The caret of the focused field, as a character index into its draft.
    pub caret: usize,
    /// The selection anchor (character index) of the focused field, when text is selected.
    pub sel_anchor: Option<usize>,
    /// Horizontal scroll of each field's text, in points, so the caret stays visible.
    pub field_scroll: BTreeMap<InspectorField, f32>,
    /// A mouse drag inside the focused field is extending its selection.
    pub field_dragging: bool,
    /// Screen rects of the inspector fields, filled by the view each draw.
    pub field_rects: Vec<(InspectorField, Rect)>,
    /// The Retry button's screen rect, when an error is shown.
    pub retry_rect: Option<Rect>,
    /// The Export Svelte button's screen rect, filled by the view each draw
    /// (only while a frame is selected).
    pub export_rect: Option<Rect>,
    /// The New frame button's screen rect, filled by the view each draw (only while
    /// nothing is selected).
    pub new_frame_rect: Option<Rect>,
    /// The canvas area's screen rect, filled by the view each draw.
    pub canvas_rect: Rect,
    /// Last pointer position, in logical points. The design probe reads this.
    pub pointer: (f32, f32),
    /// A move/resize preview rect while dragging, in page coordinates.
    pub drag_preview: Option<(NodeId, [f32; 4])>,
    service: Option<CanvasService>,
    undo_stack: Vec<Transaction>,
    redo_stack: Vec<Transaction>,
    drag: Option<Drag>,
    space_held: bool,
    /// An Export Svelte press waits for the window to run it (see
    /// [`take_export`](Self::take_export)).
    export_pressed: bool,
}

impl Default for CanvasUi {
    fn default() -> CanvasUi {
        CanvasUi::new()
    }
}

impl CanvasUi {
    /// An empty window: no design loaded yet.
    pub(crate) fn new() -> CanvasUi {
        CanvasUi {
            project: None,
            design_id: None,
            revision: 0,
            document: None,
            error: None,
            camera: Camera::default(),
            selected: None,
            boxes: Vec::new(),
            node_rects: HashMap::new(),
            page_size: (1440.0, 900.0),
            drafts: BTreeMap::new(),
            text_target: None,
            focused_field: None,
            caret: 0,
            sel_anchor: None,
            field_scroll: BTreeMap::new(),
            field_dragging: false,
            field_rects: Vec::new(),
            retry_rect: None,
            export_rect: None,
            new_frame_rect: None,
            canvas_rect: Rect::default(),
            pointer: (0.0, 0.0),
            drag_preview: None,
            service: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            drag: None,
            space_held: false,
            export_pressed: false,
        }
    }

    /// Opens the design of `project` from the database at `db_path`, creating
    /// and linking it on first open. Returns the new link to persist in state,
    /// when this open created it.
    ///
    /// # Errors
    /// The load error message (also stored in [`error`](Self::error)); a linked
    /// design that is gone errors instead of silently creating a second one.
    pub(crate) fn load(
        &mut self,
        project: &Path,
        db_path: &Path,
        links: &mut BTreeMap<PathBuf, String>,
    ) -> Result<Option<(PathBuf, String)>, String> {
        self.project = Some(project.to_path_buf());
        self.error = None;
        let mut run = || -> Result<Option<(PathBuf, String)>, String> {
            let service = CanvasService::open(db_path).map_err(|e| e.to_string())?;
            let had_link = links.contains_key(project);
            let summary = service
                .open_or_create_for_project(project, links)
                .map_err(|e| e.to_string())?;
            let (_, doc) = service.document(&summary.id).map_err(|e| e.to_string())?;
            self.service = Some(service);
            self.design_id = Some(summary.id.clone());
            self.revision = summary.revision;
            self.document = Some(doc);
            self.undo_stack.clear();
            self.redo_stack.clear();
            // A fresh design is empty: seed one page frame, so the Canvas opens with
            // something selected instead of a blank page (owner live check, sprint 007).
            self.seed_first_frame()?;
            self.refresh_layout();
            let first = self
                .document
                .as_ref()
                .and_then(|doc| doc.ordered_roots().into_iter().next());
            match first {
                Some(id) => self.select(Some(id)),
                None => self.select(None),
            }
            Ok(if had_link {
                None
            } else {
                Some((project.to_path_buf(), summary.id))
            })
        };
        match run() {
            Ok(link) => Ok(link),
            Err(message) => {
                self.error = Some(message.clone());
                self.document = None;
                self.design_id = None;
                Err(message)
            }
        }
    }

    /// Gives an empty design its first page frame (1280 by 800 at the origin), so a fresh
    /// Canvas opens with a frame selected. No-op when the document already has roots.
    fn seed_first_frame(&mut self) -> Result<(), String> {
        let Some(doc) = &self.document else {
            return Ok(());
        };
        if !doc.ordered_roots().is_empty() {
            return Ok(());
        }
        let tx = frame_insert_tx("page-1", "Page 1", 0.0, 0.0, 1280.0, 800.0);
        self.apply_tx_inner(tx).map(|_| ())
    }

    /// Adds a new 800 by 600 frame to the right of the existing ones and selects it (the
    /// inspector's New frame button). Returns true when a frame was added.
    pub(crate) fn add_frame(&mut self) -> bool {
        let Some(doc) = self.document.clone() else {
            return false;
        };
        let mut n = doc.node_count() + 1;
        while doc.nodes.contains_key(&format!("frame-{n}")) {
            n += 1;
        }
        let id = format!("frame-{n}");
        let max_right = self
            .node_rects
            .values()
            .map(|r| r[0] + r[2])
            .fold(0.0_f32, f32::max);
        let x = if max_right > 0.0 {
            max_right + 40.0
        } else {
            0.0
        };
        let tx = frame_insert_tx(&id, &format!("Frame {n}"), x, 0.0, 800.0, 600.0);
        if self.apply_tx(tx, true).is_err() {
            return false;
        }
        self.select(Some(id));
        true
    }

    /// Opens an already-read document (tests and snapshots; no service attached,
    /// so edits apply to the in-memory document only).
    #[cfg(test)]
    pub(crate) fn load_document(&mut self, doc: Document) {
        self.document = Some(doc);
        self.design_id = None;
        self.revision = 0;
        self.error = None;
        self.refresh_layout();
    }

    /// Attaches a service (tests) so edits persist to its database.
    #[cfg(test)]
    pub(crate) fn attach_service_for_test(
        &mut self,
        service: CanvasService,
        design: String,
        revision: i64,
    ) {
        self.design_id = Some(design);
        self.revision = revision;
        self.service = Some(service);
    }

    /// Rebuilds the paint boxes from the document: cascade, then Taffy layout,
    /// flattened in paint order. Text is measured with CPUI's default font
    /// system (family and weight are not threaded through yet).
    pub(crate) fn refresh_layout(&mut self) {
        let (Some(doc),) = (&self.document,) else {
            self.boxes.clear();
            self.node_rects.clear();
            return;
        };
        let page = doc.page_box();
        self.page_size = (page.0 as f32, page.1 as f32);
        let mut roots = Vec::new();
        for p in doc.pages() {
            roots.extend(doc.visible_roots(&p.id));
        }
        let styled = StyledTree::build(
            doc,
            &roots,
            Env {
                viewport: self.page_size,
            },
        );
        let fonts = FontSystem::new(&FontSet::default()).ok();
        let mut host = ApproxHost { fonts };
        let laid: Layout = layout(&styled, self.page_size, &mut host);
        self.node_rects = laid
            .by_node
            .iter()
            .filter_map(|(id, &i)| laid.boxes.get(i).map(|b| (id.clone(), b.rect)))
            .collect();
        self.boxes = laid
            .boxes
            .iter()
            .map(|b: &std::sync::Arc<LaidBox>| paint_box(b, &styled))
            .collect();
    }

    /// The border box of `node` in page coordinates.
    pub(crate) fn node_rect(&self, node: &str) -> Option<[f32; 4]> {
        self.node_rects.get(node).copied()
    }

    /// The node under a page point: the deepest painted box containing it.
    pub(crate) fn hit_test(&self, page: (f32, f32)) -> Option<NodeId> {
        self.boxes.iter().rev().find_map(|b| {
            let [x, y, w, h] = b.rect;
            let inside = page.0 >= x && page.1 >= y && page.0 <= x + w && page.1 <= y + h;
            inside.then(|| b.node.clone()).flatten()
        })
    }

    /// Selects `node` and syncs the inspector drafts from it.
    pub(crate) fn select(&mut self, node: Option<NodeId>) {
        self.selected = node;
        self.focused_field = None;
        self.caret = 0;
        self.sel_anchor = None;
        self.field_dragging = false;
        self.sync_drafts();
    }

    /// The inspector fields in Tab order: Name, X, Y, W, H, and Text when the selection has text.
    fn field_order(&self) -> Vec<InspectorField> {
        let mut fields = vec![
            InspectorField::Name,
            InspectorField::X,
            InspectorField::Y,
            InspectorField::W,
            InspectorField::H,
        ];
        if self.text_target.is_some() {
            fields.push(InspectorField::Text);
        }
        fields
    }

    /// Focuses `field` with the caret at the end of its draft and nothing selected.
    fn focus_field_end(&mut self, field: InspectorField) {
        self.focused_field = Some(field);
        self.caret = self.drafts.get(&field).map_or(0, |d| d.chars().count());
        self.sel_anchor = None;
    }

    /// The selected character range of the focused field, when text is selected.
    pub(crate) fn selection_range(&self) -> Option<(usize, usize)> {
        let anchor = self.sel_anchor?;
        let (lo, hi) = if anchor <= self.caret {
            (anchor, self.caret)
        } else {
            (self.caret, anchor)
        };
        (lo < hi).then_some((lo, hi))
    }

    /// The caret character index for a pointer x inside a field rect, measured with the UI font.
    fn caret_at_x(&self, field: InspectorField, rect: Rect, x: f32) -> usize {
        let draft = self.drafts.get(&field).cloned().unwrap_or_default();
        let scroll = self.field_scroll.get(&field).copied().unwrap_or(0.0);
        let target = (x - (rect.x + 6.0) + scroll).max(0.0);
        let Ok(fonts) = FontSystem::new(&FontSet::default()) else {
            return draft.chars().count();
        };
        let mut width = 0.0f32;
        for (i, c) in draft.chars().enumerate() {
            let next = width + fonts.measure(Font::ui(12.0), &c.to_string());
            if target < (width + next) / 2.0 {
                return i;
            }
            width = next;
        }
        draft.chars().count()
    }

    /// The name the inspector shows for the selection: `data-name`, else the tag.
    fn draft_name(&self, id: &str) -> String {
        let Some(doc) = &self.document else {
            return String::new();
        };
        match doc.nodes.get(id) {
            Some(Node::Element(e)) => e
                .attributes
                .get(NAME_ATTRIBUTE)
                .cloned()
                .unwrap_or_else(|| e.tag.clone()),
            Some(Node::Text(t)) => {
                let s: String = t.text.trim().chars().take(40).collect();
                if s.is_empty() { "Text".into() } else { s }
            }
            None => String::new(),
        }
    }

    /// The text node the Text field edits for `id`: itself, or its first text
    /// descendant.
    fn text_target_for(&self, id: &str) -> Option<NodeId> {
        let doc = self.document.as_ref()?;
        match doc.nodes.get(id) {
            Some(Node::Text(_)) => Some(id.to_owned()),
            Some(Node::Element(_)) => {
                let index = doc.index();
                doc.descendants(&index, id)
                    .into_iter()
                    .find(|d| matches!(doc.nodes.get(d), Some(Node::Text(_))))
            }
            None => None,
        }
    }

    /// Fills the inspector drafts from the current selection.
    pub(crate) fn sync_drafts(&mut self) {
        self.drafts.clear();
        self.text_target = None;
        let Some(id) = self.selected.clone() else {
            return;
        };
        self.drafts
            .insert(InspectorField::Name, self.draft_name(&id));
        if let Some([x, y, w, h]) = self.node_rect(&id) {
            let fmt = |v: f32| format!("{v:.0}");
            self.drafts.insert(InspectorField::X, fmt(x));
            self.drafts.insert(InspectorField::Y, fmt(y));
            self.drafts.insert(InspectorField::W, fmt(w));
            self.drafts.insert(InspectorField::H, fmt(h));
        }
        self.text_target = self.text_target_for(&id);
        if let Some(target) = &self.text_target
            && let Some(doc) = &self.document
            && let Some(Node::Text(t)) = doc.nodes.get(target)
        {
            self.drafts.insert(InspectorField::Text, t.text.clone());
        }
    }

    /// Applies one inspector field's draft as a persisted transaction.
    ///
    /// # Errors
    /// Why the value was refused (not a number, nothing selected, apply failed).
    pub(crate) fn apply_field(&mut self, field: InspectorField, value: &str) -> Result<(), String> {
        let id = self
            .selected
            .clone()
            .ok_or_else(|| "nothing is selected".to_owned())?;
        let rect = self.node_rect(&id);
        let number = |s: &str| -> Result<f32, String> {
            s.trim()
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| format!("`{s}` is not a number"))
        };
        let tx = match field {
            InspectorField::Name => {
                let mut attributes = BTreeMap::new();
                let value = value.trim();
                attributes.insert(
                    NAME_ATTRIBUTE.into(),
                    (!value.is_empty()).then(|| value.to_owned()),
                );
                Transaction::new(
                    "Rename frame",
                    vec![Operation::NodePatch {
                        id: id.clone(),
                        patch: NodePatch::Element {
                            tag: None,
                            attributes,
                            styles: BTreeMap::new(),
                        },
                    }],
                )
            }
            InspectorField::W | InspectorField::H => {
                let rect = rect.ok_or_else(|| "the selection has no size".to_owned())?;
                let v = number(value)?;
                let (w, h) = if field == InspectorField::W {
                    (v.max(1.0), rect[3])
                } else {
                    (rect[2], v.max(1.0))
                };
                self.resize_tx(&id, w, h)
            }
            InspectorField::X | InspectorField::Y => {
                let rect = rect.ok_or_else(|| "the selection has no position".to_owned())?;
                let v = number(value)?;
                let (x, y) = if field == InspectorField::X {
                    (v, rect[1])
                } else {
                    (rect[0], v)
                };
                self.move_tx(&id, rect, x, y)
            }
            InspectorField::Text => {
                let target = self
                    .text_target
                    .clone()
                    .ok_or_else(|| "the selection has no text".to_owned())?;
                Transaction::new(
                    "Edit text",
                    vec![Operation::NodePatch {
                        id: target,
                        patch: NodePatch::Text {
                            text: value.to_owned(),
                        },
                    }],
                )
            }
        };
        self.apply_tx(tx, true)
    }

    /// The transaction that moves `id` so its box starts at (`x`, `y`).
    fn move_tx(&self, id: &str, rect: [f32; 4], x: f32, y: f32) -> Transaction {
        let doc = self.document.as_ref().expect("document for move");
        let el = doc.element(id).expect("element for move");
        self.move_styles_tx(id, el, rect, x, y, "Move frame")
    }

    fn move_styles_tx(
        &self,
        id: &str,
        el: &ElementNode,
        rect: [f32; 4],
        x: f32,
        y: f32,
        label: &str,
    ) -> Transaction {
        let parent_origin = el
            .parent_id
            .as_deref()
            .and_then(|p| self.node_rect(p))
            .map_or((0.0, 0.0), |r| (r[0], r[1]));
        let base = |key: &str, _axis: usize, fallback: f32| -> f32 {
            el.styles
                .get(key)
                .and_then(|v| parse_px(v))
                .unwrap_or(fallback)
        };
        let dx = x - rect[0];
        let dy = y - rect[1];
        let left = base("left", 0, rect[0] - parent_origin.0) + dx;
        let top = base("top", 1, rect[1] - parent_origin.1) + dy;
        let mut styles: BTreeMap<String, Option<String>> = BTreeMap::new();
        let positioned = el.styles.get("position").is_some_and(|p| p != "static");
        if !positioned {
            // Without a positioned scheme `left`/`top` do nothing; the sprint's
            // frames are absolute or become so here (see the report's gaps).
            styles.insert("position".into(), Some("absolute".into()));
        }
        styles.insert("left".into(), Some(format!("{left:.1}px")));
        styles.insert("top".into(), Some(format!("{top:.1}px")));
        Transaction::new(
            label,
            vec![Operation::NodePatch {
                id: id.to_owned(),
                patch: NodePatch::Element {
                    tag: None,
                    attributes: BTreeMap::new(),
                    styles,
                },
            }],
        )
    }

    /// The transaction that resizes `id` to (`w`, `h`) points.
    fn resize_tx(&self, id: &str, w: f32, h: f32) -> Transaction {
        let mut styles: BTreeMap<String, Option<String>> = BTreeMap::new();
        styles.insert("width".into(), Some(format!("{:.1}px", w.max(1.0))));
        styles.insert("height".into(), Some(format!("{:.1}px", h.max(1.0))));
        Transaction::new(
            "Resize frame",
            vec![Operation::NodePatch {
                id: id.to_owned(),
                patch: NodePatch::Element {
                    tag: None,
                    attributes: BTreeMap::new(),
                    styles,
                },
            }],
        )
    }

    /// Applies `tx` through the service (persisted) or to the in-memory
    /// document (no service), then relayouts. `record` pushes the inverse on
    /// this window's undo stack.
    fn apply_tx(&mut self, tx: Transaction, record: bool) -> Result<(), String> {
        let inverse = self.apply_tx_inner(tx)?;
        if record {
            self.undo_stack.push(inverse);
            self.redo_stack.clear();
        }
        Ok(())
    }

    /// Applies `tx` and returns its inverse, relayouting afterwards.
    fn apply_tx_inner(&mut self, tx: Transaction) -> Result<Transaction, String> {
        let inverse = if let (Some(service), Some(design)) = (&self.service, &self.design_id) {
            let applied = service.apply(design, &tx).map_err(|e| e.to_string())?;
            self.revision = applied.revision_after;
            let (_, doc) = service.document(design).map_err(|e| e.to_string())?;
            self.document = Some(doc);
            applied.inverse
        } else {
            let doc = self
                .document
                .clone()
                .ok_or_else(|| "no design is open".to_owned())?;
            let result = doc.apply(&tx).map_err(|e| e.to_string())?;
            self.document = Some(result.document);
            result.inverse
        };
        self.refresh_layout();
        let selected = self.selected.clone();
        self.sync_drafts();
        self.selected = selected;
        Ok(inverse)
    }

    /// Undoes the window's last edit, recording the redo transaction.
    pub(crate) fn undo(&mut self) -> bool {
        let Some(inverse) = self.undo_stack.pop() else {
            return false;
        };
        match self.apply_tx_inner(inverse) {
            Ok(redo_tx) => {
                self.redo_stack.push(redo_tx);
                true
            }
            Err(_) => false,
        }
    }

    /// Redoes the last undone edit.
    pub(crate) fn redo(&mut self) -> bool {
        let Some(tx) = self.redo_stack.pop() else {
            return false;
        };
        match self.apply_tx_inner(tx) {
            Ok(inverse) => {
                self.undo_stack.push(inverse);
                true
            }
            Err(_) => false,
        }
    }

    /// Holds or releases the space-bar pan modifier.
    pub(crate) fn set_space(&mut self, held: bool) {
        self.space_held = held;
    }

    /// A pointer press at screen (`x`, `y`). Returns true when the window should redraw.
    pub(crate) fn press(&mut self, x: f32, y: f32) -> bool {
        if let Some(rect) = self.retry_rect
            && rect.contains(x, y)
        {
            // The caller (the canvas window) retries the load; see `take_retry`.
            self.retry_rect = None;
            self.error = Some(RETRY_MARKER.into());
            return true;
        }
        for (field, rect) in &self.field_rects {
            if rect.contains(x, y) {
                let caret = self.caret_at_x(*field, *rect, x);
                self.focused_field = Some(*field);
                self.caret = caret;
                self.sel_anchor = Some(caret);
                self.field_dragging = true;
                return true;
            }
        }
        if let Some(rect) = self.export_rect
            && rect.contains(x, y)
        {
            // The window runs the export in the project's code window; see
            // `take_export`.
            self.export_pressed = true;
            return true;
        }
        if let Some(rect) = self.new_frame_rect
            && rect.contains(x, y)
        {
            return self.add_frame();
        }
        self.focused_field = None;
        let origin = (self.canvas_rect.x, self.canvas_rect.y);
        if !self.canvas_rect.contains(x, y) {
            return false;
        }
        let page = self.camera.to_page(origin, x, y);
        if self.space_held {
            self.drag = Some(Drag::Pan {
                start: (x, y),
                pan0: self.camera.pan,
            });
            return true;
        }
        // The resize handle: the selection's south-east corner, on screen.
        if let Some(id) = self.selected.clone()
            && self.canvas_rect.contains(x, y)
            && let Some(rect) = self.node_rect(&id)
        {
            let handle = selection_handle(self.camera, origin, rect);
            if handle.contains(x, y) {
                self.drag = Some(Drag::Resize {
                    node: id,
                    rect0: rect,
                    start: page,
                });
                return true;
            }
        }
        match self.hit_test(page) {
            Some(id) => {
                self.select(Some(id.clone()));
                let rect = self.node_rect(&id).unwrap_or([page.0, page.1, 0.0, 0.0]);
                self.drag = Some(Drag::Move {
                    node: id,
                    rect0: rect,
                    start: page,
                });
            }
            None => {
                self.select(None);
                self.drag = Some(Drag::Pan {
                    start: (x, y),
                    pan0: self.camera.pan,
                });
            }
        }
        true
    }

    /// A pointer move at screen (`x`, `y`); pans the camera or previews a move/resize.
    pub(crate) fn drag_to(&mut self, x: f32, y: f32) -> bool {
        if self.field_dragging
            && let Some(field) = self.focused_field
            && let Some((_, rect)) = self.field_rects.iter().find(|(f, _)| *f == field)
        {
            let rect = *rect;
            self.caret = self.caret_at_x(field, rect, x);
            return true;
        }
        let origin = (self.canvas_rect.x, self.canvas_rect.y);
        match &self.drag {
            Some(Drag::Pan { start, pan0 }) => {
                let (start, pan0) = (*start, *pan0);
                self.camera.pan = (pan0.0 + (x - start.0), pan0.1 + (y - start.1));
            }
            Some(Drag::Move { node, rect0, start }) => {
                let (node, rect0, start) = (node.clone(), *rect0, *start);
                let page = self.camera.to_page(origin, x, y);
                let preview = [
                    rect0[0] + (page.0 - start.0),
                    rect0[1] + (page.1 - start.1),
                    rect0[2],
                    rect0[3],
                ];
                self.drag_preview = Some((node, preview));
            }
            Some(Drag::Resize { node, rect0, start }) => {
                let (node, rect0, start) = (node.clone(), *rect0, *start);
                let page = self.camera.to_page(origin, x, y);
                let preview = [
                    rect0[0],
                    rect0[1],
                    (rect0[2] + (page.0 - start.0)).max(1.0),
                    (rect0[3] + (page.1 - start.1)).max(1.0),
                ];
                self.drag_preview = Some((node, preview));
            }
            None => return false,
        }
        true
    }

    /// A pointer release: commits a move/resize as one transaction.
    pub(crate) fn release(&mut self) -> bool {
        if self.field_dragging {
            self.field_dragging = false;
            return true;
        }
        let Some(drag) = self.drag.take() else {
            return false;
        };
        let preview = self.drag_preview.take();
        match (drag, preview) {
            (Drag::Move { node, rect0, .. }, Some((_, [x, y, _, _]))) => {
                if let Some(tx) = self.preview_move_tx(&node, rect0, x, y) {
                    let _ = self.apply_tx(tx, true);
                }
            }
            (Drag::Resize { node, .. }, Some((_, [_, _, w, h]))) => {
                let tx = self.resize_tx(&node, w, h);
                let _ = self.apply_tx(tx, true);
            }
            _ => {}
        }
        true
    }

    fn preview_move_tx(&self, id: &str, rect: [f32; 4], x: f32, y: f32) -> Option<Transaction> {
        let el = self.document.as_ref()?.element(id)?;
        Some(self.move_styles_tx(id, el, rect, x, y, "Move frame"))
    }

    /// Whether the press on the Retry button is waiting (set by [`press`](Self::press)).
    pub(crate) fn take_retry(&mut self) -> bool {
        if self.error.as_deref() == Some(RETRY_MARKER) {
            self.error = None;
            true
        } else {
            false
        }
    }

    /// Takes the waiting Export Svelte press, if [`press`](Self::press) hit
    /// the button: the selected frame's node id (or `None` for the whole
    /// design, with an empty name so the file falls back to `CanvasExport`)
    /// and the frame's inspector name. The caller resolves the output path
    /// from its project and opens the written file (B15, B16).
    pub(crate) fn take_export(&mut self) -> Option<CanvasExportPress> {
        if !self.export_pressed {
            return None;
        }
        self.export_pressed = false;
        let root = self.selected.clone();
        let frame_name = match &root {
            Some(_) => self
                .drafts
                .get(&InspectorField::Name)
                .cloned()
                .unwrap_or_default(),
            None => String::new(),
        };
        Some(CanvasExportPress { root, frame_name })
    }

    /// A mouse-wheel step at screen (`x`, `y`): zoom around the cursor.
    pub(crate) fn wheel(&mut self, x: f32, y: f32, delta: f32) -> bool {
        if !self.canvas_rect.contains(x, y) {
            return false;
        }
        let origin = (self.canvas_rect.x, self.canvas_rect.y);
        let factor = if delta > 0.0 { 1.0 / 1.1 } else { 1.1 };
        self.camera.zoom_at(origin, x, y, self.camera.zoom * factor);
        true
    }

    /// A key press inside the focused inspector field: typing at the caret, arrows and
    /// Home/End move it (Shift extends the selection), ⌘A selects all, Tab applies the field
    /// and moves focus, Enter applies and leaves, Escape leaves without applying.
    fn key_in_field(&mut self, field: InspectorField, key: CanvasKey) -> bool {
        fn byte_of(text: &str, idx: usize) -> usize {
            text.char_indices().nth(idx).map_or(text.len(), |(b, _)| b)
        }
        let len = self.drafts.get(&field).map_or(0, |d| d.chars().count());
        self.caret = self.caret.min(len);
        if let Some(anchor) = self.sel_anchor {
            self.sel_anchor = Some(anchor.min(len));
        }
        match key {
            CanvasKey::Char(c) if c != '\n' && c != '\r' => {
                let range = self.selection_range();
                let draft = self.drafts.entry(field).or_default();
                if let Some((lo, hi)) = range {
                    let (b0, b1) = (byte_of(draft, lo), byte_of(draft, hi));
                    draft.replace_range(b0..b1, "");
                    self.caret = lo;
                }
                let at = byte_of(draft, self.caret);
                draft.insert(at, c);
                self.caret += 1;
                self.sel_anchor = None;
            }
            CanvasKey::Backspace => {
                let range = self.selection_range();
                let draft = self.drafts.entry(field).or_default();
                if let Some((lo, hi)) = range {
                    let (b0, b1) = (byte_of(draft, lo), byte_of(draft, hi));
                    draft.replace_range(b0..b1, "");
                    self.caret = lo;
                } else if self.caret > 0 {
                    let (b0, b1) = (byte_of(draft, self.caret - 1), byte_of(draft, self.caret));
                    draft.replace_range(b0..b1, "");
                    self.caret -= 1;
                }
                self.sel_anchor = None;
            }
            CanvasKey::Delete => {
                let range = self.selection_range();
                let draft = self.drafts.entry(field).or_default();
                if let Some((lo, hi)) = range {
                    let (b0, b1) = (byte_of(draft, lo), byte_of(draft, hi));
                    draft.replace_range(b0..b1, "");
                    self.caret = lo;
                } else if self.caret < len {
                    let (b0, b1) = (byte_of(draft, self.caret), byte_of(draft, self.caret + 1));
                    draft.replace_range(b0..b1, "");
                }
                self.sel_anchor = None;
            }
            CanvasKey::Left(extend) => {
                if extend {
                    if self.sel_anchor.is_none() {
                        self.sel_anchor = Some(self.caret);
                    }
                    self.caret = self.caret.saturating_sub(1);
                } else if let Some((lo, _)) = self.selection_range() {
                    self.caret = lo;
                    self.sel_anchor = None;
                } else {
                    self.caret = self.caret.saturating_sub(1);
                    self.sel_anchor = None;
                }
            }
            CanvasKey::Right(extend) => {
                if extend {
                    if self.sel_anchor.is_none() {
                        self.sel_anchor = Some(self.caret);
                    }
                    self.caret = (self.caret + 1).min(len);
                } else if let Some((_, hi)) = self.selection_range() {
                    self.caret = hi;
                    self.sel_anchor = None;
                } else {
                    self.caret = (self.caret + 1).min(len);
                    self.sel_anchor = None;
                }
            }
            CanvasKey::Home(extend) => {
                if extend && self.sel_anchor.is_none() {
                    self.sel_anchor = Some(self.caret);
                }
                self.caret = 0;
                if !extend {
                    self.sel_anchor = None;
                }
            }
            CanvasKey::End(extend) => {
                if extend && self.sel_anchor.is_none() {
                    self.sel_anchor = Some(self.caret);
                }
                self.caret = len;
                if !extend {
                    self.sel_anchor = None;
                }
            }
            CanvasKey::SelectAll => {
                self.sel_anchor = Some(0);
                self.caret = len;
            }
            CanvasKey::Tab(backward) => {
                let value = self.drafts.get(&field).cloned().unwrap_or_default();
                let _ = self.apply_field(field, &value);
                let order = self.field_order();
                let at = order.iter().position(|f| *f == field).unwrap_or(0);
                let next = if backward {
                    order[(at + order.len() - 1) % order.len()]
                } else {
                    order[(at + 1) % order.len()]
                };
                self.focus_field_end(next);
            }
            CanvasKey::Enter => {
                let value = self.drafts.get(&field).cloned().unwrap_or_default();
                self.focused_field = None;
                self.sel_anchor = None;
                let _ = self.apply_field(field, &value);
            }
            CanvasKey::Escape => {
                self.focused_field = None;
                self.sel_anchor = None;
                self.sync_drafts();
            }
            _ => {}
        }
        true
    }

    /// A key press. Returns true when the window should redraw.
    pub(crate) fn key(&mut self, key: CanvasKey) -> bool {
        if let Some(field) = self.focused_field {
            return self.key_in_field(field, key);
        }
        match key {
            CanvasKey::Char('+') | CanvasKey::Char('=') => {
                let c = self.canvas_rect;
                self.camera.zoom_at(
                    (c.x, c.y),
                    c.x + c.w / 2.0,
                    c.y + c.h / 2.0,
                    self.camera.zoom * 1.2,
                );
            }
            CanvasKey::Char('-') => {
                let c = self.canvas_rect;
                self.camera.zoom_at(
                    (c.x, c.y),
                    c.x + c.w / 2.0,
                    c.y + c.h / 2.0,
                    self.camera.zoom / 1.2,
                );
            }
            CanvasKey::Char('0') => self.camera = Camera::default(),
            CanvasKey::Undo => return self.undo(),
            CanvasKey::Redo => return self.redo(),
            _ => return false,
        }
        true
    }
}

/// Marker stored in `error` while a Retry press waits for the window to reload.
pub(crate) const RETRY_MARKER: &str = "\u{1}retry";

/// The insert transaction for one new top-level frame (the seed page and New frame).
fn frame_insert_tx(id: &str, name: &str, x: f32, y: f32, w: f32, h: f32) -> Transaction {
    Transaction::new(
        "New frame",
        vec![Operation::NodeInsert {
            node: Node::Element(ElementNode {
                id: id.to_owned(),
                parent_id: None,
                order: 1.0,
                namespace: Namespace::Html,
                tag: "div".into(),
                attributes: BTreeMap::from([(NAME_ATTRIBUTE.into(), name.to_owned())]),
                styles: BTreeMap::from([
                    ("position".into(), "absolute".into()),
                    ("left".into(), format!("{x:.1}px")),
                    ("top".into(), format!("{y:.1}px")),
                    ("width".into(), format!("{w:.1}px")),
                    ("height".into(), format!("{h:.1}px")),
                    ("background".into(), "#ffffff".into()),
                ]),
            }),
        }],
    )
}

/// The selection's resize handle (screen rect at the box's south-east corner).
pub(crate) fn selection_handle(camera: Camera, origin: (f32, f32), rect: [f32; 4]) -> Rect {
    let se = camera.to_screen(origin, [rect[0] + rect[2], rect[1] + rect[3], 0.0, 0.0]);
    Rect::new(se.x - 5.0, se.y - 5.0, 10.0, 10.0)
}

fn parse_px(value: &str) -> Option<f32> {
    value.trim().trim_end_matches("px").trim().parse().ok()
}

fn paint_box(b: &LaidBox, styled: &StyledTree) -> PaintBox {
    let node = styled.nodes.get(b.styled);
    let style = node.map(|n| &n.style);
    let bg = style.and_then(|s| {
        s.background_color
            .is_visible()
            .then_some(s.background_color)
    });
    let radius = style
        .and_then(|s| s.radius.first())
        .and_then(|l| l.fixed())
        .unwrap_or(0.0)
        .max(0.0);
    let (fg, font_size, kind) = match &b.content {
        Content::Text(run) | Content::Field(run) => (
            run.base.color,
            run.base.size,
            PaintKind::Text(run.text.clone()),
        ),
        Content::Image { src } => (Rgba::BLACK, 12.0, PaintKind::Image(src.clone())),
        Content::Svg => (Rgba::BLACK, 12.0, PaintKind::Svg),
        Content::Box => (
            style.map_or(Rgba::BLACK, |s| s.color),
            style.map_or(16.0, |s| s.font_size),
            PaintKind::Box,
        ),
    };
    let border = style.and_then(|s| {
        (s.border.left.width > 0.0
            && s.border.left.style != meru_canvas_css::style::BorderStyle::None
            && s.border.left.color.is_visible())
        .then_some((s.border.left.color, s.border.left.width))
    });
    PaintBox {
        node: node.and_then(|n| n.node_id().map(str::to_owned)),
        rect: b.rect,
        bg,
        border,
        radius,
        fg,
        font_size,
        kind,
    }
}

/// Measures text for layout with CPUI's default font system.
struct ApproxHost {
    fonts: Option<FontSystem>,
}

impl Host for ApproxHost {
    fn measure_text(&mut self, run: &TextRun, max_width: Option<f32>) -> (f32, f32) {
        let size = run.base.size.max(1.0);
        let line = run.base.line_height.max(size);
        let width = match &self.fonts {
            Some(fonts) => run
                .text
                .split('\n')
                .map(|part| fonts.measure(Font::ui(size), part))
                .fold(0.0f32, f32::max),
            None => run.text.chars().count() as f32 * size * 0.5,
        };
        let height = match max_width {
            Some(max) if max > 0.0 && width > max => (width / max).ceil() * line,
            _ => line * run.text.matches('\n').count().max(1) as f32,
        };
        (width, height)
    }

    fn image_size(&mut self, _src: &str) -> Option<(f32, f32)> {
        None
    }
}

/// A small design for tests and snapshots: one page-sized frame holding a
/// coloured card and a line of text.
#[cfg(test)]
pub(crate) fn sample_document() -> Document {
    let json = r##"{
      "model":"web","schemaVersion":3,"id":"sample","name":"Sample",
      "nodes":{
        "page":{"kind":"element","id":"page","parentId":null,"order":1,"namespace":"html","tag":"div",
          "attributes":{"data-name":"Page"},
          "styles":{"position":"absolute","left":"0px","top":"0px","width":"800px","height":"600px","background":"#f5f5f5"}},
        "card":{"kind":"element","id":"card","parentId":"page","order":1,"namespace":"html","tag":"div",
          "attributes":{"data-name":"Card"},
          "styles":{"position":"absolute","left":"40px","top":"60px","width":"200px","height":"120px","background":"#3574f0","border-radius":"8px"}},
        "label":{"kind":"text","id":"label","parentId":"card","order":1,"text":"Hello Canvas"},
        "note":{"kind":"element","id":"note","parentId":"page","order":2,"namespace":"html","tag":"p",
          "attributes":{"data-name":"Note"},
          "styles":{"position":"absolute","left":"40px","top":"220px","width":"300px","height":"40px","color":"#222222","font-size":"16px"}}
      },
      "roots":["page"],"stylesheets":{},"stylesheetOrder":[],"components":{},"instances":{},
      "metadata":{"createdAt":1,"updatedAt":2,"page":{"width":800,"height":600}}
    }"##;
    Document::parse(json).expect("sample document parses")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui_with_sample() -> CanvasUi {
        let mut ui = CanvasUi::new();
        ui.load_document(sample_document());
        ui.canvas_rect = Rect::new(0.0, 0.0, 900.0, 600.0);
        ui
    }

    #[test]
    fn boxes_include_the_card_and_its_text() {
        let ui = ui_with_sample();
        assert!(
            ui.node_rect("card").is_some(),
            "card laid out: {:?}",
            ui.node_rects.keys().collect::<Vec<_>>()
        );
        assert!(
            ui.boxes
                .iter()
                .any(|b| matches!(&b.kind, PaintKind::Text(t) if t.contains("Hello Canvas"))),
            "text painted: {:?}",
            ui.boxes.iter().map(|b| &b.kind).collect::<Vec<_>>()
        );
    }

    /// A fresh design opens with one seeded page frame selected instead of a blank page (owner
    /// live check, sprint 007): the inspector never says "select a frame" with nothing to select.
    #[test]
    fn a_fresh_design_opens_with_a_seeded_page_frame() {
        let dir = tempfile::tempdir().expect("temp");
        let project = dir.path().join("app");
        std::fs::create_dir_all(&project).expect("project");
        let db_path = dir.path().join("canvas.db");
        let mut links = BTreeMap::new();
        let mut ui = CanvasUi::new();
        ui.load(&project, &db_path, &mut links).expect("load");
        let doc = ui.document.as_ref().expect("doc");
        assert_eq!(doc.ordered_roots().len(), 1, "one seeded frame");
        assert_eq!(ui.selected.as_deref(), Some("page-1"));
        assert!(ui.node_rect("page-1").is_some(), "seeded frame laid out");
        // Reopening the same project does not seed a second frame.
        let mut again = CanvasUi::new();
        again.load(&project, &db_path, &mut links).expect("reload");
        assert_eq!(
            again.document.as_ref().expect("doc").ordered_roots().len(),
            1
        );
    }

    /// The inspector's New frame button adds and selects a frame (B18 empty state).
    #[test]
    fn new_frame_button_adds_and_selects_a_frame() {
        let mut ui = ui_with_sample();
        ui.new_frame_rect = Some(Rect::new(10.0, 10.0, 100.0, 28.0));
        let before = ui.document.as_ref().expect("doc").node_count();
        assert!(ui.press(20.0, 20.0));
        let doc = ui.document.as_ref().expect("doc");
        assert_eq!(doc.node_count(), before + 1);
        assert!(ui.selected.is_some(), "the new frame is selected");
        assert!(ui.node_rect(ui.selected.as_deref().unwrap_or("")).is_some());
    }

    /// The focused field has a caret: typing inserts there, arrows/Home/End move it, Shift
    /// extends the selection, ⌘A selects all, and Tab applies and moves focus (owner live
    /// check: no visible cursor, no selection, no Tab movement).
    #[test]
    fn inspector_field_caret_selection_and_tab() {
        let mut ui = ui_with_sample();
        ui.select(Some("card".into()));
        ui.focus_field_end(InspectorField::Name);
        assert_eq!(ui.focused_field, Some(InspectorField::Name));
        assert_eq!(ui.caret, 4, "caret at the end of Card");
        ui.key(CanvasKey::Char('!'));
        assert_eq!(
            ui.drafts.get(&InspectorField::Name).map(String::as_str),
            Some("Card!")
        );
        ui.key(CanvasKey::Left(false));
        ui.key(CanvasKey::Char('x'));
        assert_eq!(
            ui.drafts.get(&InspectorField::Name).map(String::as_str),
            Some("Cardx!")
        );
        assert_eq!(ui.caret, 5);
        // Shift+Right selects the last character; typing replaces it.
        ui.key(CanvasKey::Right(true));
        assert_eq!(ui.selection_range(), Some((5, 6)));
        ui.key(CanvasKey::Char('?'));
        assert_eq!(
            ui.drafts.get(&InspectorField::Name).map(String::as_str),
            Some("Cardx?")
        );
        // ⌘A selects all; typing replaces everything.
        ui.key(CanvasKey::SelectAll);
        assert_eq!(ui.selection_range(), Some((0, 6)));
        ui.key(CanvasKey::Char('Z'));
        assert_eq!(
            ui.drafts.get(&InspectorField::Name).map(String::as_str),
            Some("Z")
        );
        // Home/End and Delete.
        ui.key(CanvasKey::Char('a'));
        ui.key(CanvasKey::Home(false));
        assert_eq!(ui.caret, 0);
        ui.key(CanvasKey::Delete);
        assert_eq!(
            ui.drafts.get(&InspectorField::Name).map(String::as_str),
            Some("a")
        );
        ui.key(CanvasKey::End(false));
        assert_eq!(ui.caret, 1);
        // Tab applies Name and focuses X; Shift+Tab goes back.
        ui.key(CanvasKey::Tab(false));
        assert_eq!(ui.focused_field, Some(InspectorField::X), "Tab moves to X");
        ui.key(CanvasKey::Tab(true));
        assert_eq!(
            ui.focused_field,
            Some(InspectorField::Name),
            "Shift+Tab moves back"
        );
    }

    #[test]
    fn inspector_move_resize_and_text_persist_through_the_service() {
        let dir = tempfile::tempdir().expect("temp db");
        let db_path = dir.path().join("canvas.db");
        let service = CanvasService::open(&db_path).expect("service");
        let mut links = BTreeMap::new();
        let summary = service
            .open_or_create_for_project(Path::new("/tmp/demo"), &mut links)
            .expect("create design");
        let mut doc = sample_document_in(&service, &summary.id);
        let mut ui = CanvasUi::new();
        ui.load_document(doc.clone());
        ui.attach_service_for_test(service, summary.id.clone(), summary.revision);
        ui.canvas_rect = Rect::new(0.0, 0.0, 900.0, 600.0);

        ui.select(Some("card".into()));
        assert_eq!(
            ui.drafts.get(&InspectorField::W).map(String::as_str),
            Some("200")
        );
        ui.apply_field(InspectorField::W, "260")
            .expect("resize via inspector");
        ui.apply_field(InspectorField::X, "70")
            .expect("move via inspector");
        ui.apply_field(InspectorField::Name, "Hero")
            .expect("rename via inspector");
        ui.apply_field(InspectorField::Text, "Edited text")
            .expect("edit text");

        let service = ui.service.as_ref().expect("service attached");
        let (_, saved) = service.document(&summary.id).expect("reload");
        let card = saved.element("card").expect("card saved");
        assert_eq!(
            card.styles.get("width").map(String::as_str),
            Some("260.0px")
        );
        assert_eq!(card.styles.get("left").map(String::as_str), Some("70.0px"));
        assert_eq!(
            card.attributes.get(NAME_ATTRIBUTE).map(String::as_str),
            Some("Hero")
        );
        match saved.nodes.get("label") {
            Some(Node::Text(t)) => assert_eq!(t.text, "Edited text"),
            other => panic!("label saved: {other:?}"),
        }
        doc = saved;
        let _ = doc;
    }

    /// Seeds the sample nodes into the service's design through a transaction,
    /// the way the window's first edit would.
    fn sample_document_in(service: &CanvasService, design: &str) -> Document {
        let doc = sample_document();
        let mut nodes: Vec<Node> = doc.nodes.values().cloned().collect();
        // Parents before children, so each insert finds its parent.
        fn depth(doc: &Document, node: &Node) -> usize {
            let mut d = 0;
            let mut cur = node.parent_id().map(str::to_owned);
            while let Some(id) = cur {
                d += 1;
                cur = doc
                    .nodes
                    .get(&id)
                    .and_then(|n| n.parent_id().map(str::to_owned));
            }
            d
        }
        nodes.sort_by_key(|n| depth(&doc, n));
        let ops = nodes
            .into_iter()
            .map(|node| Operation::NodeInsert { node })
            .collect();
        service
            .apply(design, &Transaction::new("Seed sample", ops))
            .expect("seed");
        service.document(design).expect("seeded").1
    }

    #[test]
    fn drag_move_and_resize_commit_one_transaction() {
        let mut ui = ui_with_sample();
        // Card at page (40,60) 200x120, camera at default pan (24,24) zoom 1:
        // its centre is screen (164,144).
        ui.press(164.0, 144.0);
        assert_eq!(ui.selected.as_deref(), Some("card"));
        ui.drag_to(214.0, 174.0);
        ui.release();
        let doc = ui.document.as_ref().expect("doc");
        let card = doc.element("card").expect("card");
        assert_eq!(card.styles.get("left").map(String::as_str), Some("90.0px"));
        assert_eq!(card.styles.get("top").map(String::as_str), Some("90.0px"));

        // Resize handle at the card's new south-east corner: page (290,210) -> screen (314,234).
        ui.press(314.0, 234.0);
        ui.drag_to(354.0, 254.0);
        ui.release();
        let doc = ui.document.as_ref().expect("doc");
        let card = doc.element("card").expect("card");
        assert_eq!(
            card.styles.get("width").map(String::as_str),
            Some("240.0px")
        );
        assert_eq!(
            card.styles.get("height").map(String::as_str),
            Some("140.0px")
        );
    }

    #[test]
    fn space_drag_pans_and_wheel_zooms_at_the_cursor() {
        let mut ui = ui_with_sample();
        let pan0 = ui.camera.pan;
        ui.set_space(true);
        ui.press(100.0, 100.0);
        ui.drag_to(160.0, 130.0);
        ui.release();
        assert_eq!(ui.camera.pan, (pan0.0 + 60.0, pan0.1 + 30.0));
        assert_eq!(ui.selected, None, "pan does not select");

        let before = ui.camera.to_page((0.0, 0.0), 200.0, 200.0);
        ui.wheel(200.0, 200.0, -1.0);
        let after = ui.camera.to_page((0.0, 0.0), 200.0, 200.0);
        assert!(ui.camera.zoom > 1.0);
        assert!((before.0 - after.0).abs() < 0.01 && (before.1 - after.1).abs() < 0.01);
    }

    #[test]
    fn undo_and_redo_walk_the_window_edits() {
        let mut ui = ui_with_sample();
        ui.select(Some("card".into()));
        ui.apply_field(InspectorField::W, "300").expect("resize");
        assert!(ui.key(CanvasKey::Undo), "undo runs");
        let doc = ui.document.as_ref().expect("doc");
        assert_eq!(
            doc.element("card")
                .and_then(|e| e.styles.get("width"))
                .map(String::as_str),
            Some("200px"),
            "undo restored the width"
        );
        assert!(ui.key(CanvasKey::Redo), "redo runs");
        let doc = ui.document.as_ref().expect("doc");
        assert_eq!(
            doc.element("card")
                .and_then(|e| e.styles.get("width"))
                .map(String::as_str),
            Some("300.0px")
        );
    }
}
