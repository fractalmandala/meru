//! Typed wire protocol structs and enums for the `meru-design` daemon and
//! browser bridge contract.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Detected project framework kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectKind {
    /// A `@sveltejs/kit` project.
    #[serde(rename = "sveltekit")]
    Sveltekit,
    /// A `vite` + `svelte` project.
    #[serde(rename = "vite-svelte")]
    ViteSvelte,
    /// An unrecognized project layout.
    #[serde(rename = "unknown", other)]
    Unknown,
}

/// Summary of an opened project returned by `project.open`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInfo {
    /// Detected framework kind.
    pub kind: ProjectKind,
    /// Canonical or resolved project root path.
    pub root: String,
    /// Discovered `SvelteKit` pages.
    #[serde(default)]
    pub pages: Vec<PageInfo>,
    /// Discovered Svelte components.
    #[serde(default)]
    pub components: Vec<ComponentInfo>,
}

/// Metadata for a single `SvelteKit` route page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageInfo {
    /// URL route path, e.g. `/about` or `/blog/[slug]`.
    pub route: String,
    /// Project-relative `+page.svelte` path, or `None` for non-Svelte endpoints.
    #[serde(default)]
    pub file: Option<String>,
    /// Whether the route contains dynamic segments (`[param]`).
    #[serde(default)]
    pub dynamic: bool,
}

/// Metadata for a discovered Svelte component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentInfo {
    /// Display name of the component.
    pub name: String,
    /// Project-relative path to the `.svelte` file.
    pub file: String,
    /// Optional component category or folder grouping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

/// Source-mapped element reference matching `Ref` in `engine/contract.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementRef {
    /// Project-relative path, e.g. `src/routes/+page.svelte`.
    pub file: String,
    /// 1-based line of the opening tag.
    pub line: u32,
    /// 1-based column of the opening tag.
    pub col: u32,
    /// Lowercase tag name, e.g. `div`, `h1`, `img`.
    pub tag: String,
    /// Rendered text content on the canvas.
    #[serde(default)]
    pub text: String,
    /// Component instance name that rendered this element, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    /// Component instance locator (`Name|file:line:col`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fsi: Option<String>,
    /// Usage chain of the component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fsu: Option<String>,
    /// Copy index when one source line renders multiple items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub i: Option<u32>,
    /// CSS selector fallback when no `data-fs` mark is present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sel: Option<String>,
    /// Verbatim `data-fs` attribute (`file:line:col`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fs: Option<String>,
}

/// Tree node representing a DOM/component layer matching `Layer` in `engine/contract.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerNode {
    /// Source reference for this layer.
    #[serde(rename = "ref")]
    pub r#ref: ElementRef,
    /// Display name in the layer tree.
    pub name: String,
    /// Nesting depth in the tree.
    pub depth: u32,
    /// Whether the layer is currently selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<bool>,
    /// Whether the layer is floating.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floating: Option<bool>,
    /// Whether the layer is locked against selection/edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
    /// Whether the layer is hidden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// Copy index for repeated list items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub i: Option<u32>,
    /// Nested child layers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<LayerNode>>,
}

/// Mode for starting the marked Vite dev server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DevStartMode {
    /// Serve a full application route/page.
    Page,
    /// Serve an isolated component preview.
    Component,
}

/// Running dev server endpoint metadata returned by `dev.start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevServerInfo {
    /// Base URL of the running dev server.
    pub url: String,
    /// TCP port the dev server is listening on.
    pub port: u16,
}

/// Byte-range edit returned inside [`EditResult`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByteChange {
    /// Start byte offset in the original source.
    pub start: usize,
    /// End byte offset in the original source.
    pub end: usize,
    /// Replacement UTF-8 text.
    pub text: String,
}

/// Source edit result returned by `edit.apply`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditResult {
    /// Resulting file source code.
    pub code: String,
    /// Whether any source bytes changed.
    pub changed: bool,
    /// Individual byte-range replacements applied.
    #[serde(default)]
    pub changes: Vec<ByteChange>,
    /// Human-readable description of the edit.
    #[serde(default)]
    pub label: String,
}

/// Element inspection payload returned by `inspect.at`.
///
/// Extra engine fields are preserved in [`Self::extra`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InspectResult {
    /// Node kind (`"element"`, `"component"`, or `"special"`).
    pub kind: String,
    /// Element tag or component name.
    pub name: String,
    /// 1-based line number of the opening tag.
    pub line: u32,
    /// 1-based column number of the opening tag.
    pub col: u32,
    /// Static class tokens joined by spaces, or `None` if absent.
    #[serde(default)]
    pub classes: Option<String>,
    /// Whether the `class` attribute contains dynamic expressions.
    #[serde(default, rename = "classesDynamic")]
    pub classes_dynamic: bool,
    /// Whether the `class` attribute is entirely dynamic and locked.
    #[serde(default, rename = "classesLocked")]
    pub classes_locked: bool,
    /// Inspected attribute entries.
    #[serde(default)]
    pub attrs: Vec<serde_json::Value>,
    /// Element text when it holds plain text only.
    #[serde(default)]
    pub text: Option<String>,
    /// Whether text editing is locked due to expressions or child markup.
    #[serde(default, rename = "textLocked")]
    pub text_locked: bool,
    /// Whether child elements can be inserted into this node.
    #[serde(default, rename = "canHaveChildren")]
    pub can_have_children: bool,
    /// First child target location, if any.
    #[serde(default)]
    pub child: Option<serde_json::Value>,
    /// Previous sibling target location, if any.
    #[serde(default)]
    pub prev: Option<serde_json::Value>,
    /// Next sibling target location, if any.
    #[serde(default)]
    pub next: Option<serde_json::Value>,
    /// Parent target location, if any.
    #[serde(default)]
    pub parent: Option<serde_json::Value>,
    /// Additional engine-specific inspection fields.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Component prop descriptor returned by `inspect.props`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PropInfo {
    /// Prop identifier name.
    pub name: String,
    /// Default value expression or JSON value, if declared.
    #[serde(default)]
    pub default: Option<serde_json::Value>,
    /// Whether the prop is required.
    #[serde(default)]
    pub required: bool,
    /// Whether this entry represents a rest-props spread (`...rest`).
    #[serde(default)]
    pub rest: Option<bool>,
    /// Declared TypeScript type annotation, if present.
    #[serde(default, rename = "type")]
    pub r#type: Option<String>,
    /// Additional engine-specific prop metadata.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Top-level element outline entry returned by `inspect.outline`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutlineNode {
    /// 1-based line number.
    pub line: u32,
    /// 1-based column number.
    pub col: u32,
    /// Optional tag name when provided by the engine.
    #[serde(default)]
    pub tag: Option<String>,
    /// Optional display name when provided by the engine.
    #[serde(default)]
    pub name: Option<String>,
    /// Optional child outline nodes.
    #[serde(default)]
    pub children: Vec<OutlineNode>,
    /// Additional engine-specific outline fields.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Style patch payload sent in bridge `commit` and `live` messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StylePatch {
    /// Target element reference.
    #[serde(rename = "ref")]
    pub r#ref: ElementRef,
    /// Map of CSS property names to values.
    pub props: BTreeMap<String, String>,
    /// Human-readable label for undo/change history.
    pub label: String,
}

/// Pin comment placement coordinates returned by a `pin` bridge message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PinComment {
    /// Comment identifier.
    pub id: String,
    /// Normalized horizontal coordinate (`0.0..=1.0`).
    pub fx: f64,
    /// Normalized vertical coordinate (`0.0..=1.0`).
    pub fy: f64,
}

/// Log severity level emitted by bridge `log` messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// Informational message.
    Info,
    /// Warning message.
    Warn,
    /// Error message.
    Error,
}

/// Active interaction tool in the design canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    /// Element selection and manipulation tool.
    Select,
    /// Pin comment placement tool.
    Comment,
    /// Live interactive preview tool.
    Preview,
}

/// Comment pin specification sent via [`HostCommand::Pin`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PinSpec {
    /// Pin identifier.
    pub id: String,
    /// Normalized horizontal coordinate (`0.0..=1.0`).
    pub fx: f64,
    /// Normalized vertical coordinate (`0.0..=1.0`).
    pub fy: f64,
    /// Display number on the canvas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n: Option<u32>,
    /// Whether the comment thread is resolved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<bool>,
    /// Whether the comment is currently active/focused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    /// Whether this pin is an unsaved draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<bool>,
}

/// Initialization payload for [`HostCommand::Init`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostInit {
    /// Frame identifier assigned by the host.
    pub frame: String,
    /// Initial active tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<Tool>,
    /// Initial canvas zoom factor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f64>,
    /// Initial viewport height in CSS pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport_height: Option<f64>,
    /// Whether bridge instrumentation starts paused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<bool>,
    /// Whether the frame runs inside a multi-card canvas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<bool>,
    /// Whether the bridge should emit `layers` tree updates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub want_tree: Option<bool>,
}

/// Structured error payload emitted by the component harness (`harness-error`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessErrorPayload {
    /// Primary error message.
    #[serde(default)]
    pub message: String,
    /// Missing Svelte context name extracted from `Context "..." not found`, if any.
    #[serde(default, rename = "missingContext")]
    pub missing_context: Option<String>,
    /// Suggested parent component name (e.g. `AccordionRoot`), if found.
    #[serde(default, rename = "suggestedParent")]
    pub suggested_parent: Option<String>,
    /// Error message if automatic wrapping inside the sibling root also failed.
    #[serde(default, rename = "autoWrapError")]
    pub auto_wrap_error: Option<String>,
}

/// Rendered bounding box dimensions in CSS pixels emitted by [`BridgeMessage::DomState`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DomBox {
    /// Element bounding box width in CSS pixels.
    pub width: f64,
    /// Element bounding box height in CSS pixels.
    pub height: f64,
}

/// Matched CSS rule selector and declaration block emitted by [`BridgeMessage::DomState`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchedCssRule {
    /// Matched CSS selector text.
    pub selector: String,
    /// Formatted CSS declarations inside the rule block.
    pub declarations: String,
}

/// Message sent from the browser bridge to the host (`BridgeMessage` in `engine/contract.ts`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum BridgeMessage {
    /// Frame initialized and ready.
    Ready {
        /// Frame identifier.
        #[serde(default)]
        frame: String,
        /// Current page URL.
        url: String,
        /// Document title.
        title: String,
        /// Current route path.
        route: String,
        /// Document content height.
        height: f64,
    },
    /// Pointer hovered over an element (or left all elements).
    Hover {
        /// Hovered element reference, or `None`.
        #[serde(rename = "ref")]
        r#ref: Option<ElementRef>,
    },
    /// Element clicked/selected on the canvas.
    Select {
        /// Selected element reference.
        #[serde(rename = "ref")]
        r#ref: ElementRef,
        /// Whether additive selection modifier was held.
        #[serde(default)]
        add: bool,
        /// Whether parent-selection modifier was held.
        #[serde(default)]
        parent: bool,
    },
    /// Element double-clicked for inline editing.
    Dblclick {
        /// Double-clicked element reference.
        #[serde(rename = "ref")]
        r#ref: ElementRef,
    },
    /// Style gesture committed.
    Commit {
        /// Style patch to persist.
        patch: StylePatch,
    },
    /// Live style gesture update in progress.
    Live {
        /// Transient style patch.
        patch: StylePatch,
    },
    /// Full layer tree snapshot.
    Layers {
        /// Root layer nodes.
        layers: Vec<LayerNode>,
    },
    /// Comment pin placement update.
    Pin {
        /// Placed pin coordinates, or `None` if cancelled.
        comment: Option<PinComment>,
    },
    /// User requested navigation to another route.
    Navigate {
        /// Target route path.
        route: String,
    },
    /// Frame scroll position or height changed.
    Scroll {
        /// Vertical scroll offset.
        y: f64,
        /// Content height.
        h: f64,
    },
    /// Active route changed inside the frame.
    Route {
        /// New route path.
        route: String,
    },
    /// Diagnostic log forwarded from the bridge.
    Log {
        /// Log severity.
        level: LogLevel,
        /// Log text.
        message: String,
    },
    /// Computed CSS styles for the selected element.
    Computed {
        /// Target element reference, or `None`.
        #[serde(rename = "ref")]
        r#ref: Option<ElementRef>,
        /// Computed CSS property map.
        styles: BTreeMap<String, String>,
    },
    /// Live rendered DOM state, attributes, classes, matched CSS rules, and stylesheet options.
    #[serde(rename = "dom-state")]
    DomState {
        /// Target element reference, or `None`.
        #[serde(default, rename = "ref")]
        r#ref: Option<ElementRef>,
        /// Actual rendered HTML tag name on the live DOM node.
        #[serde(default, rename = "liveTag")]
        live_tag: String,
        /// Rendered inner text content on the live DOM node.
        #[serde(default, rename = "liveText")]
        live_text: String,
        /// Runtime CSS class tokens on the live DOM node.
        #[serde(default, rename = "liveClasses")]
        live_classes: Vec<String>,
        /// Runtime DOM attributes (including `data-*` attributes).
        #[serde(default, rename = "liveAttrs")]
        live_attrs: BTreeMap<String, String>,
        /// Rendered bounding box dimensions in CSS pixels.
        #[serde(default, rename = "box")]
        box_size: Option<DomBox>,
        /// Computed CSS property map.
        #[serde(default)]
        styles: BTreeMap<String, String>,
        /// Matched CSS rules currently painting the element.
        #[serde(default, rename = "matchedRules")]
        matched_rules: Vec<MatchedCssRule>,
        /// Discovered attribute/prop option values from `document.styleSheets`.
        #[serde(default, rename = "cssOptions")]
        css_options: BTreeMap<String, Vec<String>>,
    },
    /// Component harness mounted and rendered the target component successfully.
    #[serde(rename = "harness-ok")]
    HarnessOk {
        /// Project-relative component file path.
        file: String,
        /// Sibling `*Root` wrapper component name if the harness auto-wrapped it.
        #[serde(default, rename = "wrappedBy")]
        wrapped_by: Option<String>,
    },
    /// Component harness failed to compile, mount, or render the target component.
    #[serde(rename = "harness-error")]
    HarnessError {
        /// Project-relative component file path, if known.
        #[serde(default)]
        file: Option<String>,
        /// Lifecycle phase where the failure occurred (e.g. `"mount"`).
        #[serde(default)]
        phase: Option<String>,
        /// Structured error details from the harness.
        error: HarnessErrorPayload,
    },
}

/// Command sent from the host to the browser bridge (`HostCommand` in `engine/contract.ts`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HostCommand {
    /// Highlight an element as hovered, or clear hover with `None`.
    SetHover(Option<ElementRef>),
    /// Programmatically select an element or clear selection.
    Select {
        /// Element to select, or `None` to clear.
        #[serde(rename = "ref")]
        r#ref: Option<ElementRef>,
        /// Whether to add to the existing selection.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        add: Option<bool>,
    },
    /// Display or clear comment pins on the canvas.
    Pin(Option<Vec<PinSpec>>),
    /// Update the bridge zoom scale.
    SetZoom(f64),
    /// Push updated layer state to the bridge.
    SetLayers(Vec<LayerNode>),
    /// Scroll the frame to a vertical offset.
    ScrollTo(f64),
    /// Navigate the frame to a route.
    Navigate(String),
    /// Initialize the bridge with host configuration.
    Init(HostInit),
    /// Switch the active interaction tool.
    SetTool(Tool),
    /// Pause or resume bridge event capture.
    SetPaused(bool),
    /// Force a visual repaint of overlays.
    Repaint(bool),
    /// Toggle visibility of resize/style handles.
    SetHandles {
        /// Show width handle.
        w: bool,
        /// Show height handle.
        h: bool,
        /// Show style handles.
        style: bool,
    },
    /// Apply or clear transient inline style previews.
    PreviewStyle {
        /// Target element reference.
        #[serde(rename = "ref")]
        r#ref: ElementRef,
        /// CSS properties to preview, or `None` to clear.
        style: Option<BTreeMap<String, String>>,
    },
    /// Scroll an element into view and reveal its overlay.
    Reveal {
        /// Target element reference.
        #[serde(rename = "ref")]
        r#ref: ElementRef,
    },
}

impl HostCommand {
    /// Serializes this command into a `HostCommand` wire object with `__surface: true`.
    #[must_use]
    pub fn to_surface_value(&self, frame: Option<&str>) -> serde_json::Value {
        let mut map = match serde_json::to_value(self) {
            Ok(serde_json::Value::Object(map)) => map,
            _ => serde_json::Map::new(),
        };
        map.insert("__surface".to_owned(), serde_json::Value::Bool(true));
        if let Some(frame) = frame {
            map.insert(
                "frame".to_owned(),
                serde_json::Value::String(frame.to_owned()),
            );
        }
        serde_json::Value::Object(map)
    }
}

/// Asynchronous event emitted by [`crate::DesignClient`].
#[derive(Debug, Clone, PartialEq)]
pub enum DesignEvent {
    /// Unawaited JSON-RPC response payload.
    Response {
        /// Request identifier.
        id: u64,
        /// JSON-RPC `result` value.
        result: serde_json::Value,
    },
    /// Unawaited JSON-RPC error response.
    Error {
        /// Request identifier (`0` if omitted on the wire).
        id: u64,
        /// JSON-RPC error code (string codes verbatim, numeric codes formatted as decimal strings, or `"-1"`).
        code: String,
        /// Human-readable error message.
        message: String,
    },
    /// Server-initiated JSON-RPC notification.
    Notification {
        /// Notification method name.
        method: String,
        /// Notification `params` payload.
        params: serde_json::Value,
    },
    /// A single line captured from the daemon's `stderr`.
    Stderr(String),
    /// The daemon process closed stdout and exited with an optional status code.
    Exited(Option<i32>),
}

/// Outgoing JSON-RPC request envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    /// Monotonic request identifier.
    pub id: u64,
    /// JSON-RPC method name.
    pub method: String,
    /// JSON-RPC parameter payload.
    pub params: serde_json::Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_message_roundtrip() {
        let raw = r#"{
            "__surface": true,
            "frame": "card-1",
            "t": "select",
            "ref": {
                "file": "src/routes/+page.svelte",
                "line": 12,
                "col": 4,
                "tag": "h1",
                "text": "Hello"
            },
            "add": true,
            "parent": false
        }"#;
        let msg: BridgeMessage = serde_json::from_str(raw).unwrap();
        match msg {
            BridgeMessage::Select { r#ref, add, parent } => {
                assert_eq!(r#ref.file, "src/routes/+page.svelte");
                assert_eq!(r#ref.line, 12);
                assert_eq!(r#ref.col, 4);
                assert_eq!(r#ref.tag, "h1");
                assert_eq!(r#ref.text, "Hello");
                assert!(add);
                assert!(!parent);
            }
            other => panic!("unexpected variant: {other:?}"),
        }
    }

    #[test]
    fn host_command_surface_value() {
        let cmd = HostCommand::SetTool(Tool::Select);
        let wire = cmd.to_surface_value(Some("main"));
        assert_eq!(wire["__surface"], serde_json::json!(true));
        assert_eq!(wire["frame"], serde_json::json!("main"));
        assert_eq!(wire["setTool"], serde_json::json!("select"));
    }

    #[test]
    fn bridge_harness_messages_deserialize() {
        let ok_plain = r#"{
            "__surface": true,
            "frame": "harness",
            "t": "harness-ok",
            "file": "src/lib/Button.svelte"
        }"#;
        match serde_json::from_str::<BridgeMessage>(ok_plain).unwrap() {
            BridgeMessage::HarnessOk { file, wrapped_by } => {
                assert_eq!(file, "src/lib/Button.svelte");
                assert_eq!(wrapped_by, None);
            }
            other => panic!("unexpected variant: {other:?}"),
        }

        let ok_wrapped = r#"{
            "__surface": true,
            "frame": "harness",
            "t": "harness-ok",
            "file": "src/lib/components/accordion/AccordionItem.svelte",
            "wrappedBy": "AccordionRoot"
        }"#;
        match serde_json::from_str::<BridgeMessage>(ok_wrapped).unwrap() {
            BridgeMessage::HarnessOk { file, wrapped_by } => {
                assert_eq!(file, "src/lib/components/accordion/AccordionItem.svelte");
                assert_eq!(wrapped_by.as_deref(), Some("AccordionRoot"));
            }
            other => panic!("unexpected variant: {other:?}"),
        }

        let err_raw = r#"{
            "__surface": true,
            "frame": "harness",
            "t": "harness-error",
            "file": "src/lib/components/accordion/AccordionContent.svelte",
            "phase": "mount",
            "error": {
                "message": "Context \"accordion\" not found",
                "missingContext": "accordion",
                "suggestedParent": "AccordionRoot",
                "autoWrapError": "AccordionContent requires AccordionItem"
            }
        }"#;
        match serde_json::from_str::<BridgeMessage>(err_raw).unwrap() {
            BridgeMessage::HarnessError { file, phase, error } => {
                assert_eq!(
                    file.as_deref(),
                    Some("src/lib/components/accordion/AccordionContent.svelte")
                );
                assert_eq!(phase.as_deref(), Some("mount"));
                assert_eq!(error.message, "Context \"accordion\" not found");
                assert_eq!(error.missing_context.as_deref(), Some("accordion"));
                assert_eq!(error.suggested_parent.as_deref(), Some("AccordionRoot"));
                assert_eq!(
                    error.auto_wrap_error.as_deref(),
                    Some("AccordionContent requires AccordionItem")
                );
            }
            other => panic!("unexpected variant: {other:?}"),
        }
    }

    #[test]
    fn bridge_dom_state_deserializes() {
        let raw = r#"{
            "__surface": true,
            "frame": "harness",
            "t": "dom-state",
            "ref": {
                "file": "src/lib/ButtonRoot.svelte",
                "line": 14,
                "col": 1,
                "tag": "Root",
                "text": "ButtonRoot"
            },
            "liveTag": "button",
            "liveText": "ButtonRoot",
            "liveClasses": ["bare", "row", "px-md", "gap-sm"],
            "liveAttrs": {
                "data-variant": "primary",
                "data-size": "h-lg",
                "data-shape": "modern",
                "type": "button"
            },
            "box": { "width": 88.5, "height": 36.0 },
            "styles": {
                "width": "88.5px",
                "height": "36px",
                "color": "rgb(255, 255, 255)"
            },
            "matchedRules": [
                {
                    "selector": ".btn[data-variant=\"primary\"]",
                    "declarations": "background: var(--accent); color: white;"
                }
            ],
            "cssOptions": {
                "variant": ["primary", "outline", "ghost"],
                "size": ["h-sm", "h-md", "h-lg"]
            }
        }"#;
        match serde_json::from_str::<BridgeMessage>(raw).unwrap() {
            BridgeMessage::DomState {
                r#ref,
                live_tag,
                live_text,
                live_classes,
                live_attrs,
                box_size,
                styles,
                matched_rules,
                css_options,
            } => {
                assert_eq!(r#ref.unwrap().tag, "Root");
                assert_eq!(live_tag, "button");
                assert_eq!(live_text, "ButtonRoot");
                assert_eq!(live_classes, vec!["bare", "row", "px-md", "gap-sm"]);
                assert_eq!(
                    live_attrs.get("data-variant").map(String::as_str),
                    Some("primary")
                );
                assert_eq!(
                    live_attrs.get("type").map(String::as_str),
                    Some("button")
                );
                assert_eq!(
                    box_size,
                    Some(DomBox {
                        width: 88.5,
                        height: 36.0
                    })
                );
                assert_eq!(styles.get("height").map(String::as_str), Some("36px"));
                assert_eq!(
                    matched_rules,
                    vec![MatchedCssRule {
                        selector: ".btn[data-variant=\"primary\"]".to_owned(),
                        declarations: "background: var(--accent); color: white;".to_owned(),
                    }]
                );
                assert_eq!(
                    css_options.get("variant"),
                    Some(&vec![
                        "primary".to_owned(),
                        "outline".to_owned(),
                        "ghost".to_owned(),
                    ])
                );
                assert_eq!(
                    css_options.get("size"),
                    Some(&vec![
                        "h-sm".to_owned(),
                        "h-md".to_owned(),
                        "h-lg".to_owned(),
                    ])
                );
            }
            other => panic!("unexpected variant: {other:?}"),
        }
    }
}
