//! Meru top-level `Code | Design` mode state, design daemon lifecycle,
//! `WKWebView` airspace synchronization, and bidirectional Code ↔ Design sync.

mod edits;
mod inspector;
mod live;

pub(crate) use live::CanvasServerState;
pub(crate) use inspector::{
    is_boolean_prop, is_internal_prop, live_prop_bool, live_prop_options, live_prop_value,
};
pub use inspector::{DesignFieldId, DesignFields, FlatLayer, InspectorTab};

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpui_render::Rect;
use meru_design::{
    BridgeMessage, ComponentInfo, DesignClient, DesignEvent, DevServerInfo, DevStartMode,
    DomBox, ElementRef, HostCommand, InspectResult, MatchedCssRule, PageInfo, ProjectInfo,
    PropInfo, Tool, resolve_engine_dir, resolve_node,
};

use self::edits::PendingEdit;
use self::inspector::NavDir;
use super::*;

/// Debounce delay before flushing unsaved Code edits via `draft.sync`.
const DRAFT_SYNC_DEBOUNCE: Duration = Duration::from_millis(120);

/// Height of the Design toolbar in standalone surface-layout tests (logical pixels).
#[cfg(test)]
pub(crate) const DESIGN_TOOLBAR_H: f32 = 36.0;

/// Height of the bottom element selection bar when an element is selected (logical pixels).
pub(crate) const DESIGN_SELECTION_BAR_H: f32 = 28.0;

/// Minimum logical width reserved for the center Design viewport before rails auto-hide (**BF-008**).
pub const MIN_VIEWPORT_W: f32 = 240.0;

/// Default logical width of the left Design Layers rail.
pub const DEFAULT_LAYERS_W: f32 = 220.0;

/// Minimum clamped width for the left Design Layers rail.
pub const MIN_LAYERS_W: f32 = 150.0;

/// Maximum clamped width for the left Design Layers rail.
pub const MAX_LAYERS_W: f32 = 480.0;

/// Default logical width of the right Design Inspector panel.
pub const DEFAULT_INSPECTOR_W: f32 = 276.0;

/// Minimum clamped width for the right Design Inspector panel.
pub const MIN_INSPECTOR_W: f32 = 180.0;

/// Maximum clamped width for the right Design Inspector panel.
pub const MAX_INSPECTOR_W: f32 = 520.0;

/// Logical width of the draggable Design sidebar splitter zone (4px inside panel, 4px into canvas).
pub const SPLITTER_HIT_W: f32 = 8.0;

/// File extensions eligible for live `draft.sync` forwarding to the design daemon.
const DESIGN_DRAFT_EXTENSIONS: &[&str] = &["svelte", "sass", "scss", "css", "js", "ts"];

/// Folder names that never hold a followed project; mirrors `SKIP_DIRS` in `engine/orchestrator/project.ts`.
const DESIGN_SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    ".build",
    "build",
    "dist",
    "target",
    ".svelte-kit",
    "vendor",
    "verify-evidence",
    ".verify",
    "coverage",
];

/// Compound component sub-part suffixes deprioritized when picking a default component.
const COMPOUND_SUBPART_SUFFIXES: &[&str] = &[
    "Content",
    "Trigger",
    "Item",
    "Header",
    "Footer",
    "Overlay",
    "Portal",
    "Description",
    "Title",
    "Action",
    "Cancel",
    "Body",
    "Fallback",
    "GroupLabel",
    "Indicator",
    "Separator",
    "Value",
    "Viewport",
    "Arrow",
    "Close",
    "List",
    "Panel",
    "Image",
    "Input",
    "Thumb",
    "Track",
    "Range",
    "Tick",
    "Label",
    "Empty",
    "Group",
    "Heading",
    "Loading",
    "Menu",
    "Link",
    "Sub",
    "Page",
    "Cell",
    "Corner",
    "Scrollbar",
    "Calendar",
    "NextButton",
    "PrevButton",
];

/// High-priority `*Root` component names preferred as defaults in compound libraries.
const PRIORITY_ROOT_NAMES: &[&str] = &[
    "ButtonRoot",
    "BadgeRoot",
    "CardRoot",
    "SwitchRoot",
    "CheckboxRoot",
    "ToggleRoot",
    "LabelRoot",
];

/// Top-level workspace mode in the Meru window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppMode {
    /// Traditional code editor mode.
    #[default]
    Code,
    /// Live Svelte visual design mode.
    Design,
}

/// Active target sub-mode inside Design mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DesignSubMode {
    /// Full `SvelteKit` / Vite application route preview.
    #[default]
    Page,
    /// Isolated Svelte component preview harness.
    Component,
}

impl DesignSubMode {
    /// Converts this UI sub-mode to the daemon [`DevStartMode`] wire value.
    #[must_use]
    pub const fn to_dev_mode(self) -> DevStartMode {
        match self {
            Self::Page => DevStartMode::Page,
            Self::Component => DevStartMode::Component,
        }
    }
}

/// Viewport width preset in Design mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Breakpoint {
    /// Fill the available canvas area.
    #[default]
    Fit,
    /// 1280px desktop viewport.
    Desktop,
    /// 768px tablet viewport.
    Tablet,
    /// 390px mobile viewport.
    Mobile,
}

impl Breakpoint {
    /// All breakpoint presets in toolbar display order.
    pub const ALL: [Self; 4] = [Self::Fit, Self::Desktop, Self::Tablet, Self::Mobile];

    /// Fixed logical width for framed presets, or `None` for [`Self::Fit`].
    #[must_use]
    pub const fn width(self) -> Option<f32> {
        match self {
            Self::Fit => None,
            Self::Desktop => Some(1280.0),
            Self::Tablet => Some(768.0),
            Self::Mobile => Some(390.0),
        }
    }

    /// Short pill label shown in the Design toolbar.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fit => "Fit",
            Self::Desktop => "1280",
            Self::Tablet => "768",
            Self::Mobile => "390",
        }
    }

    /// Descriptive banner shown above framed viewports (`None` for [`Self::Fit`]).
    #[must_use]
    pub const fn frame_label(self) -> Option<&'static str> {
        match self {
            Self::Fit => None,
            Self::Desktop => Some("Desktop · 1280px"),
            Self::Tablet => Some("Tablet · 768px"),
            Self::Mobile => Some("Mobile · 390px"),
        }
    }
}

/// Canvas interaction tool active in Design mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DesignTool {
    /// Inspect and select source-mapped elements.
    #[default]
    Select,
    /// Interact directly with the live Svelte page.
    Preview,
}

impl DesignTool {
    /// Converts to the bridge [`Tool`] protocol enum.
    #[must_use]
    pub const fn to_protocol(self) -> Tool {
        match self {
            Self::Select => Tool::Select,
            Self::Preview => Tool::Preview,
        }
    }

    /// Short pill label shown in the Design toolbar.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Preview => "Interact",
        }
    }
}

/// Connection and dev-server lifecycle status for Design mode.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum DesignStatus {
    /// No daemon/dev server active.
    #[default]
    Idle,
    /// Spawning daemon, opening project, or starting the Vite dev server.
    Starting,
    /// Dev server is live and ready to load in the webview.
    Live {
        /// Full URL of the running design surface.
        url: String,
        /// TCP port on localhost.
        port: u16,
    },
    /// Recoverable startup or runtime error.
    Error(String),
}

/// Asynchronous events routed back to the owning window's [`App`] via [`WindowProxy`].
#[derive(Debug)]
pub enum DesignUserEvent {
    /// Event emitted by the `meru-design` daemon client.
    Daemon(DesignEvent),
    /// Raw JSON message posted from `WKScriptMessageHandler` (`meruSurface`).
    Bridge(String),
    /// Native target-selector `NSMenu` closed (carries menu generation id).
    TargetMenuClosed(u64),
}

/// Pending selection entry for the native Design target selector menu.
#[derive(Debug, Clone)]
pub(crate) enum DesignTargetChoice {
    /// Switch to or navigate to a `Page` route.
    Page(String),
    /// Switch to an isolated `Component` file.
    Component(String),
}

/// Interactive hit-test targets rendered by the Design top-bar switch and surface UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesignHit {
    /// `Code | Design` top-bar segmented pill.
    Mode(AppMode),
    /// `Canvas` segment of the top-bar pill: opens the canvas window.
    Canvas,
    /// `Page | Component` segmented toggle in the Design toolbar.
    SubMode(DesignSubMode),
    /// Route or component cycler pill in the Design toolbar.
    TargetSelector,
    /// Breakpoint preset pill in the Design toolbar.
    Breakpoint(Breakpoint),
    /// `Select | Interact` tool toggle in the Design toolbar.
    Tool(DesignTool),
    /// Reload button in the Design toolbar.
    Reload,
    /// Retry button in the empty/error card.
    Retry,
    /// Jump-to-Code button in the bottom selection bar.
    JumpToCode,
    /// One-click button in the bottom bar to open the matching showcase route in `Page` mode.
    OpenSuggestedRoute,
    /// Toggle the left Layers rail.
    ToggleLayers,
    /// Toggle the right Design Inspector panel.
    ToggleInspector,
    /// Switch active tab inside the Design Inspector (`Design` | `Props`).
    InspectorTab(InspectorTab),
    /// Select a flattened layer row by index in `DesignState::layers`.
    LayerRow(usize),
    /// Step selection to the AST parent element in `InspectResult::parent`.
    NavParent,
    /// Step selection to the AST previous sibling in `InspectResult::prev`.
    NavPrev,
    /// Step selection to the AST next sibling in `InspectResult::next`.
    NavNext,
    /// Step selection to the AST first child in `InspectResult::child`.
    NavChild,
    /// Focus an editable `TextField` in the Design Inspector.
    Field(DesignFieldId),
    /// Remove static class token at `usize` index in `InspectResult::classes`.
    RemoveClass(usize),
    /// Apply the current OKLCH Lab color to the selected element's CSS `color`.
    ApplyOklchColor,
    /// Apply the current OKLCH Lab color to the selected element's CSS `background-color`.
    ApplyOklchBg,
    /// Duplicate the selected AST node (`op: "duplicate"`).
    DuplicateNode,
    /// Delete the selected AST node (`op: "remove"`).
    DeleteNode,
    /// Toggle a boolean component prop by index in `DesignState::component_props`.
    PropToggle(usize),
    /// Select a union literal pill option `(prop_idx, option_idx)` for a component prop.
    PropOption(usize, usize),
}

/// Which side panel splitter is being hovered or dragged in Design mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesignSide {
    /// Left Layers rail right-edge splitter.
    Layers,
    /// Right Design Inspector left-edge splitter.
    Inspector,
}

/// Computed logical layout rectangles for the Design mode UI.
#[derive(Debug, Clone, Copy, Default)]
pub struct DesignLayout {
    /// Outer container of the `Code | Design` pill in the top bar.
    pub mode_switch: Rect,
    /// `Code` segment rectangle inside [`Self::mode_switch`].
    pub mode_code: Rect,
    /// `Design` segment rectangle inside [`Self::mode_switch`].
    pub mode_design: Rect,
    /// `Canvas` segment rectangle inside [`Self::mode_switch`].
    pub mode_canvas: Rect,
    /// Design toolbar strip at the top of the center area.
    pub toolbar: Rect,
    /// Left Layers tree rail below [`Self::toolbar`], if visible.
    pub layers_rail: Rect,
    /// Draggable splitter strip for the left Layers rail.
    pub layers_splitter: Rect,
    /// Recessed canvas backdrop below [`Self::toolbar`].
    pub canvas: Rect,
    /// Framed (or full-canvas) viewport rectangle for the `WKWebView`.
    pub viewport: Rect,
    /// Right Design Inspector panel below [`Self::toolbar`], if visible.
    pub inspector: Rect,
    /// Draggable splitter strip for the right Design Inspector panel.
    pub inspector_splitter: Rect,
    /// Bottom selection bar shown when an element is selected or a harness status is active.
    pub selection_bar: Rect,
    /// Button rectangle for [`DesignHit::OpenSuggestedRoute`] in the bottom bar, if visible.
    pub open_suggested_route: Option<Rect>,
}

impl DesignLayout {
    /// Computes the Design surface regions inside `area` for `breakpoint` and `has_selection`.
    #[cfg(test)]
    #[must_use]
    pub fn compute_surface(area: Rect, breakpoint: Breakpoint, has_selection: bool) -> Self {
        Self::compute_surface_with_panels(area, breakpoint, has_selection, false, false)
    }

    /// Computes Design surface regions including optional Layers rail and Inspector panel,
    /// shrinking proportionally and auto-hiding only when below minimum widths to preserve
    /// [`MIN_VIEWPORT_W`] (**BF-002** & **BF-008**).
    #[cfg(test)]
    #[must_use]
    pub fn compute_surface_with_panels(
        area: Rect,
        breakpoint: Breakpoint,
        has_selection: bool,
        show_layers: bool,
        show_inspector: bool,
    ) -> Self {
        if area.w <= 0.0 || area.h <= 0.0 {
            return Self::default();
        }
        let toolbar_h = DESIGN_TOOLBAR_H.min(area.h);
        let toolbar = Rect::new(area.x, area.y, area.w, toolbar_h);

        let body_y = toolbar.bottom();
        let body_h = (area.bottom() - body_y).max(0.0);

        Self::compute_panels_below(
            toolbar,
            Rect::new(area.x, body_y, area.w, body_h),
            breakpoint,
            has_selection,
            show_layers,
            show_inspector,
            DEFAULT_LAYERS_W,
            DEFAULT_INSPECTOR_W,
        )
    }

    /// Computes Design surface regions inside `area` (below `top_bar`) using a pre-placed
    /// `toolbar` rectangle (**BF-002**, **BF-004**, **BF-008**).
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn compute_body_with_panels(
        area: Rect,
        toolbar: Rect,
        breakpoint: Breakpoint,
        has_selection: bool,
        show_layers: bool,
        show_inspector: bool,
        layers_width: f32,
        inspector_width: f32,
    ) -> Self {
        if area.w <= 0.0 || area.h <= 0.0 {
            return Self {
                toolbar,
                ..Self::default()
            };
        }
        Self::compute_panels_below(
            toolbar,
            area,
            breakpoint,
            has_selection,
            show_layers,
            show_inspector,
            layers_width,
            inspector_width,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_panels_below(
        toolbar: Rect,
        body: Rect,
        breakpoint: Breakpoint,
        has_selection: bool,
        show_layers: bool,
        show_inspector: bool,
        layers_width: f32,
        inspector_width: f32,
    ) -> Self {
        let want_layers = if show_layers {
            layers_width.clamp(MIN_LAYERS_W, MAX_LAYERS_W)
        } else {
            0.0
        };
        let want_insp = if show_inspector {
            inspector_width.clamp(MIN_INSPECTOR_W, MAX_INSPECTOR_W)
        } else {
            0.0
        };
        let budget = (body.w - MIN_VIEWPORT_W).max(0.0);

        let (layers_w, insp_w) = if want_layers > 0.0 && want_insp > 0.0 {
            if want_layers + want_insp <= budget {
                (want_layers, want_insp)
            } else if budget >= MIN_LAYERS_W + MIN_INSPECTOR_W {
                // Shrink excess above minimums proportionally so neither rail vanishes mid-drag (BF-002).
                let total_excess = (want_layers - MIN_LAYERS_W) + (want_insp - MIN_INSPECTOR_W);
                let avail_excess = budget - (MIN_LAYERS_W + MIN_INSPECTOR_W);
                let (mut lw, mut iw) = if total_excess > 0.0 {
                    let ratio = (avail_excess / total_excess).clamp(0.0, 1.0);
                    (
                        (MIN_LAYERS_W + (want_layers - MIN_LAYERS_W) * ratio).round(),
                        (MIN_INSPECTOR_W + (want_insp - MIN_INSPECTOR_W) * ratio).round(),
                    )
                } else {
                    (MIN_LAYERS_W, MIN_INSPECTOR_W)
                };
                let overflow = lw + iw - budget;
                if overflow > 0.0 {
                    let trim_i = overflow.min(iw - MIN_INSPECTOR_W);
                    iw -= trim_i;
                    let trim_l = (overflow - trim_i).min(lw - MIN_LAYERS_W);
                    lw -= trim_l;
                }
                (lw, iw)
            } else {
                // Window is truly narrower than MIN_LAYERS_W + MIN_INSPECTOR_W + MIN_VIEWPORT_W (570px).
                let iw = if budget >= MIN_INSPECTOR_W {
                    want_insp.min(budget)
                } else {
                    0.0
                };
                (0.0, iw)
            }
        } else if want_layers > 0.0 {
            let lw = if budget >= MIN_LAYERS_W {
                want_layers.min(budget)
            } else {
                0.0
            };
            (lw, 0.0)
        } else if want_insp > 0.0 {
            let iw = if budget >= MIN_INSPECTOR_W {
                want_insp.min(budget)
            } else {
                0.0
            };
            (0.0, iw)
        } else {
            (0.0, 0.0)
        };

        let layers_rail = if layers_w > 0.0 && body.h > 0.0 {
            Rect::new(body.x, body.y, layers_w, body.h)
        } else {
            Rect::default()
        };
        let inspector = if insp_w > 0.0 && body.h > 0.0 {
            Rect::new(body.x + body.w - insp_w, body.y, insp_w, body.h)
        } else {
            Rect::default()
        };

        let center_x = body.x + layers_w;
        let center_w = (body.w - layers_w - insp_w).max(0.0);

        let sel_h = if has_selection && body.h > DESIGN_SELECTION_BAR_H + 40.0 {
            DESIGN_SELECTION_BAR_H
        } else {
            0.0
        };
        let canvas_h = (body.h - sel_h).max(0.0);
        let canvas = Rect::new(center_x, body.y, center_w, canvas_h);
        let selection_bar = if sel_h > 0.0 {
            Rect::new(center_x, canvas.bottom(), center_w, sel_h)
        } else {
            Rect::default()
        };

        // Splitters start below panel headers (28px / 32px) so header buttons never conflict (BF-003).
        let layers_other_min = if insp_w > 0.0 { MIN_INSPECTOR_W } else { 0.0 };
        let layers_splitter = if layers_rail.w > 0.0 && layers_rail.h > 28.0 {
            Rect::new(
                layers_rail.right() - SPLITTER_HIT_W * 0.5,
                layers_rail.y + 28.0,
                SPLITTER_HIT_W,
                (layers_rail.h - 28.0).max(0.0),
            )
        } else if !show_layers
            && body.w >= MIN_LAYERS_W + MIN_VIEWPORT_W + layers_other_min
            && canvas.h > 28.0
        {
            Rect::new(
                canvas.x,
                canvas.y + 28.0,
                7.0,
                (canvas.h - 28.0).max(0.0),
            )
        } else {
            Rect::default()
        };
        let insp_other_min = if layers_w > 0.0 { MIN_LAYERS_W } else { 0.0 };
        let inspector_splitter = if inspector.w > 0.0 && inspector.h > 32.0 {
            Rect::new(
                inspector.x - SPLITTER_HIT_W * 0.5,
                inspector.y + 32.0,
                SPLITTER_HIT_W,
                (inspector.h - 32.0).max(0.0),
            )
        } else if !show_inspector
            && body.w >= MIN_INSPECTOR_W + MIN_VIEWPORT_W + insp_other_min
            && canvas.h > 32.0
        {
            Rect::new(
                canvas.right() - 6.0,
                canvas.y + 32.0,
                6.0,
                (canvas.h - 32.0).max(0.0),
            )
        } else {
            Rect::default()
        };

        let viewport = compute_viewport_rect(canvas, breakpoint);
        Self {
            toolbar,
            layers_rail,
            layers_splitter,
            canvas,
            viewport,
            inspector,
            inspector_splitter,
            selection_bar,
            ..Self::default()
        }
    }
}

/// Computes the `WKWebView` viewport rectangle inside `canvas` for `breakpoint`.
#[must_use]
pub fn compute_viewport_rect(canvas: Rect, breakpoint: Breakpoint) -> Rect {
    if canvas.w <= 0.0 || canvas.h <= 0.0 {
        return Rect::default();
    }
    match breakpoint.width() {
        None => {
            // Decouple horizontal padding from canvas.h so short canvases never push WKWebView
            // into the 4px canvas-side splitter zones (BF-005).
            let pad_x = 8.0_f32.min(canvas.w * 0.25);
            let pad_y = 8.0_f32.min(canvas.h * 0.25);
            let mut w = (canvas.w - 2.0 * pad_x).max(0.0).round();
            if canvas.w >= 20.0 {
                w = w.min((canvas.w - 10.0).max(0.0));
            }
            Rect::new(
                (canvas.x + pad_x).round(),
                (canvas.y + pad_y).round(),
                w,
                (canvas.h - 2.0 * pad_y).max(0.0).round(),
            )
        }
        Some(target_w) => {
            let top_pad = 28.0_f32.min((canvas.h * 0.2).max(0.0));
            let side_pad = 12.0;
            let bottom_pad = 12.0_f32.min((canvas.h - top_pad) * 0.2);
            let max_w = (canvas.w - 2.0 * side_pad).max(0.0);
            let mut w = target_w.min(max_w).round();
            if canvas.w >= 20.0 {
                w = w.min((canvas.w - 10.0).max(0.0));
            }
            let h = (canvas.h - top_pad - bottom_pad).max(0.0).round();
            let x = (canvas.x + (canvas.w - w) * 0.5).round();
            let y = (canvas.y + top_pad).round();
            Rect::new(x, y, w, h)
        }
    }
}

/// Structured component-harness error shown in the Design bottom bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessErrorBanner {
    /// Project-relative component file path that failed to mount, if known.
    pub file: Option<String>,
    /// Primary error message from the harness.
    pub message: String,
    /// Missing Svelte context name extracted from the error, if any.
    pub missing_context: Option<String>,
    /// Suggested parent component name (e.g. `AccordionRoot`), if found.
    pub suggested_parent: Option<String>,
    /// Matching showcase route for switching to `Page` mode, if discovered.
    pub suggested_route: Option<String>,
}

/// Live rendered DOM state, attributes, classes, matched CSS rules, and stylesheet options
/// emitted by the browser bridge via [`BridgeMessage::DomState`].
#[derive(Debug, Clone, Default)]
pub struct LiveDomState {
    /// Source element reference associated with this DOM snapshot, if any.
    pub r#ref: Option<ElementRef>,
    /// Actual rendered HTML tag name on the live DOM node (e.g. `"button"`).
    pub live_tag: String,
    /// Rendered inner text content on the live DOM node.
    pub live_text: String,
    /// Runtime CSS class tokens on the live DOM node.
    pub live_classes: Vec<String>,
    /// Runtime DOM attributes (including `data-*` attributes).
    pub live_attrs: BTreeMap<String, String>,
    /// Rendered bounding box dimensions in CSS pixels.
    pub box_size: Option<DomBox>,
    /// Live computed CSS property map.
    pub styles: BTreeMap<String, String>,
    /// Matched CSS rules currently painting the element.
    pub matched_rules: Vec<MatchedCssRule>,
    /// Discovered attribute/prop option values from `document.styleSheets` (cached per session).
    pub css_options: BTreeMap<String, Vec<String>>,
}

impl LiveDomState {
    /// Clears element-specific live DOM data while keeping session-cached `css_options`.
    pub fn clear_element(&mut self) {
        self.r#ref = None;
        self.live_tag.clear();
        self.live_text.clear();
        self.live_classes.clear();
        self.live_attrs.clear();
        self.box_size = None;
        self.styles.clear();
        self.matched_rules.clear();
    }
}

/// State for Meru's Svelte visual Design mode on a single window.
pub struct DesignState {
    /// Active top-level mode (`Code` or `Design`).
    pub mode: AppMode,
    /// Active sub-mode (`Page` or `Component`).
    pub sub_mode: DesignSubMode,
    /// Selected viewport width preset.
    pub breakpoint: Breakpoint,
    /// Active canvas tool (`Select` or `Preview`).
    pub tool: DesignTool,
    /// Daemon and dev-server status.
    pub status: DesignStatus,
    /// Project metadata returned by `project.open`.
    pub project: Option<ProjectInfo>,
    /// Workspace root bound to the current daemon session.
    pub project_root: Option<PathBuf>,
    /// Active `Page` route (defaults to `"/"`).
    pub active_route: String,
    /// Active relative component path in `Component` mode.
    pub active_component: Option<String>,
    /// Currently selected source-mapped element from the canvas bridge.
    pub selected_ref: Option<ElementRef>,
    /// Whether the left Layers rail is shown (subject to [`MIN_VIEWPORT_W`]).
    pub show_layers: bool,
    /// Whether the right Design Inspector panel is shown.
    pub show_inspector: bool,
    /// Desired logical width of the left Layers rail.
    pub layers_width: f32,
    /// Desired logical width of the right Design Inspector panel.
    pub inspector_width: f32,
    /// Active tab inside the right Design Inspector panel.
    pub inspector_tab: InspectorTab,
    /// Flattened DOM/component layer tree emitted by the bridge.
    pub layers: Vec<FlatLayer>,
    /// Vertical scroll offset for the Layers rail (logical pixels).
    pub layers_scroll: f32,
    /// Maximum vertical scroll offset for the Layers rail (updated during draw).
    pub layers_max_scroll: f32,
    /// Vertical scroll offset for the Inspector panel (logical pixels).
    pub inspector_scroll: f32,
    /// Maximum vertical scroll offset for the Inspector panel (updated during draw).
    pub inspector_max_scroll: f32,
    /// Latest AST inspection result returned by `inspect.at`.
    pub inspection: Option<InspectResult>,
    /// Latest live DOM state and session stylesheet options emitted by the bridge.
    pub dom_state: LiveDomState,
    /// Latest computed CSS property map emitted by the bridge.
    pub computed_styles: HashMap<String, String>,
    /// Declared `$props()` / `export let` descriptors for the active component.
    pub component_props: Vec<PropInfo>,
    /// Live prop overrides pushed to the component harness.
    pub prop_values: HashMap<String, serde_json::Value>,
    /// Component file associated with [`Self::prop_values`].
    pub(crate) props_component: Option<String>,
    /// Editable text fields for the Design Inspector.
    pub fields: DesignFields,
    /// Human-readable label of the most recent applied Design edit.
    pub last_edit_label: Option<String>,
    /// Latest error from `edit.apply`, `inspect.at`, or `inspect.props`.
    pub last_edit_error: Option<String>,
    /// Active bridge frame identifier (defaults to `"main"`).
    pub(crate) bridge_frame: String,
    /// Whether the component harness page is currently live in the webview for instant switching.
    pub harness_live: bool,
    /// Active component-harness mount/render error banner, if any.
    pub harness_error: Option<HarnessErrorBanner>,
    /// Sibling `*Root` wrapper component name when auto-wrapped by the harness.
    pub wrapped_by: Option<String>,
    /// Running daemon client, if spawned.
    pub client: Option<DesignClient>,
    /// Request ID awaiting `project.open` response.
    pub pending_project_open: Option<u64>,
    /// Request ID awaiting `dev.start` response.
    pub pending_dev_start: Option<u64>,
    /// Active file for which Design last started a project switch.
    pub(crate) follow_attempt: Option<PathBuf>,
    /// Request awaiting `inspect.at` response `(req_id, file, line, col)`.
    pending_inspect: Option<(u64, String, u32, u32)>,
    /// Request awaiting `inspect.props` response `(req_id, file)`.
    pending_props: Option<(u64, String)>,
    /// In-flight `edit.apply` requests awaiting responses, keyed by JSON-RPC request ID.
    pending_edits: HashMap<u64, PendingEdit>,
    /// Last observed revision per eligible open document path.
    pub doc_revisions: HashMap<PathBuf, u64>,
    /// Pending debounced `draft.sync` deadlines by absolute file path.
    pub pending_drafts: HashMap<PathBuf, Instant>,
    /// Project-relative paths that currently have an active in-memory draft in the daemon.
    pub synced_drafts: HashSet<PathBuf>,
    /// Last transient RPC or bridge error message.
    pub last_error: Option<String>,
    /// Native macOS `WKWebView` host (created lazily on entering Design mode).
    #[cfg(target_os = "macos")]
    pub webview: Option<crate::macos::DesignWebView>,
    /// Window-bound event proxy (`Recipient::Window(key)`), never `WindowProxy::active()`.
    pub window_proxy: Option<crate::winc::WindowProxy>,
    /// Last computed layout rectangles for the Design mode UI.
    pub layout: DesignLayout,
    /// Pending target choices for an open native Design selector menu (`tag - 1` index).
    pub(crate) pending_target_menu: Vec<DesignTargetChoice>,
    /// Monotonic generation ID for the native Design target selector menu.
    pub(crate) target_menu_id: u64,
    /// The canvas window started this session for its live frames, not Design mode (sprint
    /// 006a, B23); cleared when the session stops.
    pub started_for_canvas: bool,
    /// `scheme://host:port` of the dev server that last answered `dev.start` for the open
    /// project: live frames keep it while Design view starts another target on it.
    pub(crate) dev_origin: Option<String>,
    /// When the canvas window was last open for this project while the dev server ran; `None`
    /// while the canvas is open or the session is not running. The idle timeout (sprint 006a,
    /// B23b) stops the session after `canvas.idleStopMinutes` of this.
    pub(crate) canvas_idle_since: Option<Instant>,
    /// The user stopped the dev server with the footer light (or the idle timeout did): the
    /// light stays grey until a new session starts.
    pub(crate) dev_server_stopped: bool,
    /// A `canvas_select` whose target is not ready yet (sprint 006b, B5): the select and reveal
    /// go out when the Design view bridge reports `ready` for that target.
    pub(crate) pending_canvas_select: Option<ElementRef>,
    /// Cleared when [`Self::client`] is dropped: the events of a dropped daemon, its exit above
    /// all, are dropped too, so that they do not end the session that replaced it (Retry).
    client_current: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// Test only: daemon events go here instead of to the (absent) event loop.
    #[cfg(test)]
    pub(crate) test_events: Option<std::sync::mpsc::Sender<DesignEvent>>,
}

impl DesignState {
    /// Creates a new [`DesignState`] bound to the window's `window_proxy`.
    #[must_use]
    pub fn new(window_proxy: Option<crate::winc::WindowProxy>) -> Self {
        Self {
            mode: AppMode::Code,
            sub_mode: DesignSubMode::Page,
            breakpoint: Breakpoint::Fit,
            tool: DesignTool::Select,
            status: DesignStatus::Idle,
            project: None,
            project_root: None,
            active_route: "/".to_owned(),
            active_component: None,
            selected_ref: None,
            show_layers: true,
            show_inspector: true,
            layers_width: DEFAULT_LAYERS_W,
            inspector_width: DEFAULT_INSPECTOR_W,
            inspector_tab: InspectorTab::Design,
            layers: Vec::new(),
            layers_scroll: 0.0,
            layers_max_scroll: 0.0,
            inspector_scroll: 0.0,
            inspector_max_scroll: 0.0,
            inspection: None,
            dom_state: LiveDomState::default(),
            computed_styles: HashMap::new(),
            component_props: Vec::new(),
            prop_values: HashMap::new(),
            props_component: None,
            fields: DesignFields::default(),
            last_edit_label: None,
            last_edit_error: None,
            bridge_frame: "main".to_owned(),
            harness_live: false,
            harness_error: None,
            wrapped_by: None,
            client: None,
            pending_project_open: None,
            pending_dev_start: None,
            follow_attempt: None,
            pending_inspect: None,
            pending_props: None,
            pending_edits: HashMap::new(),
            doc_revisions: HashMap::new(),
            pending_drafts: HashMap::new(),
            synced_drafts: HashSet::new(),
            last_error: None,
            #[cfg(target_os = "macos")]
            webview: None,
            window_proxy,
            layout: DesignLayout::default(),
            pending_target_menu: Vec::new(),
            target_menu_id: 0,
            started_for_canvas: false,
            dev_origin: None,
            canvas_idle_since: None,
            dev_server_stopped: false,
            pending_canvas_select: None,
            client_current: None,
            #[cfg(test)]
            test_events: None,
        }
    }

    /// Returns `true` when [`Self::status`] is [`DesignStatus::Error`].
    #[must_use]
    pub fn has_error(&self) -> bool {
        matches!(self.status, DesignStatus::Error(_))
    }

    /// Clears selection-bound inspector state (used on route/component switches and removals).
    pub(crate) fn clear_selection_state(&mut self) {
        self.selected_ref = None;
        self.inspection = None;
        self.dom_state.clear_element();
        self.computed_styles.clear();
        self.last_edit_error = None;
        self.pending_inspect = None;
        self.inspector_scroll = 0.0;
        self.inspector_max_scroll = 0.0;
    }

    /// Resets the daemon session and clears cached project/route state.
    pub fn reset_session(&mut self) {
        if let Some(current) = self.client_current.take() {
            current.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        self.client = None;
        self.started_for_canvas = false;
        self.canvas_idle_since = None;
        self.project_root = None;
        self.follow_attempt = None;
        self.clear_project_state();
    }

    /// Clears the state of the current Design project, but keeps the daemon and window state.
    pub(crate) fn clear_project_state(&mut self) {
        self.project = None;
        self.pending_project_open = None;
        self.pending_dev_start = None;
        self.pending_inspect = None;
        self.pending_props = None;
        self.pending_edits.clear();
        self.dom_state = LiveDomState::default();
        self.clear_selection_state();
        self.layers.clear();
        self.layers_scroll = 0.0;
        self.layers_max_scroll = 0.0;
        self.inspector_scroll = 0.0;
        self.inspector_max_scroll = 0.0;
        self.component_props.clear();
        self.prop_values.clear();
        self.props_component = None;
        self.fields.clear_all();
        self.last_edit_label = None;
        self.bridge_frame = "main".to_owned();
        self.harness_live = false;
        self.harness_error = None;
        self.wrapped_by = None;
        self.active_route = "/".to_owned();
        self.active_component = None;
        self.pending_drafts.clear();
        self.synced_drafts.clear();
        self.doc_revisions.clear();
        self.last_error = None;
        self.pending_target_menu.clear();
        self.status = DesignStatus::Idle;
        self.dev_origin = None;
        #[cfg(target_os = "macos")]
        if let Some(webview) = &mut self.webview {
            webview.clear_last_url();
        }
    }
}

impl App {
    /// Switches the window between [`AppMode::Code`] and [`AppMode::Design`].
    pub(crate) fn set_app_mode(&mut self, mode: AppMode) {
        if self.design.mode == mode {
            if mode == AppMode::Design {
                self.ensure_design_session();
                self.sync_design_webview();
            }
            return;
        }
        self.design.mode = mode;
        self.dismiss_hover_card();
        self.dismiss_popup();
        match mode {
            AppMode::Code => {
                // Immediately hide the native webview before relayout/redraw so no ghost frame remains.
                self.sync_design_webview();
                self.set_focus(Focus::Editor);
            }
            AppMode::Design => {
                self.ensure_design_session();
            }
        }
        self.relayout();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// Dispatches a click on an interactive Design mode control.
    pub(crate) fn press_design_hit(&mut self, hit: DesignHit) {
        // Yield WKWebView firstResponder back to Winc whenever any Design UI control is clicked (BF-006).
        #[cfg(target_os = "macos")]
        if let (Some(wv), Some(window)) = (&self.design.webview, &self.window.handle) {
            wv.blur(window);
        }
        if !matches!(hit, DesignHit::Field(_)) && matches!(self.focus, Focus::DesignField(_)) {
            self.set_focus(Focus::Editor);
        }

        match hit {
            DesignHit::Mode(mode) => self.set_app_mode(mode),
            DesignHit::Canvas => {
                self.run_action(crate::keymap::Action::CanvasOpen);
            }
            DesignHit::SubMode(sub_mode) => self.set_design_sub_mode(sub_mode),
            DesignHit::TargetSelector => self.open_design_target_menu(),
            DesignHit::Breakpoint(bp) => self.set_design_breakpoint(bp),
            DesignHit::Tool(tool) => self.set_design_tool(tool),
            DesignHit::Reload => self.reload_design(),
            DesignHit::Retry => self.retry_design(),
            DesignHit::JumpToCode => {
                if let Some(r) = self.design.selected_ref.clone() {
                    self.jump_to_design_ref(&r);
                }
            }
            DesignHit::OpenSuggestedRoute => {
                if let Some(route) = self
                    .design
                    .harness_error
                    .as_ref()
                    .and_then(|err| err.suggested_route.clone())
                {
                    self.design.sub_mode = DesignSubMode::Page;
                    self.design.active_route = normalize_route(&route);
                    self.design.harness_error = None;
                    self.design.wrapped_by = None;
                    self.design.clear_selection_state();
                    self.start_design_dev_server();
                    self.relayout();
                    self.sync_design_webview();
                    self.request_redraw();
                }
            }
            DesignHit::ToggleLayers => self.toggle_design_layers(),
            DesignHit::ToggleInspector => self.toggle_design_inspector(),
            DesignHit::InspectorTab(tab) => {
                if self.design.inspector_tab != tab {
                    self.design.inspector_tab = tab;
                    self.design.inspector_scroll = 0.0;
                }
                self.request_redraw();
            }
            DesignHit::LayerRow(idx) => self.select_design_layer(idx),
            DesignHit::NavParent => self.navigate_design_inspection(NavDir::Parent),
            DesignHit::NavPrev => self.navigate_design_inspection(NavDir::Prev),
            DesignHit::NavNext => self.navigate_design_inspection(NavDir::Next),
            DesignHit::NavChild => self.navigate_design_inspection(NavDir::Child),
            DesignHit::Field(id) => {
                self.set_focus(Focus::DesignField(id));
                self.reset_blink();
                self.request_redraw();
            }
            DesignHit::RemoveClass(idx) => {
                let cls = self
                    .design
                    .inspection
                    .as_ref()
                    .and_then(|ins| ins.classes.as_deref())
                    .and_then(|c| c.split_whitespace().nth(idx))
                    .map(str::to_owned);
                if let Some(cls) = cls {
                    self.request_design_edit_at_selected(
                        serde_json::json!({ "op": "setClasses", "remove": [cls] }),
                        true,
                    );
                }
            }
            DesignHit::ApplyOklchColor => {
                self.apply_oklch_to_design_style(DesignFieldId::StyleColor);
            }
            DesignHit::ApplyOklchBg => {
                self.apply_oklch_to_design_style(DesignFieldId::StyleBg);
            }
            DesignHit::DuplicateNode => {
                self.request_design_edit_at_selected(
                    serde_json::json!({ "op": "duplicate" }),
                    false,
                );
            }
            DesignHit::DeleteNode => {
                self.request_design_edit_at_selected(
                    serde_json::json!({ "op": "remove" }),
                    false,
                );
            }
            DesignHit::PropToggle(idx) => self.toggle_design_prop(idx),
            DesignHit::PropOption(prop_idx, opt_idx) => {
                self.set_design_prop_option(prop_idx, opt_idx);
            }
        }
    }

    /// Toggles between [`AppMode::Code`] and [`AppMode::Design`].
    pub(crate) fn toggle_app_mode(&mut self) {
        let next = match self.design.mode {
            AppMode::Code => AppMode::Design,
            AppMode::Design => AppMode::Code,
        };
        self.set_app_mode(next);
    }

    /// Ensures the design daemon is spawned and matches the current workspace root.
    pub(crate) fn ensure_design_session(&mut self) {
        let active = self.editor.active().and_then(|d| d.path.clone());
        self.ensure_design_session_with(active);
    }

    /// [`Self::ensure_design_session`]; a new session opens the project that owns `active_file`.
    fn ensure_design_session_with(&mut self, active_file: Option<PathBuf>) {
        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            self.design.reset_session();
            return;
        };
        if winc_backend::is_remote(&root) {
            self.design.reset_session();
            self.design.project_root = Some(root);
            self.design.status = DesignStatus::Error(
                "Design mode requires a local Svelte or SvelteKit project folder.".to_owned(),
            );
            return;
        }

        if self.design.project_root.as_ref() != Some(&root) {
            self.design.reset_session();
            self.design.project_root = Some(root.clone());
        }

        if self.design.client.is_some() || self.design.has_error() {
            return;
        }

        let Some(node_bin) = resolve_node() else {
            self.design.status = DesignStatus::Error(
                "Node.js runtime not found. Install Node.js or set MERU_NODE.".to_owned(),
            );
            return;
        };
        let Some(engine_dir) = resolve_engine_dir(None) else {
            self.design.status = DesignStatus::Error(
                "Meru design engine not found. Build `engine/` or set MERU_ENGINE_DIR.".to_owned(),
            );
            return;
        };

        let proxy = self
            .design
            .window_proxy
            .clone()
            .or_else(|| self.link.proxy.clone());
        #[cfg(test)]
        let test_events = self.design.test_events.clone();
        let current = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let current_events = Arc::clone(&current);
        let on_event = Arc::new(move |event: DesignEvent| {
            if !current_events.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            #[cfg(test)]
            if let Some(events) = &test_events {
                let _ = events.send(event);
                return;
            }
            if let Some(proxy) = &proxy {
                let _ = proxy.send_event(UserEvent::Design(DesignUserEvent::Daemon(event)));
            }
        });

        match DesignClient::spawn(&node_bin, &engine_dir, on_event) {
            Ok(client) => {
                self.design.status = DesignStatus::Starting;
                self.design.last_error = None;
                let mut params = serde_json::json!({ "root": root.to_string_lossy() });
                if let Some(active_path) = active_file.as_deref()
                    && let Some(map) = params.as_object_mut()
                {
                    map.insert(
                        "activeFile".to_owned(),
                        serde_json::json!(active_path.to_string_lossy()),
                    );
                }
                match client.send("project.open", params) {
                    Ok(id) => {
                        self.design.pending_project_open = Some(id);
                        self.design.client = Some(client);
                        self.design.client_current = Some(current);
                        self.design.dev_server_stopped = false;
                        self.seed_design_doc_revisions();
                    }
                    Err(err) => {
                        self.design.status = DesignStatus::Error(err);
                    }
                }
            }
            Err(err) => {
                self.design.status = DesignStatus::Error(err);
            }
        }
    }

    /// Returns the active file when Design must switch to the nested project that owns it.
    pub(crate) fn design_follow_request(&self) -> Option<PathBuf> {
        if self.design.mode != AppMode::Design
            || self.design.client.is_none()
            || self.design.pending_project_open.is_some()
            || self.design.pending_dev_start.is_some()
        {
            return None;
        }
        let project = self.design.project.as_ref()?;
        let active = self.editor.active()?.path.as_deref()?;
        if self.design.follow_attempt.as_deref() == Some(active) {
            return None;
        }
        let root = self.editor.root()?;
        if winc_backend::is_remote(root) {
            return None;
        }
        design_follow_target(root, Path::new(&project.root), active)?;
        Some(active.to_path_buf())
    }

    /// Reopens the design session on the project that owns the active `.svelte` tab.
    pub(crate) fn follow_active_design_project(&mut self) {
        let active = self.editor.active().and_then(|d| d.path.as_deref());
        if self.design.follow_attempt.as_deref() != active {
            self.design.follow_attempt = None;
        }
        let Some(active) = self.design_follow_request() else {
            return;
        };
        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            return;
        };
        self.design.clear_project_state();
        self.design.status = DesignStatus::Starting;
        let params = serde_json::json!({
            "root": root.to_string_lossy(),
            "activeFile": active.to_string_lossy(),
        });
        self.design.follow_attempt = Some(active);
        let res = self
            .design
            .client
            .as_ref()
            .map(|c| c.send("project.open", params));
        match res {
            Some(Ok(id)) => {
                self.design.pending_project_open = Some(id);
                self.seed_design_doc_revisions();
            }
            Some(Err(err)) => {
                self.design.status = DesignStatus::Error(err);
            }
            None => {}
        }
        self.relayout();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// Clears any error and restarts the Design mode daemon/dev server.
    pub(crate) fn retry_design(&mut self) {
        // A session that the canvas started stays the canvas's (B23).
        let for_canvas = self.design.started_for_canvas;
        self.design.reset_session();
        self.ensure_design_session();
        self.design.started_for_canvas = for_canvas && self.design.client.is_some();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// Reloads the active design surface in the webview.
    pub(crate) fn reload_design(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(webview) = &self.design.webview {
            webview.reload();
        }
        if self.design.client.is_none() || self.design.has_error() {
            self.retry_design();
        }
    }

    /// Switches between [`DesignSubMode::Page`] and [`DesignSubMode::Component`].
    pub(crate) fn set_design_sub_mode(&mut self, sub_mode: DesignSubMode) {
        if self.design.sub_mode == sub_mode {
            return;
        }
        self.design.sub_mode = sub_mode;
        self.design.clear_selection_state();
        self.design.layers.clear();
        self.design.harness_error = None;
        self.design.wrapped_by = None;
        if sub_mode == DesignSubMode::Page {
            self.design.prop_values.clear();
            self.design.props_component = None;
            self.design.component_props.clear();
            self.design.fields.prop_fields.clear();
        }
        if sub_mode == DesignSubMode::Component {
            let active_rel = self.active_design_file_rel(None);
            if let Some(project) = &self.design.project {
                if let Some(rel) = active_rel
                    .as_deref()
                    .filter(|r| is_svelte_path(Path::new(r)))
                    && let Some(comp) = project.components.iter().find(|c| c.file == rel)
                {
                    self.design.active_component = Some(comp.file.clone());
                } else if self.design.active_component.is_none() {
                    self.design.active_component =
                        pick_default_component(&project.components, active_rel.as_deref());
                }
            }
            if self.design.harness_live
                && matches!(self.design.status, DesignStatus::Live { .. })
                && let Some(file) = self.design.active_component.clone()
            {
                self.dispatch_harness_component(&file);
                self.request_design_props(&file);
                self.relayout();
                self.sync_design_webview();
                self.request_redraw();
                return;
            }
        }
        if self.design.client.is_some() && self.design.project.is_some() {
            self.start_design_dev_server();
        }
        self.relayout();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// Opens the native macOS target selector dropdown menu (or cycles on non-macOS).
    pub(crate) fn open_design_target_menu(&mut self) {
        #[cfg(target_os = "macos")]
        {
            let Some(window) = self.window.handle.clone() else {
                self.cycle_design_target();
                return;
            };
            if self.design.project.is_none() {
                return;
            }
            self.dismiss_popup();
            self.overlays.context_menu = None;
            self.design.pending_target_menu.clear();
            self.design.target_menu_id = self.design.target_menu_id.wrapping_add(1);
            let menu_id = self.design.target_menu_id;

            let anchor_rect = self
                .hits
                .design
                .iter()
                .find(|(_, hit)| *hit == DesignHit::TargetSelector)
                .map_or_else(
                    || {
                        Rect::new(
                            self.design.layout.toolbar.x + 150.0,
                            self.design.layout.toolbar.y + 6.0,
                            120.0,
                            24.0,
                        )
                    },
                    |(rect, _)| *rect,
                );
            let (ax, ay) = crate::app::input::context_menu::menu_below(anchor_rect);
            let zoom = f64::from(self.zoom());
            let place = crate::macos::MenuPlace {
                at: (f64::from(ax) * zoom, f64::from(ay) * zoom),
                at_checked: false,
                right_aligned: false,
                min_width: f64::from(anchor_rect.w) * zoom,
            };
            let proxy = self
                .design
                .window_proxy
                .clone()
                .or_else(|| self.link.proxy.clone());

            let Some(project) = self.design.project.as_ref() else {
                return;
            };
            let mut choices = Vec::new();
            let mut items: Vec<Option<crate::macos::MenuItem<'_>>> = Vec::new();

            match self.design.sub_mode {
                DesignSubMode::Page => {
                    for page in &project.pages {
                        choices.push(DesignTargetChoice::Page(page.route.clone()));
                        let tag = choices.len() as isize;
                        let checked = normalize_route(&page.route) == self.design.active_route;
                        items.push(Some(design_menu_item(
                            &page.route,
                            page.file.as_deref(),
                            true,
                            checked,
                            tag,
                        )));
                    }
                }
                DesignSubMode::Component => {
                    let mut last_category: Option<Option<&str>> = None;
                    for comp in &project.components {
                        let category = comp.category.as_deref();
                        if last_category != Some(category) {
                            if last_category.is_some() {
                                items.push(None);
                            }
                            if let Some(cat) = category {
                                items.push(Some(design_menu_item(cat, None, false, false, 0)));
                            }
                            last_category = Some(category);
                        }
                        choices.push(DesignTargetChoice::Component(comp.file.clone()));
                        let tag = choices.len() as isize;
                        let checked =
                            self.design.active_component.as_deref() == Some(comp.file.as_str());
                        items.push(Some(design_menu_item(
                            &comp.name,
                            Some(&comp.file),
                            true,
                            checked,
                            tag,
                        )));
                    }
                }
            }

            if choices.is_empty() {
                return;
            }

            let shown = crate::macos::popup_menu(&window, &items, place, move || {
                if let Some(proxy) = &proxy {
                    let _ = proxy.send_event(UserEvent::Design(
                        DesignUserEvent::TargetMenuClosed(menu_id),
                    ));
                }
            });
            drop(items);
            if shown {
                self.design.pending_target_menu = choices;
            } else {
                self.cycle_design_target();
            }
        }
        #[cfg(not(target_os = "macos"))]
        self.cycle_design_target();
    }

    /// Applies the item chosen from the native Design target selector menu.
    pub(crate) fn handle_design_menu_command(&mut self, tag: isize) {
        let Some(idx) = usize::try_from(tag).ok().and_then(|t| t.checked_sub(1)) else {
            return;
        };
        let Some(choice) = self.design.pending_target_menu.get(idx).cloned() else {
            return;
        };
        self.design.pending_target_menu.clear();
        match choice {
            DesignTargetChoice::Page(route) => self.navigate_design_route(route),
            DesignTargetChoice::Component(file) => self.select_design_component(file),
        }
    }

    /// Dispatches an instant component switch command to the mounted component harness.
    fn dispatch_harness_component(&self, file: &str) {
        #[cfg(target_os = "macos")]
        if let Some(webview) = &self.design.webview {
            let cmd = serde_json::json!({
                "__surface": true,
                "frame": "harness",
                "cmd": "component",
                "file": file,
                "props": {},
            });
            if let Ok(json) = serde_json::to_string(&cmd) {
                let js = format!("window.__meruHostDispatch && window.__meruHostDispatch({json});");
                webview.eval_js(&js);
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = file;
    }

    /// Switches the active `Component` preview target to `file`, dispatching directly when
    /// the component harness is already live or restarting the dev server otherwise.
    fn select_design_component(&mut self, file: String) {
        if self.design.active_component.as_deref() == Some(file.as_str())
            && self.design.sub_mode == DesignSubMode::Component
            && matches!(self.design.status, DesignStatus::Live { .. })
            && self.design.harness_error.is_none()
        {
            return;
        }
        self.design.clear_selection_state();
        self.design.dom_state.css_options.clear();
        self.design.layers.clear();
        self.design.harness_error = None;
        self.design.wrapped_by = None;
        self.design.prop_values.clear();
        self.design.props_component = None;
        self.sync_prop_fields();
        if self.design.sub_mode == DesignSubMode::Component
            && self.design.harness_live
            && matches!(self.design.status, DesignStatus::Live { .. })
        {
            self.design.active_component = Some(file.clone());
            self.dispatch_harness_component(&file);
            self.request_design_props(&file);
            self.relayout();
            self.sync_design_webview();
            self.request_redraw();
            return;
        }
        self.design.active_component = Some(file);
        self.design.sub_mode = DesignSubMode::Component;
        if self.design.client.is_some() {
            self.start_design_dev_server();
        }
        self.relayout();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// Syncs Design mode preview when a `.svelte` file is clicked in the file tree.
    ///
    /// Returns `true` if Design mode handled the file (keeping Design mode active), or `false`
    /// if not in Design mode, not a `.svelte` file, or outside the project root.
    pub(crate) fn select_design_file(&mut self, abs_path: &Path) -> bool {
        if self.design.mode != AppMode::Design || !is_svelte_path(abs_path) {
            return false;
        }
        let Some(rel) = self.design_relative_path(abs_path, None) else {
            return false;
        };
        let matched_route = self
            .design
            .project
            .as_ref()
            .and_then(|p| {
                p.pages
                    .iter()
                    .find(|page| page.file.as_deref() == Some(rel.as_str()))
            })
            .map(|page| page.route.clone());

        if let Some(route) = matched_route {
            let was_page = self.design.sub_mode == DesignSubMode::Page;
            self.design.sub_mode = DesignSubMode::Page;
            self.design.clear_selection_state();
            self.design.layers.clear();
            self.design.harness_error = None;
            self.design.wrapped_by = None;
            if was_page && matches!(self.design.status, DesignStatus::Live { .. }) {
                self.navigate_design_route(route);
            } else {
                self.design.active_route = normalize_route(&route);
                if self.design.client.is_some() {
                    self.start_design_dev_server();
                }
            }
            self.relayout();
            self.sync_design_webview();
            self.request_redraw();
            return true;
        }

        self.select_design_component(rel);
        true
    }

    /// Cycles the active route (`Page` mode) or component (`Component` mode).
    pub(crate) fn cycle_design_target(&mut self) {
        let Some(project) = &self.design.project else {
            return;
        };
        match self.design.sub_mode {
            DesignSubMode::Page => {
                if project.pages.is_empty() {
                    return;
                }
                let next_idx = project
                    .pages
                    .iter()
                    .position(|p| p.route == self.design.active_route)
                    .map_or(0, |i| (i + 1) % project.pages.len());
                let route = project.pages[next_idx].route.clone();
                self.navigate_design_route(route);
            }
            DesignSubMode::Component => {
                if project.components.is_empty() {
                    return;
                }
                let next_idx = self
                    .design
                    .active_component
                    .as_deref()
                    .and_then(|cur| project.components.iter().position(|c| c.file == cur))
                    .map_or(0, |i| (i + 1) % project.components.len());
                let comp = project.components[next_idx].file.clone();
                self.select_design_component(comp);
            }
        }
    }

    /// Navigates the active `Page` mode dev server view to `route`.
    pub(crate) fn navigate_design_route(&mut self, route: String) {
        let route = normalize_route(&route);
        if self.design.active_route == route {
            return;
        }
        self.design.active_route = route.clone();
        self.design.clear_selection_state();
        self.design.dom_state.css_options.clear();
        self.design.layers.clear();
        self.design.harness_error = None;
        self.design.wrapped_by = None;
        if let DesignStatus::Live { url, port } = &mut self.design.status {
            let next_url = if url.contains("://") {
                replace_url_path(url, &route)
            } else {
                format!("http://127.0.0.1:{port}{route}")
            };
            *url = next_url.clone();
            #[cfg(target_os = "macos")]
            if let Some(webview) = &mut self.design.webview {
                webview.load_url(&next_url);
            }
        } else if self.design.client.is_some() && self.design.project.is_some() {
            self.start_design_dev_server();
        }
        self.relayout();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// Updates the viewport breakpoint preset and repositions the webview.
    pub(crate) fn set_design_breakpoint(&mut self, breakpoint: Breakpoint) {
        if self.design.breakpoint == breakpoint {
            return;
        }
        self.design.breakpoint = breakpoint;
        self.relayout();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// Updates the active bridge interaction tool (`Select` or `Interact`).
    pub(crate) fn set_design_tool(&mut self, tool: DesignTool) {
        if self.design.tool == tool {
            return;
        }
        self.design.tool = tool;
        self.push_design_tool_to_webview();
        self.relayout();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// Dispatches `HostCommand::SetTool` to the loaded bridge script.
    fn push_design_tool_to_webview(&self) {
        #[cfg(target_os = "macos")]
        if let Some(webview) = &self.design.webview {
            let cmd = HostCommand::SetTool(self.design.tool.to_protocol()).to_surface_value(None);
            if let Ok(json) = serde_json::to_string(&cmd) {
                let js = format!("window.__meruHostDispatch && window.__meruHostDispatch({json});");
                webview.eval_js(&js);
            }
        }
    }

    /// Sends `dev.start` for the active sub-mode, route, and component.
    pub(crate) fn start_design_dev_server(&mut self) {
        if self.design.client.is_none() {
            return;
        }
        let mut params = serde_json::Map::new();
        let mode_val = serde_json::to_value(self.design.sub_mode.to_dev_mode())
            .unwrap_or(serde_json::Value::String("page".to_owned()));
        params.insert("mode".to_owned(), mode_val);
        match self.design.sub_mode {
            DesignSubMode::Page => {
                params.insert(
                    "route".to_owned(),
                    serde_json::Value::String(self.design.active_route.clone()),
                );
            }
            DesignSubMode::Component => {
                if let Some(file) = &self.design.active_component {
                    params.insert(
                        "componentFile".to_owned(),
                        serde_json::Value::String(file.clone()),
                    );
                }
            }
        }
        self.design.status = DesignStatus::Starting;
        self.design.harness_live = false;
        self.design.harness_error = None;
        self.design.wrapped_by = None;
        self.design.prop_values.clear();
        self.design.props_component = None;
        if self.design.sub_mode == DesignSubMode::Page {
            self.design.component_props.clear();
            self.design.fields.prop_fields.clear();
        } else {
            self.sync_prop_fields();
        }
        #[cfg(target_os = "macos")]
        if let Some(webview) = &mut self.design.webview {
            webview.clear_last_url();
        }
        self.sync_design_webview();
        let res = self
            .design
            .client
            .as_ref()
            .map(|c| c.send("dev.start", serde_json::Value::Object(params)));
        match res {
            Some(Ok(id)) => {
                self.design.pending_dev_start = Some(id);
            }
            Some(Err(err)) => {
                self.design.status = DesignStatus::Error(err);
                self.sync_design_webview();
            }
            None => {}
        }
    }

    /// Jumps from a selected design element back to its source location in Code mode.
    pub(crate) fn jump_to_design_ref(&mut self, r: &ElementRef) {
        let target_path = self.resolve_design_file_path(&r.file);
        let line = r.line.saturating_sub(1) as usize;
        let col = r.col.saturating_sub(1) as usize;
        self.set_app_mode(AppMode::Code);
        self.open_path_then(&target_path, move |app| {
            app.set_focus(Focus::Editor);
            app.go_to(line, col, 0);
        });
    }

    /// Resolves a project-relative or absolute bridge file path against the active root.
    fn resolve_design_file_path(&self, file: &str) -> PathBuf {
        let path = PathBuf::from(file);
        if path.is_absolute() {
            return path;
        }
        if let Some(root) = self
            .design
            .project
            .as_ref()
            .map(|p| Path::new(&p.root))
            .or(self.design.project_root.as_deref())
            .or_else(|| self.editor.root())
        {
            return root.join(path);
        }
        path
    }

    /// Handles an incoming [`DesignUserEvent`] on the UI thread.
    pub(crate) fn handle_design_event(&mut self, event: DesignUserEvent) {
        match event {
            DesignUserEvent::Daemon(daemon_event) => self.handle_design_daemon_event(daemon_event),
            DesignUserEvent::Bridge(raw_json) => self.handle_design_bridge_message(&raw_json),
            DesignUserEvent::TargetMenuClosed(id) => {
                if self.design.target_menu_id == id {
                    self.design.pending_target_menu.clear();
                }
            }
        }
    }

    /// Processes an asynchronous [`DesignEvent`] from [`DesignClient`].
    fn handle_design_daemon_event(&mut self, event: DesignEvent) {
        match event {
            DesignEvent::Response { id, result } => {
                if self.design.pending_project_open == Some(id) {
                    self.design.pending_project_open = None;
                    self.design.pending_edits.clear();
                    match serde_json::from_value::<ProjectInfo>(result) {
                        Ok(info) => {
                            let default_route = if info.pages.iter().any(|p| p.route == "/") {
                                "/".to_owned()
                            } else {
                                info.pages
                                    .first()
                                    .map_or_else(|| "/".to_owned(), |p| p.route.clone())
                            };
                            let active_rel = self.active_design_file_rel(Some(Path::new(&info.root)));
                            let active_route = active_rel.as_deref().and_then(|rel| {
                                info.pages
                                    .iter()
                                    .find(|p| p.file.as_deref() == Some(rel))
                                    .map(|p| p.route.clone())
                            });
                            let default_component =
                                pick_default_component(&info.components, active_rel.as_deref());
                            self.design.active_route = active_route.unwrap_or(default_route);
                            self.design.active_component = default_component;
                            self.design.project = Some(info);
                            self.start_design_dev_server();
                        }
                        Err(err) => {
                            self.design.status =
                                DesignStatus::Error(format!("Invalid project.open response: {err}"));
                        }
                    }
                    self.request_redraw();
                } else if self.design.pending_dev_start == Some(id) {
                    self.design.pending_dev_start = None;
                    match serde_json::from_value::<DevServerInfo>(result) {
                        Ok(info) => {
                            self.design.dev_origin = Some(live::url_origin(&info.url));
                            self.design.status = DesignStatus::Live {
                                url: info.url.clone(),
                                port: info.port,
                            };
                            self.design.harness_live =
                                self.design.sub_mode == DesignSubMode::Component;
                            self.design.last_error = None;
                            self.flush_all_dirty_design_drafts();
                            if self.design.harness_live
                                && let Some(file) = self.design.active_component.clone()
                            {
                                self.request_design_props(&file);
                            }
                            self.sync_design_webview();
                            #[cfg(target_os = "macos")]
                            if let Some(webview) = &mut self.design.webview {
                                webview.load_url(&info.url);
                            }
                        }
                        Err(err) => {
                            self.design.status =
                                DesignStatus::Error(format!("Invalid dev.start response: {err}"));
                            self.sync_design_webview();
                        }
                    }
                    self.request_redraw();
                } else if self
                    .design
                    .pending_inspect
                    .as_ref()
                    .is_some_and(|(req_id, ..)| *req_id == id)
                {
                    self.handle_inspect_at_response(id, result);
                } else if self
                    .design
                    .pending_props
                    .as_ref()
                    .is_some_and(|(req_id, _)| *req_id == id)
                {
                    self.handle_inspect_props_response(id, result);
                } else if self.design.pending_edits.contains_key(&id) {
                    self.handle_edit_apply_response(id, result);
                }
            }
            DesignEvent::Error { id, code: _, message } => {
                if self.design.pending_project_open == Some(id) {
                    self.design.pending_project_open = None;
                    self.design.pending_edits.clear();
                    self.design.status = DesignStatus::Error(message);
                    self.sync_design_webview();
                    self.request_redraw();
                } else if self.design.pending_dev_start == Some(id) {
                    self.design.pending_dev_start = None;
                    self.design.harness_live = false;
                    self.design.status = DesignStatus::Error(message);
                    self.sync_design_webview();
                    self.request_redraw();
                } else if self
                    .design
                    .pending_inspect
                    .as_ref()
                    .is_some_and(|(req_id, ..)| *req_id == id)
                {
                    self.design.pending_inspect = None;
                    self.design.last_edit_error = Some(message);
                    self.request_redraw();
                } else if self
                    .design
                    .pending_props
                    .as_ref()
                    .is_some_and(|(req_id, _)| *req_id == id)
                {
                    self.design.pending_props = None;
                    self.design.last_edit_error = Some(message);
                    self.request_redraw();
                } else if self.design.pending_edits.contains_key(&id) {
                    self.handle_edit_apply_error(id, message);
                } else {
                    self.design.last_error = Some(message);
                }
            }
            DesignEvent::Notification { .. } | DesignEvent::Stderr(_) => {}
            DesignEvent::Exited(code) => {
                self.design.client = None;
                self.design.pending_project_open = None;
                self.design.pending_dev_start = None;
                self.design.pending_inspect = None;
                self.design.pending_props = None;
                self.design.pending_edits.clear();
                self.design.harness_live = false;
                self.design.dev_origin = None;
                // Live frames show the stop as an error with Try Again, as Design mode does (B15).
                let for_canvas = std::mem::take(&mut self.design.started_for_canvas);
                let shown = self.design.mode == AppMode::Design || for_canvas;
                if shown && !self.design.has_error() {
                    let detail = code.map_or_else(
                        || "terminated by signal".to_owned(),
                        |c| format!("exited with status {c}"),
                    );
                    self.design.status =
                        DesignStatus::Error(format!("Design daemon {detail}."));
                    self.sync_design_webview();
                    self.request_redraw();
                } else if !self.design.has_error() {
                    self.design.status = DesignStatus::Idle;
                }
            }
        }
    }

    /// Processes a JSON [`BridgeMessage`] emitted by `WKScriptMessageHandler`.
    fn handle_design_bridge_message(&mut self, raw_json: &str) {
        let msg: BridgeMessage = match serde_json::from_str(raw_json) {
            Ok(msg) => msg,
            Err(err) => {
                eprintln!("meru-design: invalid bridge message: {err}");
                return;
            }
        };
        match msg {
            BridgeMessage::Ready {
                frame, url, route, ..
            } => {
                if !frame.is_empty() {
                    self.design.bridge_frame = frame;
                }
                if self.design.sub_mode == DesignSubMode::Page && !route.is_empty() {
                    let norm_route = normalize_route(&route);
                    self.design.active_route = norm_route.clone();
                    if let DesignStatus::Live { url: live_url, .. } = &mut self.design.status {
                        let next_url = if url.contains("://") {
                            url
                        } else {
                            replace_url_path(live_url, &norm_route)
                        };
                        *live_url = next_url;
                        #[cfg(target_os = "macos")]
                        if let Some(webview) = &mut self.design.webview {
                            webview.set_last_url(live_url);
                        }
                    }
                }
                let frame_name = self.design.bridge_frame.clone();
                self.push_design_init_to_webview(&frame_name, true);
                self.push_design_tool_to_webview();
                self.flush_pending_canvas_select();
                self.request_redraw();
            }
            BridgeMessage::Route { route } => {
                if self.design.sub_mode == DesignSubMode::Page && !route.is_empty() {
                    let norm_route = normalize_route(&route);
                    self.design.active_route = norm_route.clone();
                    if let DesignStatus::Live { url, .. } = &mut self.design.status {
                        let next_url = replace_url_path(url, &norm_route);
                        *url = next_url;
                        #[cfg(target_os = "macos")]
                        if let Some(webview) = &mut self.design.webview {
                            webview.set_last_url(url);
                        }
                    }
                    self.request_redraw();
                }
            }
            BridgeMessage::Navigate { route } => {
                if self.design.sub_mode == DesignSubMode::Page {
                    self.navigate_design_route(route);
                }
            }
            BridgeMessage::Select { r#ref, .. } => {
                let file = r#ref.file.clone();
                let line = r#ref.line;
                let col = r#ref.col;
                let changed = self.design.selected_ref.as_ref().is_none_or(|prev| {
                    prev.file != file || prev.line != line || prev.col != col
                });
                if changed {
                    self.design.inspector_scroll = 0.0;
                    if self.design.dom_state.r#ref.as_ref().is_none_or(|dom_ref| {
                        dom_ref.file != file || dom_ref.line != line || dom_ref.col != col
                    }) {
                        self.design.dom_state.clear_element();
                    }
                }
                self.design.selected_ref = Some(r#ref);
                self.design.harness_error = None;
                self.design.last_edit_error = None;
                self.sync_layer_selection();
                self.request_design_inspect(&file, line, col);
                self.relayout();
                self.sync_design_webview();
                self.request_redraw();
            }
            BridgeMessage::Dblclick { r#ref } => {
                self.design.selected_ref = Some(r#ref.clone());
                self.jump_to_design_ref(&r#ref);
            }
            BridgeMessage::Layers { layers } => {
                self.design.layers = inspector::flatten_layers(&layers);
                self.sync_layer_selection();
                self.request_redraw();
            }
            BridgeMessage::Computed { r#ref: _, styles } => {
                self.design.computed_styles = styles.into_iter().collect();
                self.sync_style_fields_from_computed();
                self.request_redraw();
            }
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
                let dom = &mut self.design.dom_state;
                dom.r#ref = r#ref;
                dom.live_tag = live_tag;
                dom.live_text = live_text;
                dom.live_classes = live_classes;
                dom.live_attrs = live_attrs;
                dom.box_size = box_size;
                dom.matched_rules = matched_rules;
                dom.css_options = css_options
                    .into_iter()
                    .filter(|(_, opts)| !opts.is_empty())
                    .collect();
                if !styles.is_empty() {
                    dom.styles = styles.clone();
                    self.design.computed_styles = styles.into_iter().collect();
                    self.sync_style_fields_from_computed();
                } else {
                    dom.styles.clear();
                }
                self.sync_prop_fields();
                self.request_redraw();
            }
            BridgeMessage::HarnessOk { file: _, wrapped_by } => {
                self.design.harness_error = None;
                self.design.wrapped_by = wrapped_by;
                self.relayout();
                self.sync_design_webview();
                self.request_redraw();
            }
            BridgeMessage::HarnessError {
                file,
                phase: _,
                error,
            } => {
                let comp_file = file
                    .as_deref()
                    .or(self.design.active_component.as_deref());
                let suggested_route = self
                    .design
                    .project
                    .as_ref()
                    .zip(comp_file)
                    .and_then(|(project, f)| find_matching_showcase_route(&project.pages, f));
                self.design.harness_error = Some(HarnessErrorBanner {
                    file: file.or_else(|| self.design.active_component.clone()),
                    message: error.message,
                    missing_context: error.missing_context,
                    suggested_parent: error.suggested_parent,
                    suggested_route,
                });
                self.design.wrapped_by = None;
                self.design.clear_selection_state();
                self.relayout();
                self.sync_design_webview();
                self.request_redraw();
            }
            BridgeMessage::Log { level, message } => {
                if !matches!(level, meru_design::LogLevel::Info) {
                    eprintln!("meru-design bridge ({level:?}): {message}");
                }
            }
            BridgeMessage::Hover { .. }
            | BridgeMessage::Commit { .. }
            | BridgeMessage::Live { .. }
            | BridgeMessage::Pin { .. }
            | BridgeMessage::Scroll { .. } => {}
        }
    }

    /// Returns `true` if any floating `cpui-render` overlay or maximized dock covers the center area.
    ///
    /// Used for **BF-005** airspace occlusion so the native `WKWebView` hides cleanly whenever
    /// overlays are visible above it.
    #[must_use]
    pub(crate) fn has_design_overlay(&self) -> bool {
        self.settings.open
            || self.settings.motion.is_some()
            || self.overlays.has_dialog()
            || self.motion.dialog_card.closing().is_some()
            || self.overlays.alert.is_some()
            || self.motion.alert_card.closing().is_some()
            || self.popup().is_some()
            || self.motion.menu_card.closing().is_some()
            || self.overlays.has_native_menu()
            || self.overlays.picker.open
            || self.overlays.picker.places_out.is_some()
            || self.motion.bar_card.closing().is_some()
            || self.search_dialog.open
            || self.motion.search_card.closing().is_some()
            || self.tab_switch.list.is_some()
            || self.bars.goto_input.is_some()
            || self.overlays.color_picker.is_some()
            || self.hits.suggest_card.is_some()
            || self.hits.suggest_doc.is_some()
            || self.terminal.fullscreen_dock().is_some()
            || (self.git.panel.full && self.git_panel_shown())
    }

    /// Synchronizes the native `WKWebView` bounds, visibility, and URL with [`DesignState`].
    #[cfg(target_os = "macos")]
    pub(crate) fn sync_design_webview(&mut self) {
        let Some(window) = self.window.handle.clone() else {
            return;
        };
        let viewport = self.design.layout.viewport;
        let overlay_open = self.has_design_overlay();
        let should_show = self.design.mode == AppMode::Design
            && matches!(self.design.status, DesignStatus::Live { .. })
            && !overlay_open
            && !self.window.hidden
            && viewport.w > 10.0
            && viewport.h > 10.0
            && !self.design.has_error();

        // Lazily create the WKWebView on first entry to Design mode with a window-bound proxy.
        if self.design.mode == AppMode::Design && self.design.webview.is_none() {
            let proxy = self
                .design
                .window_proxy
                .clone()
                .or_else(|| self.link.proxy.clone());
            self.design.webview = crate::macos::DesignWebView::new(&window, move |json| {
                if let Some(proxy) = &proxy {
                    let _ = proxy.send_event(UserEvent::Design(DesignUserEvent::Bridge(json)));
                }
            });
        }

        let live_url = match &self.design.status {
            DesignStatus::Live { url, .. } => Some(url.clone()),
            _ => None,
        };
        let window_h = self.layout.window.h;
        let zoom = self.zoom();

        if let Some(webview) = &mut self.design.webview {
            webview.set_frame(&window, viewport, window_h, zoom);
            webview.set_visible(&window, should_show);
            if should_show && let Some(url) = live_url {
                webview.load_url(&url);
            }
        }
    }

    /// Non-macOS no-op stub for [`Self::sync_design_webview`].
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn sync_design_webview(&mut self) {}

    /// Records current revisions of open design-eligible buffers when the daemon starts.
    fn seed_design_doc_revisions(&mut self) {
        self.design.doc_revisions.clear();
        for doc in &self.editor.documents {
            if let Some(path) = &doc.path
                && is_design_draft_path(path)
            {
                self.design.doc_revisions.insert(path.clone(), doc.revision);
            }
        }
    }

    /// Immediately syncs all currently dirty design buffers when the dev server becomes live.
    fn flush_all_dirty_design_drafts(&mut self) {
        let Some(root) = self.design_root_for_sync() else {
            return;
        };
        let Some(client) = &self.design.client else {
            return;
        };
        for doc in &self.editor.documents {
            let Some(path) = &doc.path else {
                continue;
            };
            if !is_design_draft_path(path) {
                continue;
            }
            self.design.doc_revisions.insert(path.clone(), doc.revision);
            if doc.is_dirty()
                && let Some(rel) = relative_design_path(&root, path)
                && let Some(rope) = doc.text().rope()
            {
                let text = rope.to_string();
                if client
                    .send("draft.sync", serde_json::json!({ "file": rel, "content": text }))
                    .is_ok()
                {
                    self.design.synced_drafts.insert(path.clone());
                }
            }
        }
    }

    /// Detects open-buffer edits and flushes debounced `draft.sync` / `draft.clear` RPCs.
    ///
    /// Also resets or restarts the design session if the workspace root changed while in Design mode.
    pub(crate) fn design_draft_tick(&mut self, now: Instant) -> Option<Instant> {
        // Keep session aligned if the workspace folder was opened/closed while in Design mode.
        let current_root = self.editor.root().map(Path::to_path_buf);
        if self.design.mode == AppMode::Design && self.design.project_root != current_root {
            self.ensure_design_session();
            self.sync_design_webview();
            self.request_redraw();
        } else if self.design.client.is_some() && self.design.project_root != current_root {
            self.design.reset_session();
            self.sync_design_webview();
        }
        self.follow_active_design_project();

        self.design.client.as_ref()?;

        let root = self.design_root_for_sync()?;

        // Observe revision changes on all open documents eligible for design draft sync.
        let mut open_paths = HashSet::new();
        for doc in &self.editor.documents {
            let Some(path) = &doc.path else {
                continue;
            };
            if !is_design_draft_path(path) {
                continue;
            }
            open_paths.insert(path.clone());
            let prev = self.design.doc_revisions.get(path).copied();
            if prev != Some(doc.revision) {
                self.design.doc_revisions.insert(path.clone(), doc.revision);
                if prev.is_some() || doc.is_dirty() {
                    self.design
                        .pending_drafts
                        .insert(path.clone(), now + DRAFT_SYNC_DEBOUNCE);
                }
            }
        }

        // Clean up tracked drafts for closed tabs.
        let closed: Vec<PathBuf> = self
            .design
            .doc_revisions
            .keys()
            .filter(|p| !open_paths.contains(*p))
            .cloned()
            .collect();
        for path in closed {
            self.design.doc_revisions.remove(&path);
            self.design.pending_drafts.remove(&path);
            if self.design.synced_drafts.remove(&path)
                && let Some(rel) = relative_design_path(&root, &path)
                && let Some(client) = &self.design.client
            {
                let _ = client.send("draft.clear", serde_json::json!({ "file": rel }));
            }
        }

        // Flush any due pending drafts.
        let due: Vec<PathBuf> = self
            .design
            .pending_drafts
            .iter()
            .filter(|&(_, deadline)| now >= *deadline)
            .map(|(path, _)| path.clone())
            .collect();

        for path in due {
            self.design.pending_drafts.remove(&path);
            let Some(rel) = relative_design_path(&root, &path) else {
                continue;
            };
            let Some(doc) = self
                .editor
                .documents
                .iter()
                .find(|d| d.path.as_ref() == Some(&path))
            else {
                continue;
            };
            let Some(client) = &self.design.client else {
                continue;
            };
            if doc.is_dirty() {
                if let Some(rope) = doc.text().rope() {
                    let text = rope.to_string();
                    if client
                        .send("draft.sync", serde_json::json!({ "file": rel, "content": text }))
                        .is_ok()
                    {
                        self.design.synced_drafts.insert(path);
                    }
                }
            } else if self.design.synced_drafts.remove(&path) {
                let _ = client.send("draft.clear", serde_json::json!({ "file": rel }));
            }
        }

        self.design.pending_drafts.values().copied().min()
    }

    /// Returns the resolved Svelte project root used to compute relative `draft.sync` paths.
    fn design_root_for_sync(&self) -> Option<PathBuf> {
        if self.design.pending_project_open.is_some() {
            return None;
        }
        self.design
            .project
            .as_ref()
            .map(|p| PathBuf::from(&p.root))
    }

    /// Returns the active editor tab's forward-slash project-relative path, if any.
    fn active_design_file_rel(&self, extra_root: Option<&Path>) -> Option<String> {
        let path = self.editor.active()?.path.as_deref()?;
        self.design_relative_path(path, extra_root)
    }

    /// Converts `abs_path` into a forward-slash path relative to the active design project root.
    fn design_relative_path(&self, abs_path: &Path, extra_root: Option<&Path>) -> Option<String> {
        if let Some(project) = &self.design.project {
            return [extra_root, Some(Path::new(&project.root))]
                .into_iter()
                .flatten()
                .find_map(|root| relative_design_path(root, abs_path));
        }
        [
            extra_root,
            self.design.project_root.as_deref(),
            self.editor.root(),
        ]
        .into_iter()
        .flatten()
        .find_map(|root| relative_design_path(root, abs_path))
    }

    /// Places the `Code | Design` segmented pill in the top bar and shrinks `layout.tabs`
    /// so tabs and buttons never overlap it.
    pub(crate) fn place_mode_switch(&mut self) {
        let l = &mut self.layout;
        let d = &mut self.design.layout;
        d.mode_switch = Rect::default();
        d.mode_code = Rect::default();
        d.mode_design = Rect::default();
        d.mode_canvas = Rect::default();

        const CODE_W: f32 = 48.0;
        const DESIGN_W: f32 = 58.0;
        const CANVAS_W: f32 = 58.0;
        const PILL_PAD: f32 = 2.0;
        const PILL_H: f32 = 24.0;
        let total_w = CODE_W + DESIGN_W + CANVAS_W + 2.0 * PILL_PAD;

        // Reserve space at the right side of the tab bar if there is enough room.
        if l.tabs.w < total_w + TAB_GAP + 60.0 || l.tabs.h <= 0.0 {
            return;
        }
        let x = l.tabs.right() - total_w;
        let y = l.tabs.y + (l.tabs.h - PILL_H) * 0.5;
        d.mode_switch = Rect::new(x, y, total_w, PILL_H);
        d.mode_code = Rect::new(x + PILL_PAD, y + PILL_PAD, CODE_W, PILL_H - 2.0 * PILL_PAD);
        d.mode_design = Rect::new(
            d.mode_code.right(),
            y + PILL_PAD,
            DESIGN_W,
            PILL_H - 2.0 * PILL_PAD,
        );
        d.mode_canvas = Rect::new(
            d.mode_design.right(),
            y + PILL_PAD,
            CANVAS_W,
            PILL_H - 2.0 * PILL_PAD,
        );
        l.tabs.w = (l.tabs.w - (total_w + TAB_GAP)).max(0.0);
    }

    /// Computes [`DesignLayout`] for the center area when in [`AppMode::Design`].
    pub(crate) fn place_design_layout(&mut self) {
        self.design.layout.open_suggested_route = None;
        if self.design.mode != AppMode::Design {
            self.design.layout.toolbar = Rect::default();
            self.design.layout.layers_rail = Rect::default();
            self.design.layout.layers_splitter = Rect::default();
            self.design.layout.canvas = Rect::default();
            self.design.layout.viewport = Rect::default();
            self.design.layout.inspector = Rect::default();
            self.design.layout.inspector_splitter = Rect::default();
            self.design.layout.selection_bar = Rect::default();
            return;
        }
        let show_bottom_bar = self.design.selected_ref.is_some()
            || self.design.harness_error.is_some()
            || self.design.wrapped_by.is_some()
            || self.design.tool == DesignTool::Preview;
        let surface = DesignLayout::compute_body_with_panels(
            self.layout.editor,
            self.design.layout.toolbar,
            self.design.breakpoint,
            show_bottom_bar,
            self.design.show_layers,
            self.design.show_inspector,
            self.design.layers_width,
            self.design.inspector_width,
        );
        self.design.layout.toolbar = surface.toolbar;
        self.design.layout.layers_rail = surface.layers_rail;
        self.design.layout.layers_splitter = surface.layers_splitter;
        self.design.layout.canvas = surface.canvas;
        self.design.layout.viewport = surface.viewport;
        self.design.layout.inspector = surface.inspector;
        self.design.layout.inspector_splitter = surface.inspector_splitter;
        self.design.layout.selection_bar = surface.selection_bar;
    }

    /// Returns `true` when the given Design sidebar splitter is hovered or actively dragged.
    #[must_use]
    pub(crate) fn design_splitter_active(&self, side: DesignSide) -> bool {
        self.pointer.hover == Hover::DesignSplitter(side)
            || matches!(
                self.pointer.drag,
                Drag::DesignSplitter { side: dragged, .. } if dragged == side
            )
    }

    /// Handles dragging the left Layers or right Inspector edge splitter in Design mode.
    pub(in crate::app) fn drag_design_splitter(
        &mut self,
        side: DesignSide,
        start_x: f32,
        start_width: f32,
        x: f32,
    ) {
        let (min, hard_max) = match side {
            DesignSide::Layers => (MIN_LAYERS_W, MAX_LAYERS_W),
            DesignSide::Inspector => (MIN_INSPECTOR_W, MAX_INSPECTOR_W),
        };
        let width = match side {
            DesignSide::Layers => start_width + (x - start_x),
            DesignSide::Inspector => start_width - (x - start_x),
        };
        if width < min * 0.5 {
            let changed = match side {
                DesignSide::Layers => {
                    if self.design.show_layers {
                        self.design.layers_width = start_width.max(min);
                        self.design.show_layers = false;
                        true
                    } else {
                        false
                    }
                }
                DesignSide::Inspector => {
                    if self.design.show_inspector {
                        self.design.inspector_width = start_width.max(min);
                        self.design.show_inspector = false;
                        if matches!(self.focus, Focus::DesignField(_)) {
                            self.set_focus(Focus::Editor);
                        }
                        true
                    } else {
                        false
                    }
                }
            };
            if !changed {
                return;
            }
            self.relayout();
            self.sync_design_webview();
            self.request_redraw();
            return;
        }

        let other_w = match side {
            DesignSide::Layers => {
                if self.design.show_inspector {
                    let rendered = self.design.layout.inspector.w;
                    if rendered > 0.0 {
                        rendered.min(MIN_INSPECTOR_W)
                    } else if self.layout.editor.w >= MIN_LAYERS_W + MIN_INSPECTOR_W + MIN_VIEWPORT_W
                    {
                        MIN_INSPECTOR_W
                    } else {
                        0.0
                    }
                } else {
                    0.0
                }
            }
            DesignSide::Inspector => {
                if self.design.show_layers {
                    let rendered = self.design.layout.layers_rail.w;
                    if rendered > 0.0 {
                        rendered.min(MIN_LAYERS_W)
                    } else if self.layout.editor.w >= MIN_LAYERS_W + MIN_INSPECTOR_W + MIN_VIEWPORT_W
                    {
                        MIN_LAYERS_W
                    } else {
                        0.0
                    }
                } else {
                    0.0
                }
            }
        };
        let max_avail = (self.layout.editor.w - other_w - MIN_VIEWPORT_W)
            .max(min)
            .min(hard_max);
        let clamped = width.clamp(min, max_avail);

        match side {
            DesignSide::Layers => {
                self.design.layers_width = clamped;
                if !self.design.show_layers {
                    self.design.show_layers = true;
                    let frame = self.design.bridge_frame.clone();
                    self.push_design_init_to_webview(&frame, true);
                }
            }
            DesignSide::Inspector => {
                self.design.inspector_width = clamped;
                self.design.show_inspector = true;
            }
        }
        self.relayout();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// Returns `(heading, detail, can_retry)` for centered Design mode empty/error states,
    /// or `None` when the live dev server is ready.
    #[must_use]
    pub(crate) fn design_empty_state(&self) -> Option<(&'static str, String, bool)> {
        if self.editor.root().is_none() {
            return Some((
                "No Project Open",
                "Open a Svelte or SvelteKit project to use Design mode.".to_owned(),
                false,
            ));
        }
        match &self.design.status {
            DesignStatus::Idle => Some((
                "Design Mode",
                "Starting Svelte design session…".to_owned(),
                true,
            )),
            DesignStatus::Starting => Some((
                "Starting Svelte dev server…",
                "Preparing source-mapped design canvas.".to_owned(),
                false,
            )),
            DesignStatus::Error(msg) => Some(("Design Surface Unavailable", msg.clone(), true)),
            DesignStatus::Live { .. } => None,
        }
    }
}

/// Picks the smartest default component from `components`.
///
/// 1. If `active_file` (normalized forward-slash project-relative path) matches a component,
///    returns it.
/// 2. If `active_file` is `None` or not a `.svelte` file and `components` contains
///    `src/App.svelte`, returns `src/App.svelte`.
/// 3. When the library uses the `*Root` pattern (`components.iter().any(|c| c.name.ends_with("Root"))`):
///    ranks visual priority `*Root` names (`0`) > other `*Root` (`1`) > standalone non-compound (`2`)
///    > compound sub-part (`3`).
/// 4. Otherwise ranks standalone non-compound (`0`) > `*Root` (`1`) > compound sub-part (`2`).
/// 5. Tie-breaks lexicographically by `file`, and returns `None` only when `components` is empty.
#[must_use]
pub(crate) fn pick_default_component(
    components: &[ComponentInfo],
    active_file: Option<&str>,
) -> Option<String> {
    if components.is_empty() {
        return None;
    }
    if let Some(active) = active_file {
        let normalized = active.replace('\\', "/");
        if let Some(found) = components
            .iter()
            .find(|c| c.file.replace('\\', "/") == normalized)
        {
            return Some(found.file.clone());
        }
    }
    if !active_file.is_some_and(|f| is_svelte_path(Path::new(f)))
        && let Some(app_entry) = components
            .iter()
            .find(|c| c.file.replace('\\', "/") == "src/App.svelte")
    {
        return Some(app_entry.file.clone());
    }
    let uses_root_pattern = components.iter().any(|c| c.name.ends_with("Root"));
    components
        .iter()
        .min_by_key(|c| {
            (
                component_default_score(&c.name, uses_root_pattern),
                c.file.as_str(),
            )
        })
        .map(|c| c.file.clone())
}

/// Scores a component name for default selection based on whether the library uses `*Root`.
fn component_default_score(name: &str, uses_root_pattern: bool) -> u8 {
    let is_subpart = COMPOUND_SUBPART_SUFFIXES
        .iter()
        .any(|suffix| name.ends_with(suffix));
    if uses_root_pattern {
        if PRIORITY_ROOT_NAMES.contains(&name) {
            0
        } else if name.ends_with("Root") {
            1
        } else if is_subpart {
            3
        } else {
            2
        }
    } else if is_subpart {
        2
    } else if name.ends_with("Root") {
        1
    } else {
        0
    }
}

/// Finds a showcase `Page` route matching `component_file`'s parent folder slug.
///
/// For example, `src/lib/components/accordion/AccordionContent.svelte` extracts slug
/// `"accordion"` and matches a page whose normalized route ends with `"/accordion"`
/// (case-insensitive, e.g. `"/components/accordion"` or `"/accordion"`).
#[must_use]
pub(crate) fn find_matching_showcase_route(
    pages: &[PageInfo],
    component_file: &str,
) -> Option<String> {
    let normalized = component_file.replace('\\', "/");
    let slug = Path::new(&normalized)
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())?;
    let suffix = format!("/{}", slug.to_ascii_lowercase());
    pages.iter().find_map(|page| {
        let route = normalize_route(&page.route);
        let trimmed = route.trim_end_matches('/').to_ascii_lowercase();
        trimmed.ends_with(&suffix).then_some(route)
    })
}

/// Returns `true` if `dir/package.json` lists `@sveltejs/kit`, or both `vite` and `svelte`.
fn is_svelte_project_dir(dir: &Path) -> bool {
    let Ok(text) = winc_backend::fs::read_to_string(dir.join("package.json")) else {
        return false;
    };
    let Ok(pkg) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    let has = |name: &str| {
        ["dependencies", "devDependencies"]
            .iter()
            .any(|key| pkg.get(key).and_then(|deps| deps.get(name)).is_some())
    };
    has("@sveltejs/kit") || (has("vite") && has("svelte"))
}

/// Returns the nested Svelte project under `open_root` that owns `active`, when Design must
/// switch to it from `project_root`.
fn design_follow_target(open_root: &Path, project_root: &Path, active: &Path) -> Option<PathBuf> {
    if !is_svelte_path(active) || active.starts_with(project_root) {
        return None;
    }
    let rel = active.strip_prefix(open_root).ok()?;
    if rel
        .components()
        .any(|c| DESIGN_SKIP_DIRS.iter().any(|skip| c.as_os_str() == *skip))
        || is_svelte_project_dir(open_root)
    {
        return None;
    }
    active
        .ancestors()
        .skip(1)
        .take_while(|dir| dir.starts_with(open_root))
        .find(|dir| is_svelte_project_dir(dir))
        .map(Path::to_path_buf)
}

/// Returns `true` if `path` has a `.svelte` extension (case-insensitive).
fn is_svelte_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svelte"))
}

/// Builds a macOS [`crate::macos::MenuItem`] for the Design target selector menu.
#[cfg(target_os = "macos")]
fn design_menu_item<'a>(
    title: &'a str,
    tooltip: Option<&'a str>,
    enabled: bool,
    checked: bool,
    tag: isize,
) -> crate::macos::MenuItem<'a> {
    crate::macos::MenuItem {
        title,
        subtitle: None,
        tooltip,
        icon: None,
        key: "",
        modifiers: 0,
        enabled,
        checked,
        alternate: false,
        tag,
        submenu: Vec::new(),
    }
}

/// Normalizes a route string to start with `/` and avoid empty paths.
fn normalize_route(route: &str) -> String {
    let trimmed = route.trim();
    if trimmed.is_empty() {
        "/".to_owned()
    } else if trimmed.starts_with('/') {
        trimmed.to_owned()
    } else {
        format!("/{trimmed}")
    }
}

/// Replaces the path, query, and fragment of `base_url` with normalized `route`,
/// preserving the `scheme://host[:port]` origin when present.
fn replace_url_path(base_url: &str, route: &str) -> String {
    let norm_route = normalize_route(route);
    if let Some(scheme_end) = base_url.find("://") {
        let after_scheme = &base_url[scheme_end + 3..];
        let origin_len = after_scheme
            .find(['/', '?', '#'])
            .map_or(base_url.len(), |idx| scheme_end + 3 + idx);
        let origin = &base_url[..origin_len];
        return format!("{origin}{norm_route}");
    }
    let trimmed = base_url.trim_end_matches('/');
    format!("{trimmed}{norm_route}")
}

/// Returns `true` if `path` has an extension eligible for `draft.sync`.
#[must_use]
pub(crate) fn is_design_draft_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| DESIGN_DRAFT_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Converts an absolute buffer `path` to a forward-slash project-relative path.
fn relative_design_path(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    Some(rel.to_string_lossy().replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use meru_design::ProjectKind;

    #[test]
    fn breakpoint_dimensions_and_labels() {
        assert_eq!(Breakpoint::Fit.width(), None);
        assert_eq!(Breakpoint::Desktop.width(), Some(1280.0));
        assert_eq!(Breakpoint::Tablet.width(), Some(768.0));
        assert_eq!(Breakpoint::Mobile.width(), Some(390.0));
        assert_eq!(Breakpoint::Desktop.frame_label(), Some("Desktop · 1280px"));
        assert_eq!(Breakpoint::Fit.frame_label(), None);
    }

    #[test]
    fn viewport_rect_clamps_and_centers_framed_breakpoints() {
        let canvas = Rect::new(200.0, 80.0, 1000.0, 700.0);
        let fit = compute_viewport_rect(canvas, Breakpoint::Fit);
        assert_eq!(fit, Rect::new(208.0, 88.0, 984.0, 684.0));

        // 1280px preset is clamped to available canvas width minus side padding.
        let desktop = compute_viewport_rect(canvas, Breakpoint::Desktop);
        assert_eq!(desktop.w, 976.0);
        assert_eq!(desktop.x, 212.0);
        assert!(desktop.y > canvas.y);

        // 390px preset is centered horizontally inside the 1000px canvas.
        let mobile = compute_viewport_rect(canvas, Breakpoint::Mobile);
        assert_eq!(mobile.w, 390.0);
        assert_eq!(mobile.x, 200.0 + (1000.0 - 390.0) / 2.0);
    }

    #[test]
    fn design_layout_reserves_toolbar_and_selection_bar() {
        let area = Rect::new(100.0, 40.0, 800.0, 600.0);
        let no_sel = DesignLayout::compute_surface(area, Breakpoint::Fit, false);
        assert_eq!(no_sel.toolbar, Rect::new(100.0, 40.0, 800.0, 36.0));
        assert_eq!(no_sel.selection_bar, Rect::default());
        assert_eq!(no_sel.canvas.h, 564.0);

        let with_sel = DesignLayout::compute_surface(area, Breakpoint::Fit, true);
        assert_eq!(with_sel.selection_bar.h, 28.0);
        assert_eq!(with_sel.canvas.h, 536.0);
        assert_eq!(with_sel.selection_bar.y, with_sel.canvas.bottom());
    }

    #[test]
    fn tool_and_sub_mode_wire_mapping() {
        assert_eq!(DesignTool::Select.to_protocol(), Tool::Select);
        assert_eq!(DesignTool::Preview.to_protocol(), Tool::Preview);
        assert_eq!(DesignSubMode::Page.to_dev_mode(), DevStartMode::Page);
        assert_eq!(
            DesignSubMode::Component.to_dev_mode(),
            DevStartMode::Component
        );
    }

    #[test]
    fn draft_extension_filter_and_route_normalization() {
        assert!(is_design_draft_path(Path::new("src/routes/+page.svelte")));
        assert!(is_design_draft_path(Path::new("src/styles/app.SCSS")));
        assert!(is_design_draft_path(Path::new("src/lib/util.ts")));
        assert!(!is_design_draft_path(Path::new("Cargo.toml")));
        assert!(!is_design_draft_path(Path::new("README.md")));
        assert_eq!(normalize_route(""), "/");
        assert_eq!(normalize_route("about"), "/about");
        assert_eq!(normalize_route("/blog"), "/blog");
    }

    #[test]
    fn handles_daemon_and_bridge_events_cleanly() {
        let mut app = App::for_test(Editor::default(), Config::default());
        app.set_app_mode(AppMode::Design);
        assert_eq!(app.design.mode, AppMode::Design);

        app.design.pending_project_open = Some(1);
        let project = ProjectInfo {
            kind: ProjectKind::Sveltekit,
            root: "/tmp/demo".to_owned(),
            pages: vec![
                PageInfo {
                    route: "/".to_owned(),
                    file: Some("src/routes/+page.svelte".to_owned()),
                    dynamic: false,
                },
                PageInfo {
                    route: "/about".to_owned(),
                    file: Some("src/routes/about/+page.svelte".to_owned()),
                    dynamic: false,
                },
            ],
            components: vec![ComponentInfo {
                name: "Button".to_owned(),
                file: "src/lib/Button.svelte".to_owned(),
                category: None,
            }],
        };
        app.handle_design_event(DesignUserEvent::Daemon(DesignEvent::Response {
            id: 1,
            result: serde_json::to_value(&project).unwrap(),
        }));
        assert_eq!(app.design.active_route, "/");
        assert_eq!(
            app.design.active_component.as_deref(),
            Some("src/lib/Button.svelte")
        );

        // Route cycling advances through discovered pages.
        app.cycle_design_target();
        assert_eq!(app.design.active_route, "/about");
        app.cycle_design_target();
        assert_eq!(app.design.active_route, "/");

        // Bridge select updates `selected_ref`.
        let select_json = r#"{"t":"select","ref":{"file":"src/routes/+page.svelte","line":5,"col":3,"tag":"h1","text":"Hi"}}"#;
        app.handle_design_event(DesignUserEvent::Bridge(select_json.to_owned()));
        let sel = app.design.selected_ref.as_ref().expect("selected_ref");
        assert_eq!(sel.tag, "h1");
        assert_eq!(sel.line, 5);

        // Bridge double-click switches back to Code mode.
        let dbl_json = r#"{"t":"dblclick","ref":{"file":"src/routes/+page.svelte","line":5,"col":3,"tag":"h1","text":"Hi"}}"#;
        app.handle_design_event(DesignUserEvent::Bridge(dbl_json.to_owned()));
        assert_eq!(app.design.mode, AppMode::Code);
    }

    #[test]
    fn replace_url_path_preserves_origin_and_replaces_path() {
        assert_eq!(
            replace_url_path("http://localhost:5173", "/about"),
            "http://localhost:5173/about"
        );
        assert_eq!(
            replace_url_path("http://localhost:5173/", "about"),
            "http://localhost:5173/about"
        );
        assert_eq!(
            replace_url_path("http://127.0.0.1:4173/blog/post?draft=1#top", "/"),
            "http://127.0.0.1:4173/"
        );
        assert_eq!(
            replace_url_path("https://[::1]:5173/__surface/harness?file=a", "/pricing"),
            "https://[::1]:5173/pricing"
        );
    }

    #[test]
    fn navigate_and_route_updates_preserve_origin_and_handle_string_errors() {
        let mut app = App::for_test(Editor::default(), Config::default());
        app.set_app_mode(AppMode::Design);
        app.design.status = DesignStatus::Live {
            url: "http://localhost:5173/".to_owned(),
            port: 5173,
        };

        app.navigate_design_route("/about".to_owned());
        assert_eq!(app.design.active_route, "/about");
        assert_eq!(
            app.design.status,
            DesignStatus::Live {
                url: "http://localhost:5173/about".to_owned(),
                port: 5173,
            }
        );

        let route_json = r#"{"t":"route","route":"/pricing"}"#;
        app.handle_design_event(DesignUserEvent::Bridge(route_json.to_owned()));
        assert_eq!(app.design.active_route, "/pricing");
        assert_eq!(
            app.design.status,
            DesignStatus::Live {
                url: "http://localhost:5173/pricing".to_owned(),
                port: 5173,
            }
        );

        app.navigate_design_route("/".to_owned());
        assert_eq!(
            app.design.status,
            DesignStatus::Live {
                url: "http://localhost:5173/".to_owned(),
                port: 5173,
            }
        );

        app.design.pending_dev_start = Some(42);
        app.handle_design_event(DesignUserEvent::Daemon(DesignEvent::Error {
            id: 42,
            code: "not-found".to_owned(),
            message: "Component missing".to_owned(),
        }));
        assert_eq!(
            app.design.status,
            DesignStatus::Error("Component missing".to_owned())
        );
    }

    #[test]
    fn pick_default_component_prefers_active_tab_standalone_root_and_fallback() {
        assert_eq!(pick_default_component(&[], None), None);

        let mixed = vec![
            ComponentInfo {
                name: "AccordionContent".to_owned(),
                file: "src/lib/ui/accordion/AccordionContent.svelte".to_owned(),
                category: Some("ui/accordion".to_owned()),
            },
            ComponentInfo {
                name: "AccordionRoot".to_owned(),
                file: "src/lib/ui/accordion/AccordionRoot.svelte".to_owned(),
                category: Some("ui/accordion".to_owned()),
            },
            ComponentInfo {
                name: "Badge".to_owned(),
                file: "src/lib/ui/Badge.svelte".to_owned(),
                category: Some("ui".to_owned()),
            },
        ];

        // Active tab match wins even when it is a compound sub-part.
        assert_eq!(
            pick_default_component(
                &mixed,
                Some("src/lib/ui/accordion/AccordionContent.svelte")
            ),
            Some("src/lib/ui/accordion/AccordionContent.svelte".to_owned())
        );

        // When `*Root` pattern is present, `*Root` beats standalone and compound sub-parts.
        assert_eq!(
            pick_default_component(&mixed, Some("src/routes/+page.svelte")),
            Some("src/lib/ui/accordion/AccordionRoot.svelte".to_owned())
        );

        // When no `*Root` exists, standalone beats compound sub-parts.
        let no_roots = vec![mixed[0].clone(), mixed[2].clone()];
        assert_eq!(
            pick_default_component(&no_roots, Some("src/routes/+page.svelte")),
            Some("src/lib/ui/Badge.svelte".to_owned())
        );

        // Without standalone components, `*Root` beats compound sub-parts.
        let root_and_part = &mixed[..2];
        assert_eq!(
            pick_default_component(root_and_part, None),
            Some("src/lib/ui/accordion/AccordionRoot.svelte".to_owned())
        );

        // All-compound fallback picks lexicographically by `file`.
        let only_compounds = vec![
            ComponentInfo {
                name: "DialogTrigger".to_owned(),
                file: "src/lib/z/DialogTrigger.svelte".to_owned(),
                category: None,
            },
            ComponentInfo {
                name: "AccordionContent".to_owned(),
                file: "src/lib/a/AccordionContent.svelte".to_owned(),
                category: None,
            },
        ];
        assert_eq!(
            pick_default_component(&only_compounds, None),
            Some("src/lib/a/AccordionContent.svelte".to_owned())
        );
    }

    #[test]
    fn pick_default_component_prefers_visual_root_in_rta_ui_libraries() {
        let rta_ui = vec![
            ComponentInfo {
                name: "AccordionContent".to_owned(),
                file: "src/lib/components/accordion/AccordionContent.svelte".to_owned(),
                category: Some("components/accordion".to_owned()),
            },
            ComponentInfo {
                name: "AccordionRoot".to_owned(),
                file: "src/lib/components/accordion/AccordionRoot.svelte".to_owned(),
                category: Some("components/accordion".to_owned()),
            },
            ComponentInfo {
                name: "AvatarImage".to_owned(),
                file: "src/lib/components/avatar/AvatarImage.svelte".to_owned(),
                category: Some("components/avatar".to_owned()),
            },
            ComponentInfo {
                name: "ButtonRoot".to_owned(),
                file: "src/lib/components/button/ButtonRoot.svelte".to_owned(),
                category: Some("components/button".to_owned()),
            },
            ComponentInfo {
                name: "SwitchRoot".to_owned(),
                file: "src/lib/components/switch/SwitchRoot.svelte".to_owned(),
                category: Some("components/switch".to_owned()),
            },
        ];
        assert_eq!(
            pick_default_component(&rta_ui, None),
            Some("src/lib/components/button/ButtonRoot.svelte".to_owned())
        );
    }

    #[test]
    fn find_matching_showcase_route_matches_parent_slug_case_insensitively() {
        let pages = vec![
            PageInfo {
                route: "/".to_owned(),
                file: Some("src/routes/+page.svelte".to_owned()),
                dynamic: false,
            },
            PageInfo {
                route: "/components/accordion".to_owned(),
                file: Some("src/routes/components/accordion/+page.svelte".to_owned()),
                dynamic: false,
            },
            PageInfo {
                route: "/my-accordion".to_owned(),
                file: Some("src/routes/my-accordion/+page.svelte".to_owned()),
                dynamic: false,
            },
        ];

        assert_eq!(
            find_matching_showcase_route(
                &pages,
                "src/lib/components/accordion/AccordionContent.svelte"
            ),
            Some("/components/accordion".to_owned())
        );
        assert_eq!(
            find_matching_showcase_route(&pages, "src/lib/components/dialog/DialogRoot.svelte"),
            None
        );
        assert_eq!(find_matching_showcase_route(&pages, "Button.svelte"), None);
    }

    #[test]
    fn harness_error_banner_and_open_suggested_route_transition() {
        let mut app = App::for_test(Editor::default(), Config::default());
        app.set_app_mode(AppMode::Design);
        app.design.sub_mode = DesignSubMode::Component;
        app.design.active_component =
            Some("src/lib/components/accordion/AccordionContent.svelte".to_owned());
        app.design.status = DesignStatus::Live {
            url: "http://127.0.0.1:5173/__surface/harness".to_owned(),
            port: 5173,
        };
        app.design.harness_live = true;
        app.design.project = Some(ProjectInfo {
            kind: ProjectKind::Sveltekit,
            root: "/tmp/demo".to_owned(),
            pages: vec![
                PageInfo {
                    route: "/".to_owned(),
                    file: Some("src/routes/+page.svelte".to_owned()),
                    dynamic: false,
                },
                PageInfo {
                    route: "/components/accordion".to_owned(),
                    file: Some("src/routes/components/accordion/+page.svelte".to_owned()),
                    dynamic: false,
                },
            ],
            components: vec![ComponentInfo {
                name: "AccordionContent".to_owned(),
                file: "src/lib/components/accordion/AccordionContent.svelte".to_owned(),
                category: None,
            }],
        });

        let err_json = r#"{
            "t": "harness-error",
            "file": "src/lib/components/accordion/AccordionContent.svelte",
            "phase": "mount",
            "error": {
                "message": "Context \"accordion\" not found",
                "missingContext": "accordion",
                "suggestedParent": "AccordionRoot"
            }
        }"#;
        app.handle_design_event(DesignUserEvent::Bridge(err_json.to_owned()));
        let banner = app
            .design
            .harness_error
            .as_ref()
            .expect("harness_error banner");
        assert_eq!(banner.missing_context.as_deref(), Some("accordion"));
        assert_eq!(banner.suggested_parent.as_deref(), Some("AccordionRoot"));
        assert_eq!(
            banner.suggested_route.as_deref(),
            Some("/components/accordion")
        );
        assert_eq!(app.design.wrapped_by, None);
        assert_eq!(app.design.selected_ref, None);

        // `harness-ok` clears the error banner and records `wrapped_by`.
        let ok_json = r#"{
            "t": "harness-ok",
            "file": "src/lib/components/accordion/AccordionItem.svelte",
            "wrappedBy": "AccordionRoot"
        }"#;
        app.handle_design_event(DesignUserEvent::Bridge(ok_json.to_owned()));
        assert_eq!(app.design.harness_error, None);
        assert_eq!(app.design.wrapped_by.as_deref(), Some("AccordionRoot"));

        // Instant component switch while `harness_live` updates `active_component` without restarting.
        app.select_design_component("src/lib/components/button/ButtonRoot.svelte".to_owned());
        assert_eq!(
            app.design.active_component.as_deref(),
            Some("src/lib/components/button/ButtonRoot.svelte")
        );
        assert_eq!(app.design.wrapped_by, None);
        assert!(matches!(app.design.status, DesignStatus::Live { .. }));

        // Re-trigger `harness-error` and click `OpenSuggestedRoute` to transition to Page mode.
        app.handle_design_event(DesignUserEvent::Bridge(err_json.to_owned()));
        assert!(app.design.harness_error.is_some());
        app.press_design_hit(DesignHit::OpenSuggestedRoute);
        assert_eq!(app.design.sub_mode, DesignSubMode::Page);
        assert_eq!(app.design.active_route, "/components/accordion");
        assert_eq!(app.design.harness_error, None);
        assert_eq!(app.design.wrapped_by, None);
        assert_eq!(app.design.selected_ref, None);
    }

    #[test]
    fn select_design_file_syncs_pages_components_and_ignores_non_svelte() {
        let mut app = App::for_test(Editor::default(), Config::default());
        let project = ProjectInfo {
            kind: ProjectKind::Sveltekit,
            root: "/tmp/demo".to_owned(),
            pages: vec![
                PageInfo {
                    route: "/".to_owned(),
                    file: Some("src/routes/+page.svelte".to_owned()),
                    dynamic: false,
                },
                PageInfo {
                    route: "/about".to_owned(),
                    file: Some("src/routes/about/+page.svelte".to_owned()),
                    dynamic: false,
                },
            ],
            components: vec![ComponentInfo {
                name: "Button".to_owned(),
                file: "src/lib/Button.svelte".to_owned(),
                category: None,
            }],
        };
        app.design.project = Some(project.clone());
        app.design.project_root = Some(PathBuf::from("/tmp/demo"));

        // Ignored outside Design mode.
        assert!(!app.select_design_file(Path::new("/tmp/demo/src/lib/Button.svelte")));

        app.set_app_mode(AppMode::Design);
        app.design.project = Some(project);
        app.design.project_root = Some(PathBuf::from("/tmp/demo"));
        app.design.status = DesignStatus::Live {
            url: "http://127.0.0.1:5173/".to_owned(),
            port: 5173,
        };

        // Non-svelte and outside-root paths are ignored.
        assert!(!app.select_design_file(Path::new("/tmp/demo/src/lib/util.ts")));
        assert!(!app.select_design_file(Path::new("/tmp/other/Button.svelte")));

        // Page route match navigates without leaving Design/Page mode.
        assert!(app.select_design_file(Path::new("/tmp/demo/src/routes/about/+page.svelte")));
        assert_eq!(app.design.mode, AppMode::Design);
        assert_eq!(app.design.sub_mode, DesignSubMode::Page);
        assert_eq!(app.design.active_route, "/about");

        // Component match switches to Component sub-mode while staying in Design mode.
        assert!(app.select_design_file(Path::new("/tmp/demo/src/lib/Button.svelte")));
        assert_eq!(app.design.mode, AppMode::Design);
        assert_eq!(app.design.sub_mode, DesignSubMode::Component);
        assert_eq!(
            app.design.active_component.as_deref(),
            Some("src/lib/Button.svelte")
        );

        // Clicking a page route while in Component mode switches back to Page sub-mode.
        assert!(app.select_design_file(Path::new("/tmp/demo/src/routes/+page.svelte")));
        assert_eq!(app.design.mode, AppMode::Design);
        assert_eq!(app.design.sub_mode, DesignSubMode::Page);
        assert_eq!(app.design.active_route, "/");
    }

    #[test]
    fn utf16_changes_to_core_handles_unsorted_overlap_and_emoji() {
        use meru_design::ByteChange;
        use ropey::Rope;
        use winc_core::{EditKind, Selection, Transaction};

        // Multi-byte emoji "🚀" is 1 char in Rope, 2 UTF-16 code units in JS/Svelte AST.
        let src = "<script>\n</script>\n<h1>🚀 Hi</h1>\n";
        let rope = Rope::from_str(src);
        let h1_hi_utf16 = src.encode_utf16().count() - "</h1>\n".encode_utf16().count() - 2;
        let script_insert_utf16 = "<script>\n".encode_utf16().count();

        // Unsorted: template edit comes BEFORE `<script>` import edit in slice order.
        let changes = vec![
            ByteChange {
                start: h1_hi_utf16,
                end: h1_hi_utf16 + 2,
                text: "Meru".to_owned(),
            },
            ByteChange {
                start: script_insert_utf16,
                end: script_insert_utf16,
                text: "  import X from './X.svelte';\n".to_owned(),
            },
        ];

        let core = edits::utf16_changes_to_core(&rope, &changes).expect("valid utf16 changes");
        assert_eq!(core.len(), 2);
        // Reverse order: template edit first, script edit second.
        assert!(core[0].start > core[1].start);

        let mut test_rope = rope.clone();
        let tx = Transaction::new(core, Selection::point(0), Selection::point(0), EditKind::Other);
        tx.apply(&mut test_rope);
        assert_eq!(
            test_rope.to_string(),
            "<script>\n  import X from './X.svelte';\n</script>\n<h1>🚀 Meru</h1>\n"
        );

        // Overlapping edits are rejected cleanly.
        let overlapping = vec![
            ByteChange {
                start: 10,
                end: 15,
                text: "a".to_owned(),
            },
            ByteChange {
                start: 12,
                end: 18,
                text: "b".to_owned(),
            },
        ];
        assert!(edits::utf16_changes_to_core(&rope, &overlapping).is_none());

        // Mid-surrogate offset inside 🚀 is rejected cleanly.
        let rocket_utf16 = src[..src.find('🚀').unwrap()].encode_utf16().count() + 1;
        let bad_surrogate = vec![ByteChange {
            start: rocket_utf16,
            end: rocket_utf16,
            text: "x".to_owned(),
        }];
        assert!(edits::utf16_changes_to_core(&rope, &bad_surrogate).is_none());
    }

    #[test]
    fn parse_union_options_parses_literals_and_rejects_non_unions() {
        assert_eq!(
            inspector::parse_union_options("'primary' | 'secondary' | 'ghost'"),
            Some(vec![
                "primary".to_owned(),
                "secondary".to_owned(),
                "ghost".to_owned(),
            ])
        );
        assert_eq!(
            inspector::parse_union_options("\"sm\" | \"lg\" | undefined"),
            Some(vec!["sm".to_owned(), "lg".to_owned()])
        );
        assert_eq!(inspector::parse_union_options("string"), None);
        assert_eq!(inspector::parse_union_options("'primary' | string"), None);
        assert_eq!(inspector::parse_union_options("boolean"), None);
        assert_eq!(inspector::parse_union_options(""), None);
    }

    #[test]
    fn flatten_layers_preserves_depth_order_and_selection() {
        use meru_design::LayerNode;

        let make_ref = |tag: &str, line: u32| ElementRef {
            file: "src/routes/+page.svelte".to_owned(),
            line,
            col: 1,
            tag: tag.to_owned(),
            text: String::new(),
            component: None,
            fsi: None,
            fsu: None,
            i: None,
            sel: None,
            fs: None,
        };

        let tree = vec![LayerNode {
            r#ref: make_ref("main", 1),
            name: "main".to_owned(),
            depth: 0,
            selected: Some(false),
            floating: None,
            locked: None,
            hidden: None,
            i: None,
            children: Some(vec![
                LayerNode {
                    r#ref: make_ref("h1", 2),
                    name: "h1".to_owned(),
                    depth: 1,
                    selected: Some(true),
                    floating: None,
                    locked: None,
                    hidden: None,
                    i: None,
                    children: None,
                },
                LayerNode {
                    r#ref: make_ref("button", 3),
                    name: "Button".to_owned(),
                    depth: 1,
                    selected: None,
                    floating: None,
                    locked: None,
                    hidden: None,
                    i: None,
                    children: Some(vec![LayerNode {
                        r#ref: make_ref("span", 4),
                        name: "span".to_owned(),
                        depth: 2,
                        selected: None,
                        floating: None,
                        locked: None,
                        hidden: None,
                        i: None,
                        children: None,
                    }]),
                },
            ]),
        }];

        let flat = inspector::flatten_layers(&tree);
        assert_eq!(flat.len(), 4);
        assert_eq!(
            flat.iter()
                .map(|l| (l.label.as_str(), l.depth, l.selected, l.has_children))
                .collect::<Vec<_>>(),
            vec![
                ("main", 0, false, true),
                ("h1", 1, true, false),
                ("Button", 1, false, true),
                ("span", 2, false, false),
            ]
        );
    }

    #[test]
    fn remove_edit_response_clears_selection_and_inspection_without_reinspect() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file_path = dir.path().join("src/routes/+page.svelte");
        std::fs::create_dir_all(file_path.parent().unwrap()).unwrap();
        let original = "<div>\n  <p>Hello</p>\n</div>\n";
        std::fs::write(&file_path, original).unwrap();

        let mut app = App::for_test(Editor::default(), Config::default());
        app.set_app_mode(AppMode::Design);
        app.design.project_root = Some(dir.path().to_path_buf());
        app.design.selected_ref = Some(ElementRef {
            file: "src/routes/+page.svelte".to_owned(),
            line: 2,
            col: 3,
            tag: "p".to_owned(),
            text: "Hello".to_owned(),
            component: None,
            fsi: None,
            fsu: None,
            i: None,
            sel: None,
            fs: None,
        });
        app.design.inspection = Some(InspectResult {
            kind: "element".to_owned(),
            name: "p".to_owned(),
            line: 2,
            col: 3,
            classes: None,
            classes_dynamic: false,
            classes_locked: false,
            attrs: Vec::new(),
            text: Some("Hello".to_owned()),
            text_locked: false,
            can_have_children: true,
            child: None,
            prev: None,
            next: None,
            parent: None,
            extra: serde_json::Map::new(),
        });

        let start = original.find("  <p>").unwrap();
        let end = original.find("</p>\n").unwrap() + "</p>\n".len();
        app.design.pending_edits.insert(
            77,
            PendingEdit {
                rel_file: "src/routes/+page.svelte".to_owned(),
                line: 2,
                col: 3,
                should_reinspect: false,
                is_remove: true,
            },
        );

        let edit_result = meru_design::EditResult {
            code: "<div>\n</div>\n".to_owned(),
            changed: true,
            changes: vec![meru_design::ByteChange {
                start,
                end,
                text: String::new(),
            }],
            label: "Removed <p>".to_owned(),
        };
        app.handle_design_event(DesignUserEvent::Daemon(DesignEvent::Response {
            id: 77,
            result: serde_json::to_value(&edit_result).unwrap(),
        }));

        assert_eq!(app.design.mode, AppMode::Design);
        assert_eq!(app.design.selected_ref, None);
        assert_eq!(app.design.inspection, None);
        assert!(app.design.pending_inspect.is_none());
        assert_eq!(app.design.last_edit_label.as_deref(), Some("Removed <p>"));
        assert_eq!(app.design.last_edit_error, None);

        // Buffer received a single undoable Transaction without leaving Design mode.
        let doc = app
            .editor
            .documents
            .iter()
            .find(|d| d.text().rope().is_some())
            .expect("opened doc");
        assert_eq!(doc.text().rope().unwrap().to_string(), "<div>\n</div>\n");
        let doc_id = doc.id;
        app.editor
            .document_mut(doc_id)
            .unwrap()
            .execute(Command::Undo, 10, 4);
        assert_eq!(
            app.editor
                .document(doc_id)
                .unwrap()
                .text()
                .rope()
                .unwrap()
                .to_string(),
            original
        );
    }

    #[test]
    fn place_design_layout_enforces_min_viewport_width() {
        let mut app = App::for_test(Editor::default(), Config::default());
        app.set_app_mode(AppMode::Design);
        app.design.show_layers = true;
        app.design.show_inspector = true;

        // Wide window: both Layers and Inspector visible, center >= MIN_VIEWPORT_W.
        app.layout.editor = Rect::new(0.0, 40.0, 1200.0, 700.0);
        app.place_design_layout();
        assert_eq!(app.design.layout.layers_rail.w, DEFAULT_LAYERS_W);
        assert_eq!(app.design.layout.inspector.w, DEFAULT_INSPECTOR_W);
        assert!(app.design.layout.canvas.w >= MIN_VIEWPORT_W);

        // Medium window (600px >= 570px): both shrink proportionally without vanishing (BF-002).
        app.layout.editor = Rect::new(0.0, 40.0, 600.0, 700.0);
        app.place_design_layout();
        assert!(app.design.layout.layers_rail.w >= MIN_LAYERS_W);
        assert!(app.design.layout.inspector.w >= MIN_INSPECTOR_W);
        assert!(app.design.layout.canvas.w >= MIN_VIEWPORT_W);

        // Medium-narrow window (< 570px): Layers auto-hides first, Inspector remains.
        app.layout.editor = Rect::new(0.0, 40.0, 550.0, 700.0);
        app.place_design_layout();
        assert_eq!(app.design.layout.layers_rail.w, 0.0);
        assert_eq!(app.design.layout.inspector.w, DEFAULT_INSPECTOR_W);
        assert!(app.design.layout.canvas.w >= MIN_VIEWPORT_W);

        // Narrower window: Inspector clamps while keeping canvas >= MIN_VIEWPORT_W.
        app.layout.editor = Rect::new(0.0, 40.0, 460.0, 700.0);
        app.place_design_layout();
        assert_eq!(app.design.layout.layers_rail.w, 0.0);
        assert_eq!(app.design.layout.inspector.w, 460.0 - MIN_VIEWPORT_W);
        assert_eq!(app.design.layout.canvas.w, MIN_VIEWPORT_W);

        // Very narrow window: Inspector also hides so viewport still gets full width.
        app.layout.editor = Rect::new(0.0, 40.0, 320.0, 700.0);
        app.place_design_layout();
        assert_eq!(app.design.layout.layers_rail.w, 0.0);
        assert_eq!(app.design.layout.inspector.w, 0.0);
        assert_eq!(app.design.layout.canvas.w, 320.0);
    }

    #[test]
    fn set_focus_clears_ime_preedit_between_design_fields() {
        let mut app = App::for_test(Editor::default(), Config::default());
        app.set_focus(Focus::DesignField(DesignFieldId::StyleWidth));
        app.ime.field_preedit = "あ".to_owned();
        app.ime.preedit_cursor = Some(3);

        app.set_focus(Focus::DesignField(DesignFieldId::StyleHeight));
        assert!(app.ime.field_preedit.is_empty());
        assert_eq!(app.ime.preedit_cursor, None);
    }

    #[test]
    fn computed_styles_props_oklch_and_navigation_update_state_cleanly() {
        let mut app = App::for_test(Editor::default(), Config::default());
        app.set_app_mode(AppMode::Design);

        // Computed bridge message updates computed_styles and unfocused style fields.
        let computed_json = r#"{"t":"computed","ref":null,"styles":{"width":"120px","color":"rgb(0, 0, 0)"}}"#;
        app.handle_design_event(DesignUserEvent::Bridge(computed_json.to_owned()));
        assert_eq!(
            app.design.computed_styles.get("width").map(String::as_str),
            Some("120px")
        );
        assert_eq!(app.design.fields.style_width.text(), "120px");

        // Focused style field must not be overwritten by incoming computed updates.
        app.set_focus(Focus::DesignField(DesignFieldId::StyleWidth));
        app.design.fields.style_width.set_text("240px");
        let computed_json_2 = r#"{"t":"computed","ref":null,"styles":{"width":"180px"}}"#;
        app.handle_design_event(DesignUserEvent::Bridge(computed_json_2.to_owned()));
        assert_eq!(app.design.fields.style_width.text(), "240px");

        // OKLCH apply populates StyleColor with formatted OKLCH string.
        app.press_design_hit(DesignHit::ApplyOklchColor);
        assert!(app.design.fields.style_color.text().starts_with("oklch("));
        assert_eq!(app.focus, Focus::Editor);

        // inspect.props response populates component_props and prop_fields.
        app.design.pending_props = Some((9, "src/lib/Button.svelte".to_owned()));
        let props_json = serde_json::json!([
            { "name": "disabled", "default": "false", "required": false, "type": "boolean" },
            { "name": "variant", "default": "'primary'", "required": false, "type": "'primary' | 'ghost'" },
            { "name": "children", "required": false, "type": "Snippet" }
        ]);
        app.handle_design_event(DesignUserEvent::Daemon(DesignEvent::Response {
            id: 9,
            result: props_json,
        }));
        assert_eq!(app.design.component_props.len(), 3);
        assert_eq!(app.design.fields.prop_fields.len(), 3);
        assert_eq!(app.design.fields.prop_fields[1].text(), "primary");

        app.press_design_hit(DesignHit::PropToggle(0));
        assert_eq!(
            app.design.prop_values.get("disabled"),
            Some(&serde_json::Value::Bool(true))
        );

        app.press_design_hit(DesignHit::PropOption(1, 1));
        assert_eq!(
            app.design.prop_values.get("variant"),
            Some(&serde_json::Value::String("ghost".to_owned()))
        );

        app.design.fields.prop_fields[2].set_text("Save");
        app.commit_design_field(DesignFieldId::Prop(2));
        assert_eq!(
            app.design.prop_values.get("children"),
            Some(&serde_json::json!({ "$snippet": "Save" }))
        );

        // AST neighbor navigation updates selected_ref coordinates.
        app.design.selected_ref = Some(ElementRef {
            file: "src/routes/+page.svelte".to_owned(),
            line: 5,
            col: 3,
            tag: "span".to_owned(),
            text: String::new(),
            component: None,
            fsi: None,
            fsu: None,
            i: None,
            sel: None,
            fs: Some("src/routes/+page.svelte:5:3".to_owned()),
        });
        app.design.inspection = Some(InspectResult {
            kind: "element".to_owned(),
            name: "span".to_owned(),
            line: 5,
            col: 3,
            classes: None,
            classes_dynamic: false,
            classes_locked: false,
            attrs: Vec::new(),
            text: None,
            text_locked: false,
            can_have_children: true,
            child: None,
            prev: None,
            next: None,
            parent: Some(serde_json::json!({ "line": 4, "col": 1 })),
            extra: serde_json::Map::new(),
        });
        app.press_design_hit(DesignHit::NavParent);
        let sel = app.design.selected_ref.as_ref().unwrap();
        assert_eq!((sel.line, sel.col), (4, 1));
        assert_eq!(sel.fs.as_deref(), Some("src/routes/+page.svelte:4:1"));
    }

    #[test]
    fn design_scroll_routing_clamping_and_tab_reset() {
        use crate::app::scroll::ScrollTarget;

        let mut app = App::for_test(Editor::default(), Config::default());
        app.set_app_mode(AppMode::Design);
        app.design.show_layers = true;
        app.design.show_inspector = true;
        app.layout.editor = Rect::new(0.0, 40.0, 1200.0, 700.0);
        app.place_design_layout();

        let layers_rect = app.design.layout.layers_rail;
        let canvas_rect = app.design.layout.canvas;
        let insp_rect = app.design.layout.inspector;
        assert!(layers_rect.w > 0.0 && insp_rect.w > 0.0 && canvas_rect.w > 0.0);

        assert_eq!(
            app.scroll_target_at(layers_rect.x + 10.0, layers_rect.y + 10.0),
            ScrollTarget::DesignLayers
        );
        assert_eq!(
            app.scroll_target_at(insp_rect.x + 10.0, insp_rect.y + 10.0),
            ScrollTarget::DesignInspector
        );
        assert_eq!(
            app.scroll_target_at(canvas_rect.x + 10.0, canvas_rect.y + 10.0),
            ScrollTarget::Nothing
        );

        app.design.layers_max_scroll = 120.0;
        app.design.inspector_max_scroll = 240.0;

        // Scroll down (negative dy) increases scroll, clamped to max_scroll.
        app.scroll_target_by(
            ScrollTarget::DesignLayers,
            (layers_rect.x + 10.0, layers_rect.y + 10.0),
            false,
            (0.0, -50.0),
        );
        assert_eq!(app.design.layers_scroll, 50.0);

        app.scroll_target_by(
            ScrollTarget::DesignLayers,
            (layers_rect.x + 10.0, layers_rect.y + 10.0),
            false,
            (0.0, -500.0),
        );
        assert_eq!(app.design.layers_scroll, 120.0);

        // Scroll up (positive dy) clamps at 0.0.
        app.scroll_target_by(
            ScrollTarget::DesignLayers,
            (layers_rect.x + 10.0, layers_rect.y + 10.0),
            false,
            (0.0, 500.0),
        );
        assert_eq!(app.design.layers_scroll, 0.0);

        app.scroll_target_by(
            ScrollTarget::DesignInspector,
            (insp_rect.x + 10.0, insp_rect.y + 10.0),
            false,
            (0.0, -90.0),
        );
        assert_eq!(app.design.inspector_scroll, 90.0);

        // Switching inspector tab resets inspector_scroll.
        app.press_design_hit(DesignHit::InspectorTab(InspectorTab::Props));
        assert_eq!(app.design.inspector_tab, InspectorTab::Props);
        assert_eq!(app.design.inspector_scroll, 0.0);

        // Toggling panels updates visibility and layout rects.
        app.press_design_hit(DesignHit::ToggleLayers);
        app.place_design_layout();
        assert!(!app.design.show_layers);
        assert_eq!(app.design.layout.layers_rail.w, 0.0);

        app.press_design_hit(DesignHit::ToggleInspector);
        app.place_design_layout();
        assert!(!app.design.show_inspector);
        assert_eq!(app.design.layout.inspector.w, 0.0);
    }

    #[test]
    fn back_to_back_pending_edits_both_apply_cleanly() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file_path = dir.path().join("src/routes/+page.svelte");
        std::fs::create_dir_all(file_path.parent().unwrap()).unwrap();
        let original = "<div>\n  <p>Alpha</p>\n  <p>Bravo</p>\n</div>\n";
        std::fs::write(&file_path, original).unwrap();

        let mut app = App::for_test(Editor::default(), Config::default());
        app.set_app_mode(AppMode::Design);
        app.design.project_root = Some(dir.path().to_path_buf());

        let first_start = original.find("Alpha").unwrap();
        let first_end = first_start + "Alpha".len();
        let second_start = original.find("Bravo").unwrap();
        let second_end = second_start + "Bravo".len();

        // Queue two in-flight edits before either response returns.
        app.design.pending_edits.insert(
            101,
            PendingEdit {
                rel_file: "src/routes/+page.svelte".to_owned(),
                line: 2,
                col: 3,
                should_reinspect: false,
                is_remove: false,
            },
        );
        app.design.pending_edits.insert(
            102,
            PendingEdit {
                rel_file: "src/routes/+page.svelte".to_owned(),
                line: 3,
                col: 3,
                should_reinspect: false,
                is_remove: false,
            },
        );
        assert_eq!(app.design.pending_edits.len(), 2);

        let edit_1 = meru_design::EditResult {
            code: "<div>\n  <p>Aaaaa</p>\n  <p>Bravo</p>\n</div>\n".to_owned(),
            changed: true,
            changes: vec![meru_design::ByteChange {
                start: first_start,
                end: first_end,
                text: "Aaaaa".to_owned(),
            }],
            label: "Updated first text".to_owned(),
        };
        app.handle_design_event(DesignUserEvent::Daemon(DesignEvent::Response {
            id: 101,
            result: serde_json::to_value(&edit_1).unwrap(),
        }));
        assert_eq!(app.design.pending_edits.len(), 1);
        assert_eq!(
            app.design.last_edit_label.as_deref(),
            Some("Updated first text")
        );
        assert_eq!(app.design.last_edit_error, None);

        let edit_2 = meru_design::EditResult {
            code: "<div>\n  <p>Aaaaa</p>\n  <p>Bbbbb</p>\n</div>\n".to_owned(),
            changed: true,
            changes: vec![meru_design::ByteChange {
                start: second_start,
                end: second_end,
                text: "Bbbbb".to_owned(),
            }],
            label: "Updated second text".to_owned(),
        };
        app.handle_design_event(DesignUserEvent::Daemon(DesignEvent::Response {
            id: 102,
            result: serde_json::to_value(&edit_2).unwrap(),
        }));
        assert!(app.design.pending_edits.is_empty());
        assert_eq!(
            app.design.last_edit_label.as_deref(),
            Some("Updated second text")
        );
        assert_eq!(app.design.last_edit_error, None);

        let doc = app
            .editor
            .documents
            .iter()
            .find(|d| d.text().rope().is_some())
            .expect("opened doc");
        assert_eq!(
            doc.text().rope().unwrap().to_string(),
            "<div>\n  <p>Aaaaa</p>\n  <p>Bbbbb</p>\n</div>\n"
        );
    }

    #[test]
    fn switching_to_page_clears_prop_values_and_navigation_clears_stale_state() {
        let mut app = App::for_test(Editor::default(), Config::default());
        app.set_app_mode(AppMode::Design);
        app.design.sub_mode = DesignSubMode::Component;
        app.design.active_component = Some("src/lib/Button.svelte".to_owned());
        app.design.pending_props = Some((9, "src/lib/Button.svelte".to_owned()));
        let props_json = serde_json::json!([
            { "name": "disabled", "default": "false", "required": false, "type": "boolean" }
        ]);
        app.handle_design_event(DesignUserEvent::Daemon(DesignEvent::Response {
            id: 9,
            result: props_json,
        }));
        app.press_design_hit(DesignHit::PropToggle(0));
        assert_eq!(
            app.design.prop_values.get("disabled"),
            Some(&serde_json::Value::Bool(true))
        );
        assert_eq!(
            app.design.props_component.as_deref(),
            Some("src/lib/Button.svelte")
        );

        // Component -> Page clears stale prop_values and props_component.
        app.set_design_sub_mode(DesignSubMode::Page);
        assert!(app.design.prop_values.is_empty());
        assert_eq!(app.design.props_component, None);
        assert!(app.design.component_props.is_empty());

        // BF-005 & BF-006: navigation clears computed_styles & inspector_scroll,
        // and inspect.at updates selected_ref.tag when coordinates match.
        app.design
            .computed_styles
            .insert("width".to_owned(), "120px".to_owned());
        app.design.fields.style_width.set_text("120px");
        app.design.inspector_scroll = 80.0;
        app.design.selected_ref = Some(ElementRef {
            file: "src/routes/+page.svelte".to_owned(),
            line: 5,
            col: 3,
            tag: "span".to_owned(),
            text: String::new(),
            component: None,
            fsi: None,
            fsu: None,
            i: None,
            sel: None,
            fs: Some("src/routes/+page.svelte:5:3".to_owned()),
        });
        app.design.inspection = Some(InspectResult {
            kind: "element".to_owned(),
            name: "span".to_owned(),
            line: 5,
            col: 3,
            classes: None,
            classes_dynamic: false,
            classes_locked: false,
            attrs: Vec::new(),
            text: None,
            text_locked: false,
            can_have_children: true,
            child: None,
            prev: None,
            next: None,
            parent: Some(serde_json::json!({ "line": 4, "col": 1 })),
            extra: serde_json::Map::new(),
        });

        app.navigate_design_inspection(NavDir::Parent);
        assert!(app.design.computed_styles.is_empty());
        assert_eq!(app.design.fields.style_width.text(), "");
        assert_eq!(app.design.inspector_scroll, 0.0);
        assert_eq!(app.design.selected_ref.as_ref().unwrap().tag, "element");

        app.design.pending_inspect = Some((12, "src/routes/+page.svelte".to_owned(), 4, 1));
        let parent_inspect = serde_json::json!({
            "kind": "element",
            "name": "section",
            "line": 4,
            "col": 1,
            "classes": null,
            "classesDynamic": false,
            "classesLocked": false,
            "attrs": [],
            "text": null,
            "textLocked": false,
            "canHaveChildren": true
        });
        app.handle_design_event(DesignUserEvent::Daemon(DesignEvent::Response {
            id: 12,
            result: parent_inspect,
        }));
        assert_eq!(app.design.selected_ref.as_ref().unwrap().tag, "section");

        // BridgeMessage::Select on same element preserves inspector_scroll; new element resets it.
        app.design.inspector_scroll = 45.0;
        let same_select = r#"{"t":"select","ref":{"file":"src/routes/+page.svelte","line":4,"col":1,"tag":"section","text":""}}"#;
        app.handle_design_event(DesignUserEvent::Bridge(same_select.to_owned()));
        assert_eq!(app.design.inspector_scroll, 45.0);

        let other_select = r#"{"t":"select","ref":{"file":"src/routes/+page.svelte","line":9,"col":2,"tag":"div","text":""}}"#;
        app.handle_design_event(DesignUserEvent::Bridge(other_select.to_owned()));
        assert_eq!(app.design.inspector_scroll, 0.0);

        // select_design_layer resets inspector_scroll.
        app.design.layers = vec![FlatLayer {
            r#ref: ElementRef {
                file: "src/routes/+page.svelte".to_owned(),
                line: 2,
                col: 1,
                tag: "main".to_owned(),
                text: String::new(),
                component: None,
                fsi: None,
                fsu: None,
                i: None,
                sel: None,
                fs: None,
            },
            label: "main".to_owned(),
            depth: 0,
            selected: false,
            has_children: false,
        }];
        app.design.inspector_scroll = 60.0;
        app.select_design_layer(0);
        assert_eq!(app.design.inspector_scroll, 0.0);
    }

    #[test]
    fn painted_design_mode_top_bar_and_live_dom_props_journey() {
        use crate::app::snapshot::OffscreenRenderer;

        let dir = tempfile::tempdir().expect("tempdir");
        let comp_path = dir.path().join("src/lib/ButtonRoot.svelte");
        std::fs::create_dir_all(comp_path.parent().unwrap()).unwrap();
        std::fs::write(
            &comp_path,
            "<script lang=\"ts\">\nlet { variant, size, shape, pad, gap, iconOnly = false, disabled = false, ref = $bindable(null), onclick, children } = $props();\n</script>\n<button bind:this={ref}>{@render children?.()}</button>\n",
        )
        .unwrap();

        let mut app = App::for_test(Editor::default(), Config::default());
        let mut renderer = cpui_render::Renderer::offscreen(
            1280.0,
            820.0,
            2.0,
            app.palette.frame_bg,
        )
        .unwrap()
        .with_threads(1);
        renderer.set_font_system(app.frame.fonts.clone());
        app.frame.renderer = Some(OffscreenRenderer::unpooled(renderer));
        app.measure_fonts();
        app.open_path(dir.path());
        app.open_path(&comp_path);
        assert_eq!(app.editor.tab_count(), 1);

        // Helper closure to paint a frame cleanly.
        let paint_frame = |app: &mut App| {
            app.relayout();
            let mut r = app.frame.renderer.take().unwrap();
            app.declare_base(&mut r);
            r.draw(|frame| crate::view::draw(app, frame));
            app.frame.renderer = Some(r);
        };

        // Switch to Design mode + Component sub-mode with expanded sidebar.
        app.set_app_mode(AppMode::Design);
        app.design.sub_mode = DesignSubMode::Component;
        app.design.active_component = Some("src/lib/ButtonRoot.svelte".to_owned());
        app.design.status = DesignStatus::Live {
            url: "http://127.0.0.1:5173/__surface/harness".to_owned(),
            port: 5173,
        };
        app.design.harness_live = true;
        app.panels.sidebar.visible = true;
        app.panels.sidebar.motion = None;
        paint_frame(&mut app);

        // Dead Code tabs are hidden and Design toolbar sits in top_bar.
        assert_eq!(app.layout.tabs.w, 0.0);
        assert!(app.hits.tabs.is_empty());
        assert_eq!(app.tabs.new_tab, Rect::default());
        assert!(app.design.layout.toolbar.w > 0.0);
        assert_eq!(app.design.layout.toolbar.y, app.layout.top_bar.y);
        assert_eq!(app.design.layout.toolbar.h, app.layout.top_bar.h);
        assert_eq!(app.layout.editor.y, app.layout.top_bar.bottom());

        // Every top-bar DesignHit target is hit-testable via target_at AND covered by caption_controls.
        let top_bottom = app.layout.top_bar.bottom();
        let controls = app.caption_controls();
        let top_design_hits: Vec<(Rect, DesignHit)> = app
            .hits
            .design
            .iter()
            .filter(|(r, _)| r.y < top_bottom)
            .copied()
            .collect();
        assert!(
            top_design_hits
                .iter()
                .any(|(_, h)| matches!(h, DesignHit::SubMode(DesignSubMode::Component))),
            "expected Design toolbar SubMode button in top_bar"
        );
        assert!(
            top_design_hits
                .iter()
                .any(|(_, h)| matches!(h, DesignHit::ToggleLayers)),
            "expected Design toolbar ToggleLayers button in top_bar"
        );
        for (rect, hit) in &top_design_hits {
            let cx = rect.x + rect.w * 0.5;
            let cy = rect.y + rect.h * 0.5;
            assert_eq!(app.hover_at(cx, cy), Hover::Design(*hit));
            assert!(!app.over_title_bar(cx, cy));
            assert!(
                controls.iter().any(|c| c.contains(cx, cy)),
                "caption_controls must cover top-bar DesignHit {hit:?}"
            );
        }

        // Collapse sidebar: toolbar must clear traffic lights + sidebar_button.
        app.panels.sidebar.visible = false;
        app.panels.sidebar.motion = None;
        paint_frame(&mut app);
        assert_eq!(app.layout.tabs.w, 0.0);
        assert!(app.hits.tabs.is_empty());
        assert!(
            app.design.layout.toolbar.x >= app.layout.sidebar_button.right(),
            "toolbar ({}) must clear sidebar_button ({})",
            app.design.layout.toolbar.x,
            app.layout.sidebar_button.right()
        );
        assert!(app.design.layout.toolbar.x >= app.left_end());
        let collapsed_controls = app.caption_controls();
        for (rect, hit) in app.hits.design.iter().filter(|(r, _)| r.y < top_bottom) {
            let cx = rect.x + rect.w * 0.5;
            let cy = rect.y + rect.h * 0.5;
            assert_eq!(app.hover_at(cx, cy), Hover::Design(*hit));
            assert!(!app.over_title_bar(cx, cy));
            assert!(
                collapsed_controls.iter().any(|c| c.contains(cx, cy)),
                "collapsed caption_controls must cover top-bar DesignHit {hit:?}"
            );
        }

        // Feed realistic ButtonRoot Layers + Select + inspect.at + DomState + inspect.props.
        let layers_json = serde_json::json!({
            "t": "layers",
            "layers": [{
                "ref": {
                    "file": "src/lib/ButtonRoot.svelte",
                    "line": 4,
                    "col": 1,
                    "tag": "Root",
                    "text": "ButtonRoot"
                },
                "name": "Root",
                "depth": 0,
                "selected": true
            }]
        });
        app.handle_design_event(DesignUserEvent::Bridge(layers_json.to_string()));

        let select_json = serde_json::json!({
            "t": "select",
            "ref": {
                "file": "src/lib/ButtonRoot.svelte",
                "line": 4,
                "col": 1,
                "tag": "Root",
                "text": "ButtonRoot"
            }
        });
        app.handle_design_event(DesignUserEvent::Bridge(select_json.to_string()));

        if let Some((req_id, ..)) = app.design.pending_inspect {
            let inspect_json = serde_json::json!({
                "kind": "component",
                "name": "Root",
                "line": 4,
                "col": 1,
                "classes": null,
                "classesDynamic": true,
                "classesLocked": true,
                "attrs": [],
                "text": null,
                "textLocked": true,
                "canHaveChildren": true
            });
            app.handle_design_event(DesignUserEvent::Daemon(DesignEvent::Response {
                id: req_id,
                result: inspect_json,
            }));
        }

        let dom_state_json = serde_json::json!({
            "t": "dom-state",
            "ref": {
                "file": "src/lib/ButtonRoot.svelte",
                "line": 4,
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
            "box": { "width": 88.0, "height": 36.0 },
            "styles": {
                "width": "88px",
                "height": "36px"
            },
            "matchedRules": [
                {
                    "selector": ".btn[data-variant=\"primary\"]",
                    "declarations": "background-color: var(--accent); color: white;"
                }
            ],
            "cssOptions": {
                "variant": ["primary", "outline"],
                "size": ["h-sm", "h-lg"]
            }
        });
        app.handle_design_event(DesignUserEvent::Bridge(dom_state_json.to_string()));

        app.design.pending_props = Some((77, "src/lib/ButtonRoot.svelte".to_owned()));
        let props_json = serde_json::json!([
            { "name": "variant", "required": true },
            { "name": "size", "required": true },
            { "name": "shape", "required": false },
            { "name": "pad", "required": false },
            { "name": "gap", "required": false },
            { "name": "iconOnly", "default": "false", "required": false, "type": "boolean" },
            { "name": "disabled", "default": "false", "required": false, "type": "boolean" },
            { "name": "ref", "default": "$bindable(null)", "required": false },
            { "name": "onclick", "required": false, "type": "(e: MouseEvent) => void" },
            { "name": "children", "required": false, "type": "Snippet" }
        ]);
        app.handle_design_event(DesignUserEvent::Daemon(DesignEvent::Response {
            id: 77,
            result: props_json,
        }));

        // Paint Props tab frame and assert live-DOM hydration.
        app.design.inspector_tab = InspectorTab::Props;
        paint_frame(&mut app);

        let prop_idx = |name: &str| {
            app.design
                .component_props
                .iter()
                .position(|p| p.name == name)
                .expect(name)
        };
        let variant_idx = prop_idx("variant");
        let size_idx = prop_idx("size");
        let shape_idx = prop_idx("shape");
        let pad_idx = prop_idx("pad");
        let gap_idx = prop_idx("gap");
        let icon_only_idx = prop_idx("iconOnly");
        let disabled_idx = prop_idx("disabled");
        let ref_idx = prop_idx("ref");
        let onclick_idx = prop_idx("onclick");
        let children_idx = prop_idx("children");

        // `ref` and `onclick` are filtered out of Props (no hits emitted for them).
        assert!(
            !app.hits
                .design
                .iter()
                .any(|(_, h)| *h == DesignHit::Field(DesignFieldId::Prop(ref_idx))
                    || *h == DesignHit::PropToggle(ref_idx)
                    || matches!(h, DesignHit::PropOption(idx, _) if *idx == ref_idx)),
            "ref prop must be filtered out of Props tab"
        );
        assert!(
            !app.hits
                .design
                .iter()
                .any(|(_, h)| *h == DesignHit::Field(DesignFieldId::Prop(onclick_idx))
                    || *h == DesignHit::PropToggle(onclick_idx)
                    || matches!(h, DesignHit::PropOption(idx, _) if *idx == onclick_idx)),
            "onclick prop must be filtered out of Props tab"
        );

        // `variant` and `size` render clickable PropOption pills with "primary" and "h-lg" active.
        assert!(
            app.hits
                .design
                .iter()
                .any(|(_, h)| *h == DesignHit::PropOption(variant_idx, 0))
                && app
                    .hits
                    .design
                    .iter()
                    .any(|(_, h)| *h == DesignHit::PropOption(variant_idx, 1)),
            "variant must render clickable PropOption pills"
        );
        assert!(
            app.hits
                .design
                .iter()
                .any(|(_, h)| *h == DesignHit::PropOption(size_idx, 0))
                && app
                    .hits
                    .design
                    .iter()
                    .any(|(_, h)| *h == DesignHit::PropOption(size_idx, 1)),
            "size must render clickable PropOption pills"
        );
        assert_eq!(
            live_prop_value(
                &app.design.component_props[variant_idx],
                &app.design.prop_values,
                &app.design.dom_state,
            )
            .as_deref(),
            Some("primary")
        );
        assert_eq!(
            live_prop_value(
                &app.design.component_props[size_idx],
                &app.design.prop_values,
                &app.design.dom_state,
            )
            .as_deref(),
            Some("h-lg")
        );

        // `iconOnly` and `disabled` render PropToggle switches.
        assert!(
            app.hits
                .design
                .iter()
                .any(|(_, h)| *h == DesignHit::PropToggle(icon_only_idx)),
            "iconOnly must render a PropToggle switch"
        );
        assert!(
            app.hits
                .design
                .iter()
                .any(|(_, h)| *h == DesignHit::PropToggle(disabled_idx)),
            "disabled must render a PropToggle switch"
        );

        // `shape`, `pad`, `gap`, and `children` fields display live DOM values (no blank values!).
        assert_eq!(app.design.fields.prop_fields[shape_idx].text(), "modern");
        assert_eq!(app.design.fields.prop_fields[pad_idx].text(), "px-md");
        assert_eq!(app.design.fields.prop_fields[gap_idx].text(), "gap-sm");
        assert_eq!(
            app.design.fields.prop_fields[children_idx].text(),
            "ButtonRoot"
        );

        // Clicking a stylesheet-discovered PropOption pill updates prop_values immediately.
        app.press_design_hit(DesignHit::PropOption(variant_idx, 1));
        assert_eq!(
            app.design.prop_values.get("variant"),
            Some(&serde_json::Value::String("outline".to_owned()))
        );

        // Paint Design tab frame cleanly with live DOM tag, classes, attrs, and matched CSS rules.
        app.design.inspector_tab = InspectorTab::Design;
        paint_frame(&mut app);
        assert_eq!(app.design.fields.style_width.text(), "88px");
        assert_eq!(app.design.fields.style_height.text(), "36px");
        assert!(app.design.inspector_max_scroll >= 0.0);
    }

    #[test]
    fn dom_state_replaces_css_options_and_target_switch_clears_them() {
        let mut app = App::for_test(Editor::default(), Config::default());
        app.set_app_mode(AppMode::Design);
        app.design.status = DesignStatus::Live {
            url: "http://127.0.0.1:5173/".to_owned(),
            port: 5173,
        };

        let first_dom = serde_json::json!({
            "t": "dom-state",
            "ref": { "file": "src/routes/+page.svelte", "line": 1, "col": 1, "tag": "div", "text": "" },
            "liveTag": "div",
            "liveText": "",
            "liveClasses": [],
            "liveAttrs": {},
            "styles": {},
            "matchedRules": [],
            "cssOptions": {
                "orientation": ["horizontal", "vertical"],
                "variant": ["primary"]
            }
        });
        app.handle_design_event(DesignUserEvent::Bridge(first_dom.to_string()));
        assert!(app.design.dom_state.css_options.contains_key("orientation"));
        assert!(app.design.dom_state.css_options.contains_key("variant"));

        // Second DomState replaces css_options rather than merging stale keys forever.
        let second_dom = serde_json::json!({
            "t": "dom-state",
            "ref": { "file": "src/routes/+page.svelte", "line": 2, "col": 1, "tag": "button", "text": "Go" },
            "liveTag": "button",
            "liveText": "Go",
            "liveClasses": [],
            "liveAttrs": {},
            "styles": {},
            "matchedRules": [],
            "cssOptions": {
                "variant": ["primary", "outline"]
            }
        });
        app.handle_design_event(DesignUserEvent::Bridge(second_dom.to_string()));
        assert!(!app.design.dom_state.css_options.contains_key("orientation"));
        assert_eq!(
            app.design.dom_state.css_options.get("variant"),
            Some(&vec!["primary".to_owned(), "outline".to_owned()])
        );

        app.navigate_design_route("/about".to_owned());
        assert!(app.design.dom_state.css_options.is_empty());

        app.handle_design_event(DesignUserEvent::Bridge(second_dom.to_string()));
        assert!(!app.design.dom_state.css_options.is_empty());
        app.design.sub_mode = DesignSubMode::Component;
        app.design.harness_live = true;
        app.select_design_component("src/lib/Button.svelte".to_owned());
        assert!(app.design.dom_state.css_options.is_empty());
    }

    #[test]
    fn painted_design_sidebars_collapse_resize_snap_reset_and_persist() {
        use crate::app::snapshot::OffscreenRenderer;
        use winit::event::MouseButton;
        use winit::window::CursorIcon;

        let mut app = App::for_test(Editor::default(), Config::default());
        let mut renderer = cpui_render::Renderer::offscreen(
            1200.0,
            800.0,
            2.0,
            app.palette.frame_bg,
        )
        .unwrap()
        .with_threads(1);
        renderer.set_font_system(app.frame.fonts.clone());
        app.frame.renderer = Some(OffscreenRenderer::unpooled(renderer));
        app.measure_fonts();
        app.panels.sidebar.visible = false;
        app.panels.sidebar.motion = None;
        app.set_app_mode(AppMode::Design);
        app.design.status = DesignStatus::Live {
            url: "http://127.0.0.1:5173/".to_owned(),
            port: 5173,
        };

        let paint_frame = |app: &mut App| {
            app.relayout();
            let mut r = app.frame.renderer.take().unwrap();
            app.declare_base(&mut r);
            r.draw(|frame| crate::view::draw(app, frame));
            app.frame.renderer = Some(r);
        };

        // 1. Initial 1200x800 paint: defaults, non-overlapping header collapse buttons, splitters, and viewport.
        paint_frame(&mut app);
        let dl = app.design.layout;
        assert_eq!(dl.layers_rail.w, DEFAULT_LAYERS_W);
        assert_eq!(dl.inspector.w, DEFAULT_INSPECTOR_W);
        assert_eq!(dl.layers_splitter.y, dl.layers_rail.y + 28.0);
        assert_eq!(dl.inspector_splitter.y, dl.inspector.y + 32.0);
        assert!(dl.viewport.x >= dl.layers_splitter.right());
        assert!(dl.viewport.right() <= dl.inspector_splitter.x);

        let body_y = dl.layers_rail.y;
        let (layers_collapse_r, _) = app
            .hits
            .design
            .iter()
            .find(|(r, h)| *h == DesignHit::ToggleLayers && r.y >= body_y)
            .copied()
            .expect("Layers header collapse button hit rect");
        let (insp_collapse_r, _) = app
            .hits
            .design
            .iter()
            .find(|(r, h)| *h == DesignHit::ToggleInspector && r.y >= body_y)
            .copied()
            .expect("Inspector header collapse button hit rect");

        assert_eq!(
            app.hover_at(
                layers_collapse_r.x + layers_collapse_r.w * 0.5,
                layers_collapse_r.y + layers_collapse_r.h * 0.5
            ),
            Hover::Design(DesignHit::ToggleLayers)
        );
        assert_eq!(
            app.hover_at(
                insp_collapse_r.x + insp_collapse_r.w * 0.5,
                insp_collapse_r.y + insp_collapse_r.h * 0.5
            ),
            Hover::Design(DesignHit::ToggleInspector)
        );

        let ls_x = dl.layers_splitter.x + dl.layers_splitter.w * 0.5;
        let ls_y = dl.layers_splitter.y + dl.layers_splitter.h * 0.5;
        assert_eq!(
            app.hover_at(ls_x, ls_y),
            Hover::DesignSplitter(DesignSide::Layers)
        );
        app.on_mouse_move(ls_x, ls_y);
        assert_eq!(app.pointer.hover, Hover::DesignSplitter(DesignSide::Layers));
        assert_eq!(app.pointer.cursor_icon, CursorIcon::ColResize);

        let is_x = dl.inspector_splitter.x + dl.inspector_splitter.w * 0.5;
        let is_y = dl.inspector_splitter.y + dl.inspector_splitter.h * 0.5;
        assert_eq!(
            app.hover_at(is_x, is_y),
            Hover::DesignSplitter(DesignSide::Inspector)
        );

        // 2. Drag Layers splitter +80px right -> layers_rail.w == 300.0 and viewport clears splitter.
        app.on_mouse_move(ls_x, ls_y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_move(ls_x + 80.0, ls_y);
        app.on_mouse_up(MouseButton::Left);
        paint_frame(&mut app);
        assert_eq!(app.design.layout.layers_rail.w, 300.0);
        assert_eq!(app.state.design_layers_width, Some(300.0));
        assert!(app.design.layout.viewport.x >= app.design.layout.layers_splitter.right());

        // 3. Drag Inspector splitter -60px left -> inspector.w == 336.0.
        let is_x = app.design.layout.inspector_splitter.x
            + app.design.layout.inspector_splitter.w * 0.5;
        let is_y = app.design.layout.inspector_splitter.y
            + app.design.layout.inspector_splitter.h * 0.5;
        app.on_mouse_move(is_x, is_y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_move(is_x - 60.0, is_y);
        app.on_mouse_up(MouseButton::Left);
        paint_frame(&mut app);
        assert_eq!(app.design.layout.inspector.w, 336.0);
        assert_eq!(app.state.design_inspector_width, Some(336.0));

        // 4. Drag Inspector splitter way left (-900px) -> Layers NEVER vanishes and viewport stays wide.
        let is_x = app.design.layout.inspector_splitter.x
            + app.design.layout.inspector_splitter.w * 0.5;
        app.on_mouse_move(is_x, is_y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_move(is_x - 900.0, is_y);
        app.on_mouse_up(MouseButton::Left);
        paint_frame(&mut app);
        assert!(app.design.layout.layers_rail.w >= MIN_LAYERS_W);
        assert!(app.design.layout.viewport.w >= MIN_VIEWPORT_W - 10.0);

        // BF-005: short canvas must still keep horizontal pad >= 5px clear of 4px splitter zones.
        let short_vp = compute_viewport_rect(Rect::new(150.0, 40.0, 240.0, 12.0), Breakpoint::Fit);
        assert!(short_vp.x >= 155.0);
        assert!(short_vp.right() <= 385.0);

        // 5. Drag Layers splitter far left (< MIN_LAYERS_W / 2.0) -> snaps to collapsed, then drag back right re-expands!
        let ls_x = app.design.layout.layers_splitter.x + app.design.layout.layers_splitter.w * 0.5;
        let ls_y = app.design.layout.layers_splitter.y + app.design.layout.layers_splitter.h * 0.5;
        app.on_mouse_move(ls_x, ls_y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_move(ls_x - 260.0, ls_y);
        assert!(!app.design.show_layers);
        assert_eq!(app.design.layout.layers_rail.w, 0.0);
        // Dragging back right within the same gesture re-expands Layers cleanly.
        app.on_mouse_move(ls_x - 100.0, ls_y);
        app.on_mouse_up(MouseButton::Left);
        paint_frame(&mut app);
        assert!(app.design.show_layers);
        assert!(app.design.layout.layers_rail.w >= MIN_LAYERS_W);

        // 6. Double-click Inspector splitter -> resets inspector.w == DEFAULT_INSPECTOR_W (276.0).
        let is_x = app.design.layout.inspector_splitter.x
            + app.design.layout.inspector_splitter.w * 0.5;
        let is_y = app.design.layout.inspector_splitter.y
            + app.design.layout.inspector_splitter.h * 0.5;
        app.on_mouse_move(is_x, is_y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        paint_frame(&mut app);
        assert_eq!(app.design.layout.inspector.w, DEFAULT_INSPECTOR_W);
        assert_eq!(app.state.design_inspector_width, Some(DEFAULT_INSPECTOR_W));

        // 7. Click header collapse buttons to collapse both rails -> full canvas width & round-trip via restore_panel_width.
        let body_y = app.design.layout.layers_rail.y;
        let (lc, _) = app
            .hits
            .design
            .iter()
            .find(|(r, h)| *h == DesignHit::ToggleLayers && r.y >= body_y)
            .copied()
            .unwrap();
        let (ic, _) = app
            .hits
            .design
            .iter()
            .find(|(r, h)| *h == DesignHit::ToggleInspector && r.y >= body_y)
            .copied()
            .unwrap();

        app.on_mouse_move(lc.x + lc.w * 0.5, lc.y + lc.h * 0.5);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        app.on_mouse_move(ic.x + ic.w * 0.5, ic.y + ic.h * 0.5);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        paint_frame(&mut app);
        assert!(!app.design.show_layers);
        assert!(!app.design.show_inspector);
        assert_eq!(app.design.layout.layers_rail.w, 0.0);
        assert_eq!(app.design.layout.inspector.w, 0.0);
        assert_eq!(app.design.layout.canvas.w, app.layout.editor.w);

        // Verify persisted State round-trips into a fresh App via restore_panel_width().
        let saved_json = app.state.to_json();
        let parsed_state = winc_config::State::parse(&saved_json);
        let mut restored = App::for_test(Editor::default(), Config::default());
        restored.state = parsed_state;
        restored.restore_panel_width();
        assert_eq!(restored.design.layers_width, app.design.layers_width.round());
        assert_eq!(restored.design.inspector_width, DEFAULT_INSPECTOR_W);
        assert!(!restored.design.show_layers);
        assert!(!restored.design.show_inspector);
    }

    #[test]
    fn collapsed_splitter_hides_below_combined_budget_and_ignores_subthreshold_drag() {
        use crate::app::snapshot::OffscreenRenderer;
        use winit::event::MouseButton;

        // BF-006: at body.w = 500.0 (< MIN_LAYERS_W + MIN_VIEWPORT_W + MIN_INSPECTOR_W = 570.0)
        // with Inspector open and Layers collapsed, layers_splitter must not be exposed.
        let narrow = DesignLayout::compute_panels_below(
            Rect::new(0.0, 0.0, 500.0, 600.0),
            Rect::new(0.0, 0.0, 500.0, 36.0),
            Breakpoint::Fit,
            false,
            false,
            true,
            DEFAULT_LAYERS_W,
            DEFAULT_INSPECTOR_W,
        );
        assert!(narrow.inspector.w >= MIN_INSPECTOR_W);
        assert_eq!(narrow.layers_splitter.w, 0.0);

        // BF-007: dragging a collapsed splitter by +20.0px (< MIN_LAYERS_W * 0.5 = 75.0px)
        // at body.w = 1000.0 keeps show_layers == false as a clean no-op until crossing >= 75.0px.
        let mut app = App::for_test(Editor::default(), Config::default());
        let mut renderer = cpui_render::Renderer::offscreen(
            1000.0,
            700.0,
            2.0,
            app.palette.frame_bg,
        )
        .unwrap()
        .with_threads(1);
        renderer.set_font_system(app.frame.fonts.clone());
        app.frame.renderer = Some(OffscreenRenderer::unpooled(renderer));
        app.measure_fonts();
        app.panels.sidebar.visible = false;
        app.panels.sidebar.motion = None;
        app.set_app_mode(AppMode::Design);
        app.design.status = DesignStatus::Live {
            url: "http://127.0.0.1:5173/".to_owned(),
            port: 5173,
        };
        app.design.show_layers = false;
        app.relayout();
        let mut r = app.frame.renderer.take().unwrap();
        app.declare_base(&mut r);
        r.draw(|frame| crate::view::draw(&mut app, frame));
        app.frame.renderer = Some(r);

        assert!(!app.design.show_layers);
        assert_eq!(app.design.layout.layers_rail.w, 0.0);
        assert_eq!(app.design.layout.layers_splitter.w, 7.0);

        let ls_x = app.design.layout.layers_splitter.x
            + app.design.layout.layers_splitter.w * 0.5;
        let ls_y = app.design.layout.layers_splitter.y
            + app.design.layout.layers_splitter.h * 0.5;
        app.on_mouse_move(ls_x, ls_y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_move(ls_x + 20.0, ls_y);
        assert!(!app.design.show_layers);
        assert_eq!(app.design.layout.layers_rail.w, 0.0);
        app.frame.dirty = false;
        app.drag_design_splitter(DesignSide::Layers, ls_x, 0.0, ls_x + 20.0);
        assert!(!app.frame.dirty);

        app.on_mouse_move(ls_x + 80.0, ls_y);
        assert!(app.design.show_layers);
        assert!(app.design.layers_width >= MIN_LAYERS_W);
        assert!(app.frame.dirty);
        app.on_mouse_up(MouseButton::Left);
    }

    #[test]
    fn nested_svelte_project_root_guards_paths_draft_sync_and_default_component() {
        let mut app = App::for_test(Editor::default(), Config::default());
        app.design.project_root = Some(PathBuf::from("/tmp/app"));
        app.design.pending_project_open = Some(7);

        // BF-002: While `project.open` is in flight, `design_root_for_sync` returns `None`.
        assert_eq!(app.design_root_for_sync(), None);

        let project = ProjectInfo {
            kind: ProjectKind::ViteSvelte,
            root: "/tmp/app/ui".to_owned(),
            pages: vec![PageInfo {
                route: "/".to_owned(),
                file: Some("src/App.svelte".to_owned()),
                dynamic: false,
            }],
            components: vec![
                ComponentInfo {
                    name: "App".to_owned(),
                    file: "src/App.svelte".to_owned(),
                    category: None,
                },
                ComponentInfo {
                    name: "Button".to_owned(),
                    file: "src/lib/components/Button.svelte".to_owned(),
                    category: Some("components".to_owned()),
                },
                ComponentInfo {
                    name: "Status".to_owned(),
                    file: "src/lib/components/Status.svelte".to_owned(),
                    category: Some("components".to_owned()),
                },
            ],
        };
        app.design.pending_project_open = None;
        app.design.project = Some(project.clone());

        // BF-002: Once resolved, `design_root_for_sync` uses nested `project.root` (`/tmp/app/ui`).
        assert_eq!(app.design_root_for_sync(), Some(PathBuf::from("/tmp/app/ui")));

        // BF-001: `design_relative_path` scopes strictly to `project.root` when `project` is `Some`.
        assert_eq!(
            app.design_relative_path(Path::new("/tmp/app/other/Foo.svelte"), None),
            None
        );
        assert_eq!(
            app.design_relative_path(Path::new("/tmp/app/ui/src/App.svelte"), None),
            Some("src/App.svelte".to_owned())
        );

        // BF-005: `pick_default_component` selects `src/App.svelte` when active tab is None or `.ts`.
        assert_eq!(
            pick_default_component(&project.components, None),
            Some("src/App.svelte".to_owned())
        );
        assert_eq!(
            pick_default_component(&project.components, Some("src/main.ts")),
            Some("src/App.svelte".to_owned())
        );
        assert_eq!(
            pick_default_component(&project.components, Some("src/lib/components/Status.svelte")),
            Some("src/lib/components/Status.svelte".to_owned())
        );

        // SvelteKit `+page.svelte` active tab skips the `src/App.svelte` shortcut and uses `*Root` scoring.
        let sveltekit_with_app = vec![
            ComponentInfo {
                name: "App".to_owned(),
                file: "src/App.svelte".to_owned(),
                category: None,
            },
            ComponentInfo {
                name: "ButtonRoot".to_owned(),
                file: "src/lib/ButtonRoot.svelte".to_owned(),
                category: None,
            },
        ];
        assert_eq!(
            pick_default_component(&sveltekit_with_app, Some("src/routes/+page.svelte")),
            Some("src/lib/ButtonRoot.svelte".to_owned())
        );
    }

    /// Temporary folder for follow tests, removed on drop.
    struct FollowDir(PathBuf);

    impl Drop for FollowDir {
        #[allow(clippy::disallowed_methods, reason = "local test folder")]
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Makes a canonical temporary open folder with the given `(path, content)` files.
    #[allow(clippy::disallowed_methods, reason = "local test folder")]
    fn follow_dir(name: &str, files: &[(&str, &str)]) -> FollowDir {
        let dir = std::env::temp_dir().join(format!("meru_design_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        for (rel, content) in files {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        FollowDir(dir)
    }

    const VITE_PKG: &str = r#"{"devDependencies":{"vite":"8.0.0","svelte":"5.0.0"}}"#;
    const KIT_PKG: &str = r#"{"devDependencies":{"@sveltejs/kit":"2.0.0"}}"#;

    /// Spawns a client on a process that reads nothing, so tests run without Node.
    fn idle_design_client() -> DesignClient {
        let mut cmd = std::process::Command::new("sleep");
        cmd.arg("30");
        DesignClient::spawn_command(cmd, Arc::new(|_| {})).expect("sleep should spawn")
    }

    fn follow_project(root: &Path) -> ProjectInfo {
        ProjectInfo {
            kind: ProjectKind::ViteSvelte,
            root: root.to_string_lossy().into_owned(),
            pages: Vec::new(),
            components: Vec::new(),
        }
    }

    #[test]
    fn design_follow_target_finds_owning_nested_project() {
        let ws = follow_dir(
            "follow_target",
            &[
                ("a/ui/package.json", VITE_PKG),
                ("b/ui/package.json", KIT_PKG),
                ("b/ui/src/lib/X.svelte", "<p>x</p>"),
            ],
        );
        let root = &ws.0;
        assert_eq!(
            design_follow_target(
                root,
                &root.join("a/ui"),
                &root.join("b/ui/src/lib/X.svelte")
            ),
            Some(root.join("b/ui"))
        );
    }

    #[test]
    fn design_follow_target_rejects_ineligible_files() {
        let ws = follow_dir(
            "follow_reject",
            &[
                ("a/ui/package.json", VITE_PKG),
                ("a/ui/inner/package.json", KIT_PKG),
                ("b/ui/package.json", KIT_PKG),
                ("b/ui/node_modules/lib/package.json", KIT_PKG),
                ("c/broken/package.json", "{ not json"),
            ],
        );
        let root = &ws.0;
        let project = root.join("a/ui");
        let target = |rel: &str| design_follow_target(root, &project, &root.join(rel));

        // A non-`.svelte` file.
        assert_eq!(target("b/ui/src/store.ts"), None);
        // A file outside the open folder.
        assert_eq!(
            design_follow_target(root, &project, Path::new("/elsewhere/ui/src/X.svelte")),
            None
        );
        // A path with a skipped folder.
        assert_eq!(target("b/ui/node_modules/lib/X.svelte"), None);
        // No owning project, and a `package.json` that does not parse.
        assert_eq!(target("docs/X.svelte"), None);
        assert_eq!(target("c/broken/X.svelte"), None);
        // Inside the Design project, also in a project nested inside it.
        assert_eq!(target("a/ui/src/X.svelte"), None);
        assert_eq!(target("a/ui/inner/src/X.svelte"), None);
        // The positive case for the same folder.
        assert_eq!(target("b/ui/src/X.svelte"), Some(root.join("b/ui")));

        // The open folder is itself a Svelte project.
        let flat = follow_dir(
            "follow_reject_flat",
            &[("package.json", KIT_PKG), ("b/ui/package.json", KIT_PKG)],
        );
        assert_eq!(
            design_follow_target(
                &flat.0,
                &flat.0.join("a"),
                &flat.0.join("b/ui/src/X.svelte")
            ),
            None
        );
    }

    #[test]
    fn design_follow_request_after_tab_change() {
        let ws = follow_dir(
            "follow_request",
            &[
                ("a/ui/package.json", VITE_PKG),
                ("a/ui/src/A.svelte", "<p>a</p>"),
                ("b/ui/package.json", KIT_PKG),
                ("b/ui/src/B.svelte", "<p>b</p>"),
            ],
        );
        let root = ws.0.clone();
        let a_file = root.join("a/ui/src/A.svelte");
        let b_file = root.join("b/ui/src/B.svelte");
        let mut editor = Editor::default();
        editor.open_folder(&root).unwrap();
        editor.open(&a_file);
        editor.open(&b_file);
        let mut app = App::for_test(editor, Config::default());
        app.design.project_root = Some(root.clone());
        app.design.project = Some(follow_project(&root.join("a/ui")));
        app.design.client = Some(idle_design_client());

        // B4: Code mode does no Design work.
        assert_eq!(app.design_follow_request(), None);

        app.design.mode = AppMode::Design;
        assert_eq!(app.design_follow_request(), Some(b_file.clone()));

        // B13: no switch while `project.open` or `dev.start` is in progress.
        app.design.pending_project_open = Some(3);
        assert_eq!(app.design_follow_request(), None);
        app.design.pending_project_open = None;
        app.design.pending_dev_start = Some(4);
        assert_eq!(app.design_follow_request(), None);
        app.design.pending_dev_start = None;

        // B15: one switch for each activation of a file.
        app.design.follow_attempt = Some(b_file.clone());
        assert_eq!(app.design_follow_request(), None);
        app.design.follow_attempt = None;

        // B18: no switch without a running daemon.
        let client = app.design.client.take();
        assert_eq!(app.design_follow_request(), None);
        app.design.client = client;

        // B2, B3: the tick starts the switch for the active tab.
        app.design.selected_ref = Some(
            serde_json::from_str(r#"{"file":"src/A.svelte","line":1,"col":1,"tag":"p"}"#).unwrap(),
        );
        app.design_draft_tick(Instant::now());
        assert!(app.design.pending_project_open.is_some());
        assert_eq!(app.design.follow_attempt.as_deref(), Some(b_file.as_path()));
        assert_eq!(app.design.project, None);
        assert_eq!(app.design.selected_ref, None);
        assert_eq!(app.design.status, DesignStatus::Starting);
        // A second tick does not start the switch again.
        let pending = app.design.pending_project_open;
        app.design_draft_tick(Instant::now());
        assert_eq!(app.design.pending_project_open, pending);

        // B12: after the switch, a tab of the old project starts a switch back.
        app.design.pending_project_open = None;
        app.design.project = Some(follow_project(&root.join("b/ui")));
        app.editor.open(&a_file);
        assert_eq!(app.design_follow_request(), Some(a_file.clone()));

        app.follow_active_design_project();
        assert_eq!(app.design.follow_attempt.as_deref(), Some(a_file.as_path()));
        assert!(app.design.pending_project_open.is_some());

        // B15: the engine opened a different folder, so `B.svelte` is not tried again ...
        app.design.pending_project_open = None;
        app.design.project = Some(follow_project(&root.join("a/ui")));
        app.design.follow_attempt = Some(b_file.clone());
        app.editor.open(&b_file);
        app.follow_active_design_project();
        assert!(app.design.pending_project_open.is_none());
        // ... until the user activates another file and then `B.svelte` again.
        app.editor.open(&a_file);
        app.follow_active_design_project();
        assert_eq!(app.design.follow_attempt, None);
        app.editor.open(&b_file);
        assert_eq!(app.design_follow_request(), Some(b_file));
    }

    #[test]
    fn design_clear_project_state_keeps_window_state() {
        let mut app = App::for_test(Editor::default(), Config::default());
        let d = &mut app.design;
        d.sub_mode = DesignSubMode::Component;
        d.breakpoint = Breakpoint::Mobile;
        d.tool = DesignTool::Preview;
        d.show_layers = false;
        d.show_inspector = false;
        d.layers_width = 300.0;
        d.inspector_width = 320.0;
        d.inspector_tab = InspectorTab::Props;
        d.project = Some(follow_project(Path::new("/tmp/a/ui")));
        let r: ElementRef =
            serde_json::from_str(r#"{"file":"src/A.svelte","line":1,"col":1,"tag":"p"}"#).unwrap();
        d.selected_ref = Some(r.clone());
        d.layers.push(FlatLayer {
            r#ref: r,
            label: "p".to_owned(),
            depth: 0,
            selected: true,
            has_children: false,
        });
        d.prop_values
            .insert("label".to_owned(), serde_json::json!("Hi"));
        d.harness_error = Some(HarnessErrorBanner {
            file: None,
            message: "boom".to_owned(),
            missing_context: None,
            suggested_parent: None,
            suggested_route: None,
        });
        d.last_edit_label = Some("Set text".to_owned());
        d.last_edit_error = Some("failed".to_owned());
        d.pending_inspect = Some((9, "src/A.svelte".to_owned(), 1, 1));
        d.pending_props = Some((10, "src/A.svelte".to_owned()));
        d.synced_drafts
            .insert(PathBuf::from("/tmp/a/ui/src/A.svelte"));
        d.pending_drafts
            .insert(PathBuf::from("/tmp/a/ui/src/A.svelte"), Instant::now());

        d.clear_project_state();

        // B7 and B14: project state and pending requests are clear.
        assert_eq!(d.project, None);
        assert_eq!(d.selected_ref, None);
        assert!(d.layers.is_empty());
        assert!(d.prop_values.is_empty());
        assert_eq!(d.harness_error, None);
        assert_eq!(d.last_edit_label, None);
        assert_eq!(d.last_edit_error, None);
        assert_eq!(d.pending_inspect, None);
        assert_eq!(d.pending_props, None);
        assert!(d.pending_edits.is_empty());
        assert!(d.synced_drafts.is_empty());
        assert!(d.pending_drafts.is_empty());

        // B8: window state is kept.
        assert_eq!(d.sub_mode, DesignSubMode::Component);
        assert_eq!(d.breakpoint, Breakpoint::Mobile);
        assert_eq!(d.tool, DesignTool::Preview);
        assert!(!d.show_layers);
        assert!(!d.show_inspector);
        assert_eq!(d.layers_width, 300.0);
        assert_eq!(d.inspector_width, 320.0);
        assert_eq!(d.inspector_tab, InspectorTab::Props);

        // B14: a late `inspect.at` response of the old project changes nothing.
        app.handle_design_event(DesignUserEvent::Daemon(DesignEvent::Response {
            id: 9,
            result: serde_json::json!({ "tag": "p" }),
        }));
        assert_eq!(app.design.inspection, None);
        assert_eq!(app.design.selected_ref, None);
    }

    #[test]
    fn design_project_open_response_uses_active_page_route() {
        let ws = follow_dir(
            "follow_route",
            &[
                ("src/routes/+page.svelte", "<h1>home</h1>"),
                ("src/routes/about/+page.svelte", "<h1>about</h1>"),
                ("src/lib/Button.svelte", "<button>b</button>"),
            ],
        );
        let root = ws.0.clone();
        let project = ProjectInfo {
            kind: ProjectKind::Sveltekit,
            root: root.to_string_lossy().into_owned(),
            pages: vec![
                PageInfo {
                    route: "/".to_owned(),
                    file: Some("src/routes/+page.svelte".to_owned()),
                    dynamic: false,
                },
                PageInfo {
                    route: "/about".to_owned(),
                    file: Some("src/routes/about/+page.svelte".to_owned()),
                    dynamic: false,
                },
            ],
            components: vec![ComponentInfo {
                name: "Button".to_owned(),
                file: "src/lib/Button.svelte".to_owned(),
                category: None,
            }],
        };
        let open = |app: &mut App| {
            app.design.pending_project_open = Some(1);
            app.handle_design_event(DesignUserEvent::Daemon(DesignEvent::Response {
                id: 1,
                result: serde_json::to_value(&project).unwrap(),
            }));
        };

        // B9: the active `+page.svelte` tab picks its route.
        let mut editor = Editor::default();
        editor.open_folder(&root).unwrap();
        editor.open(&root.join("src/routes/about/+page.svelte"));
        let mut app = App::for_test(editor, Config::default());
        open(&mut app);
        assert_eq!(app.design.active_route, "/about");

        // B9: a component tab keeps the default route and picks the component.
        app.editor.open(&root.join("src/lib/Button.svelte"));
        open(&mut app);
        assert_eq!(app.design.active_route, "/");
        assert_eq!(
            app.design.active_component.as_deref(),
            Some("src/lib/Button.svelte")
        );

        // B9a: a manual route stays when a tab of the same project becomes active.
        app.design.mode = AppMode::Design;
        app.design.project_root = Some(root.clone());
        app.design.client = Some(idle_design_client());
        app.navigate_design_route("/about".to_owned());
        app.design.pending_dev_start = None;
        app.editor.open(&root.join("src/routes/+page.svelte"));
        assert_eq!(app.design_follow_request(), None);
        app.follow_active_design_project();
        assert_eq!(app.design.active_route, "/about");
    }
}
