//! Design mode Layers rail, element inspection, CSS/class/text editing, OKLCH Lab wiring,
//! and isolated component props state & actions.

use meru_design::{ElementRef, HostCommand, HostInit, InspectResult, LayerNode, PropInfo};

use super::*;
use crate::app::tools::oklch_lab::color::{FormatId, format_color};
use crate::field::TextField;

/// Active tab inside the right-hand Design inspector panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    /// Element classes, inner text, layout/style properties, and node actions.
    #[default]
    Design,
    /// Component `$props()` live preview controls (`Component` sub-mode).
    Props,
}

/// Editable text field identifiers inside the Design inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DesignFieldId {
    /// Class token input (`Add class...`).
    AddClass,
    /// Element inner text input.
    Text,
    /// CSS `width` style input.
    StyleWidth,
    /// CSS `height` style input.
    StyleHeight,
    /// CSS `padding` style input.
    StylePadding,
    /// CSS `margin` style input.
    StyleMargin,
    /// CSS `gap` style input.
    StyleGap,
    /// CSS `border-radius` style input.
    StyleRadius,
    /// CSS `opacity` style input.
    StyleOpacity,
    /// CSS `color` style input.
    StyleColor,
    /// CSS `background-color` style input.
    StyleBg,
    /// Component prop input by index in `DesignState::component_props`.
    Prop(usize),
    /// Synthetic `Label (children)` input when `children` is not in `component_props`.
    PropChildren,
}

impl DesignFieldId {
    /// All nine CSS style fields paired with their CSS property names.
    pub(crate) const STYLE_SPECS: [(Self, &'static str); 9] = [
        (Self::StyleWidth, "width"),
        (Self::StyleHeight, "height"),
        (Self::StylePadding, "padding"),
        (Self::StyleMargin, "margin"),
        (Self::StyleGap, "gap"),
        (Self::StyleRadius, "border-radius"),
        (Self::StyleOpacity, "opacity"),
        (Self::StyleColor, "color"),
        (Self::StyleBg, "background-color"),
    ];

    /// Returns the CSS property name for style fields, or `None` for non-style fields.
    #[must_use]
    pub const fn css_prop(self) -> Option<&'static str> {
        match self {
            Self::StyleWidth => Some("width"),
            Self::StyleHeight => Some("height"),
            Self::StylePadding => Some("padding"),
            Self::StyleMargin => Some("margin"),
            Self::StyleGap => Some("gap"),
            Self::StyleRadius => Some("border-radius"),
            Self::StyleOpacity => Some("opacity"),
            Self::StyleColor => Some("color"),
            Self::StyleBg => Some("background-color"),
            Self::AddClass | Self::Text | Self::Prop(_) | Self::PropChildren => None,
        }
    }

    /// Returns `true` if this field edits one of the nine CSS style properties.
    #[must_use]
    pub const fn is_style(self) -> bool {
        self.css_prop().is_some()
    }
}

/// Editable [`TextField`] storage for the Design inspector panel.
#[derive(Default)]
pub struct DesignFields {
    /// Input for adding Tailwind/CSS class tokens.
    pub add_class: TextField,
    /// Input for editing plain element text content.
    pub text: TextField,
    /// Input for CSS `width`.
    pub style_width: TextField,
    /// Input for CSS `height`.
    pub style_height: TextField,
    /// Input for CSS `padding`.
    pub style_padding: TextField,
    /// Input for CSS `margin`.
    pub style_margin: TextField,
    /// Input for CSS `gap`.
    pub style_gap: TextField,
    /// Input for CSS `border-radius`.
    pub style_radius: TextField,
    /// Input for CSS `opacity`.
    pub style_opacity: TextField,
    /// Input for CSS `color`.
    pub style_color: TextField,
    /// Input for CSS `background-color`.
    pub style_bg: TextField,
    /// Dynamic inputs for component props (kept aligned with `DesignState::component_props`).
    pub prop_fields: Vec<TextField>,
    /// Synthetic `Label (children)` input when `children` is not declared in `component_props`.
    pub prop_children: TextField,
}

impl DesignFields {
    /// Returns a shared reference to the [`TextField`] identified by `id`.
    #[must_use]
    pub fn get(&self, id: DesignFieldId) -> Option<&TextField> {
        match id {
            DesignFieldId::AddClass => Some(&self.add_class),
            DesignFieldId::Text => Some(&self.text),
            DesignFieldId::StyleWidth => Some(&self.style_width),
            DesignFieldId::StyleHeight => Some(&self.style_height),
            DesignFieldId::StylePadding => Some(&self.style_padding),
            DesignFieldId::StyleMargin => Some(&self.style_margin),
            DesignFieldId::StyleGap => Some(&self.style_gap),
            DesignFieldId::StyleRadius => Some(&self.style_radius),
            DesignFieldId::StyleOpacity => Some(&self.style_opacity),
            DesignFieldId::StyleColor => Some(&self.style_color),
            DesignFieldId::StyleBg => Some(&self.style_bg),
            DesignFieldId::Prop(idx) => self.prop_fields.get(idx),
            DesignFieldId::PropChildren => Some(&self.prop_children),
        }
    }

    /// Returns a mutable reference to the [`TextField`] identified by `id`.
    pub fn get_mut(&mut self, id: DesignFieldId) -> Option<&mut TextField> {
        match id {
            DesignFieldId::AddClass => Some(&mut self.add_class),
            DesignFieldId::Text => Some(&mut self.text),
            DesignFieldId::StyleWidth => Some(&mut self.style_width),
            DesignFieldId::StyleHeight => Some(&mut self.style_height),
            DesignFieldId::StylePadding => Some(&mut self.style_padding),
            DesignFieldId::StyleMargin => Some(&mut self.style_margin),
            DesignFieldId::StyleGap => Some(&mut self.style_gap),
            DesignFieldId::StyleRadius => Some(&mut self.style_radius),
            DesignFieldId::StyleOpacity => Some(&mut self.style_opacity),
            DesignFieldId::StyleColor => Some(&mut self.style_color),
            DesignFieldId::StyleBg => Some(&mut self.style_bg),
            DesignFieldId::Prop(idx) => self.prop_fields.get_mut(idx),
            DesignFieldId::PropChildren => Some(&mut self.prop_children),
        }
    }

    /// Clears all inspector text fields.
    pub fn clear_all(&mut self) {
        self.add_class.set_text("");
        self.text.set_text("");
        for (id, _) in DesignFieldId::STYLE_SPECS {
            if let Some(field) = self.get_mut(id) {
                field.set_text("");
            }
        }
        self.prop_fields.clear();
        self.prop_children.set_text("");
    }
}

/// Flattened row representing one node in the Design Layers tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatLayer {
    /// Source-mapped element reference for this layer.
    pub r#ref: ElementRef,
    /// Display label in the Layers rail.
    pub label: String,
    /// Tree nesting depth (0 for top-level roots).
    pub depth: u16,
    /// Whether this layer is currently selected.
    pub selected: bool,
    /// Whether this layer has nested children.
    pub has_children: bool,
}

/// Direction for stepping through `InspectResult` AST neighbors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NavDir {
    Parent,
    Prev,
    Next,
    Child,
}

/// Flattens a recursive [`LayerNode`] tree into display-ordered [`FlatLayer`] rows.
#[must_use]
pub(crate) fn flatten_layers(nodes: &[LayerNode]) -> Vec<FlatLayer> {
    let mut out = Vec::new();
    flatten_layers_into(nodes, 0, &mut out);
    out
}

fn flatten_layers_into(nodes: &[LayerNode], depth: u16, out: &mut Vec<FlatLayer>) {
    for node in nodes {
        let children = node.children.as_deref().unwrap_or(&[]);
        out.push(FlatLayer {
            r#ref: node.r#ref.clone(),
            label: node.name.clone(),
            depth,
            selected: node.selected.unwrap_or(false),
            has_children: !children.is_empty(),
        });
        if !children.is_empty() {
            flatten_layers_into(children, depth.saturating_add(1), out);
        }
    }
}

/// Parses a TypeScript string-literal union type such as `'primary' | 'secondary' | 'ghost'`
/// into ordered pill option labels.
#[must_use]
pub(crate) fn parse_union_options(type_str: &str) -> Option<Vec<String>> {
    let trimmed = type_str.trim().trim_start_matches('|').trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut opts = Vec::new();
    for part in trimmed.split('|') {
        let token = part.trim();
        if token == "undefined" || token == "null" {
            continue;
        }
        let inner = token
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .or_else(|| token.strip_prefix('"').and_then(|s| s.strip_suffix('"')))?;
        if !opts.iter().any(|existing| existing == inner) {
            opts.push(inner.to_owned());
        }
    }
    (opts.len() >= 2).then_some(opts)
}

/// Checks whether two [`ElementRef`] values point to the same DOM/source element.
fn refs_match(a: &ElementRef, b: &ElementRef) -> bool {
    a.file == b.file && a.line == b.line && a.col == b.col && a.i == b.i
}

/// Formats a prop default/override value for display inside a [`TextField`].
fn prop_value_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => strip_matching_quotes(s).to_owned(),
        serde_json::Value::Object(map) => match map.get("$snippet") {
            Some(serde_json::Value::String(s)) => s.clone(),
            _ => value.to_string(),
        },
        serde_json::Value::Array(_) => value.to_string(),
    }
}

fn strip_matching_quotes(s: &str) -> &str {
    let trimmed = s.trim();
    trimmed
        .strip_prefix('\'')
        .and_then(|inner| inner.strip_suffix('\''))
        .or_else(|| {
            trimmed
                .strip_prefix('"')
                .and_then(|inner| inner.strip_suffix('"'))
        })
        .unwrap_or(trimmed)
}

/// Converts a camelCase identifier (e.g. `textSize`) into kebab-case (`text-size`).
#[must_use]
fn to_kebab_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, ch) in s.chars().enumerate() {
        if ch.is_uppercase() {
            if i > 0 {
                out.push('-');
            }
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Returns `true` for internal/non-visual Svelte props (`...rest`, `ref`, `$bindable`, callbacks).
#[must_use]
pub(crate) fn is_internal_prop(prop: &PropInfo) -> bool {
    if prop.rest == Some(true) || prop.name == "ref" {
        return true;
    }
    if prop.default.as_ref().is_some_and(|v| match v {
        serde_json::Value::String(s) => s.contains("$bindable"),
        other => other.to_string().contains("$bindable"),
    }) {
        return true;
    }
    prop.r#type.as_deref().is_some_and(|t| t.contains("=>"))
        || prop
            .name
            .strip_prefix("on")
            .is_some_and(|rest| rest.chars().next().is_some_and(char::is_uppercase))
        || matches!(
            prop.name.as_str(),
            "onclick"
                | "ondblclick"
                | "onchange"
                | "oninput"
                | "onfocus"
                | "onblur"
                | "onsubmit"
                | "onreset"
                | "onkeydown"
                | "onkeyup"
                | "onkeypress"
                | "onmousedown"
                | "onmouseup"
                | "onmousemove"
                | "onmouseenter"
                | "onmouseleave"
                | "onmouseover"
                | "onmouseout"
                | "onpointerdown"
                | "onpointerup"
                | "onpointermove"
                | "onpointerenter"
                | "onpointerleave"
                | "onpointercancel"
                | "ontouchstart"
                | "ontouchend"
                | "ontouchmove"
                | "onwheel"
                | "onscroll"
                | "oncontextmenu"
        )
}

/// Returns `true` when `prop` should render as a boolean toggle switch.
#[must_use]
pub(crate) fn is_boolean_prop(prop: &PropInfo) -> bool {
    if prop.r#type.as_deref().is_some_and(|t| {
        let trimmed = t.trim();
        trimmed == "boolean"
            || trimmed.split('|').any(|part| part.trim() == "boolean")
            || trimmed.contains("['disabled']")
    }) {
        return true;
    }
    if prop.default.as_ref().is_some_and(|v| match v {
        serde_json::Value::Bool(_) => true,
        serde_json::Value::String(s) => matches!(strip_matching_quotes(s), "true" | "false"),
        _ => false,
    }) {
        return true;
    }
    matches!(
        prop.name.as_str(),
        "disabled" | "iconOnly" | "pending" | "checked" | "open" | "required" | "readonly"
    )
}

/// Returns `true` if `cls` is a typography size token (`text-xs` .. `text-4xl`) rather than a color.
fn is_text_size_class(cls: &str) -> bool {
    matches!(
        cls,
        "text-xs"
            | "text-sm"
            | "text-md"
            | "text-bs"
            | "text-lg"
            | "text-xl"
            | "text-2xl"
            | "text-3xl"
            | "text-4xl"
    )
}

/// Resolves selectable option pills for `prop` from its declared union type or stylesheet
/// `css_options`.
#[must_use]
pub(crate) fn live_prop_options(
    prop: &PropInfo,
    dom_state: &LiveDomState,
) -> Option<Vec<String>> {
    if let Some(opts) = prop.r#type.as_deref().and_then(parse_union_options) {
        return Some(opts);
    }
    dom_state
        .css_options
        .get(&prop.name)
        .filter(|opts| !opts.is_empty())
        .cloned()
}

/// Resolves the active string value for `prop` from overrides, live DOM attrs, live classes, or
/// static default.
#[must_use]
pub(crate) fn live_prop_value(
    prop: &PropInfo,
    prop_values: &HashMap<String, serde_json::Value>,
    dom_state: &LiveDomState,
) -> Option<String> {
    if let Some(val) = prop_values.get(&prop.name) {
        let text = prop_value_text(val);
        if !text.is_empty() || val.is_boolean() {
            return Some(text);
        }
    }
    if prop.name == "children" && !dom_state.live_text.is_empty() {
        return Some(dom_state.live_text.clone());
    }
    let data_key = format!("data-{}", to_kebab_case(&prop.name));
    if let Some(attr_val) = dom_state
        .live_attrs
        .get(&data_key)
        .or_else(|| dom_state.live_attrs.get(&prop.name))
        .filter(|v| !v.is_empty())
    {
        return Some(attr_val.clone());
    }
    match prop.name.as_str() {
        "pad" => {
            if let Some(cls) = dom_state.live_classes.iter().find(|c| {
                c.starts_with("pad-")
                    || c.starts_with("px-")
                    || c.starts_with("py-")
                    || c.starts_with("p-")
            }) {
                return Some(cls.clone());
            }
        }
        "gap" => {
            if let Some(cls) = dom_state.live_classes.iter().find(|c| c.starts_with("gap-")) {
                return Some(cls.clone());
            }
        }
        "textColor" => {
            if let Some(cls) = dom_state
                .live_classes
                .iter()
                .find(|c| c.starts_with("text-") && !is_text_size_class(c))
            {
                return Some(cls.clone());
            }
        }
        _ => {}
    }
    prop.default
        .as_ref()
        .map(prop_value_text)
        .filter(|s| !s.is_empty())
}

/// Resolves the active boolean state for `prop` from overrides, live DOM attrs, or static default.
#[must_use]
pub(crate) fn live_prop_bool(
    prop: &PropInfo,
    prop_values: &HashMap<String, serde_json::Value>,
    dom_state: &LiveDomState,
) -> bool {
    match prop_values.get(&prop.name) {
        Some(serde_json::Value::Bool(b)) => return *b,
        Some(serde_json::Value::String(s)) => return strip_matching_quotes(s) == "true",
        _ => {}
    }
    let kebab = to_kebab_case(&prop.name);
    let data_key = format!("data-{kebab}");
    if let Some(val) = dom_state
        .live_attrs
        .get(&data_key)
        .or_else(|| dom_state.live_attrs.get(&prop.name))
    {
        return val != "false";
    }
    let aria_key = format!("aria-{kebab}");
    if let Some(val) = dom_state.live_attrs.get(&aria_key) {
        return val == "true";
    }
    if prop.name == "disabled"
        && dom_state
            .live_attrs
            .get("aria-disabled")
            .is_some_and(|v| v == "true")
    {
        return true;
    }
    prop.default.as_ref().is_some_and(|v| match v {
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::String(s) => strip_matching_quotes(s) == "true",
        _ => false,
    })
}

impl App {
    /// Returns the mutable [`TextField`] for a focused [`DesignFieldId`].
    pub(in crate::app) fn design_focused_field(
        &mut self,
        id: DesignFieldId,
    ) -> Option<&mut TextField> {
        self.design.fields.get_mut(id)
    }

    /// Toggles the Design Layers rail and requests `wantTree: true` from the bridge when shown
    /// (**BF-003**).
    pub(crate) fn toggle_design_layers(&mut self) {
        self.design.show_layers = !self.design.show_layers;
        if self.design.show_layers {
            let frame = self.design.bridge_frame.clone();
            self.push_design_init_to_webview(&frame, true);
        }
        self.remember_design_panels();
        self.relayout();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// Toggles the Design Inspector panel.
    pub(crate) fn toggle_design_inspector(&mut self) {
        self.design.show_inspector = !self.design.show_inspector;
        if !self.design.show_inspector && matches!(self.focus, Focus::DesignField(_)) {
            self.set_focus(Focus::Editor);
        }
        self.remember_design_panels();
        self.relayout();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// Sends `inspect.at` for `(file, line, col)` and records it in `pending_inspect`.
    pub(crate) fn request_design_inspect(&mut self, file: &str, line: u32, col: u32) {
        let Some(client) = &self.design.client else {
            return;
        };
        let params = serde_json::json!({
            "file": file,
            "line": line,
            "col": col,
        });
        if let Ok(id) = client.send("inspect.at", params) {
            self.design.pending_inspect = Some((id, file.to_owned(), line, col));
        }
    }

    /// Sends `inspect.props` for component `file` and records it in `pending_props`.
    pub(crate) fn request_design_props(&mut self, file: &str) {
        let Some(client) = &self.design.client else {
            return;
        };
        let params = serde_json::json!({ "file": file });
        if let Ok(id) = client.send("inspect.props", params) {
            self.design.pending_props = Some((id, file.to_owned()));
        }
    }

    /// Handles a completed `inspect.at` response.
    pub(super) fn handle_inspect_at_response(&mut self, id: u64, result: serde_json::Value) {
        let Some((req_id, ref req_file, ..)) = self.design.pending_inspect else {
            return;
        };
        if req_id != id {
            return;
        }
        let req_file = req_file.clone();
        self.design.pending_inspect = None;

        match serde_json::from_value::<InspectResult>(result) {
            Ok(res) => {
                if self.focus != Focus::DesignField(DesignFieldId::Text) {
                    self.design
                        .fields
                        .text
                        .set_text(res.text.as_deref().unwrap_or(""));
                }
                if let Some(sel) = &mut self.design.selected_ref
                    && sel.file == req_file
                    && sel.line == res.line
                    && sel.col == res.col
                {
                    sel.tag = res.name.clone();
                }
                self.design.inspection = Some(res);
                self.design.last_edit_error = None;
            }
            Err(err) => {
                self.design.last_edit_error = Some(format!("Invalid inspect.at response: {err}"));
            }
        }
        self.request_redraw();
    }

    /// Handles a completed `inspect.props` response.
    pub(super) fn handle_inspect_props_response(&mut self, id: u64, result: serde_json::Value) {
        let Some((req_id, file)) = self.design.pending_props.take() else {
            return;
        };
        if req_id != id {
            self.design.pending_props = Some((req_id, file));
            return;
        }

        match serde_json::from_value::<Vec<PropInfo>>(result) {
            Ok(props) => {
                if self.design.props_component.as_deref() != Some(file.as_str()) {
                    self.design.prop_values.clear();
                    self.design.props_component = Some(file);
                } else {
                    self.design
                        .prop_values
                        .retain(|k, _| props.iter().any(|p| p.name == *k));
                }
                self.design.component_props = props;
                self.sync_prop_fields();
            }
            Err(err) => {
                self.design.last_edit_error =
                    Some(format!("Invalid inspect.props response: {err}"));
            }
        }
        self.request_redraw();
    }

    /// Resizes and populates `fields.prop_fields` to match `component_props`, `prop_values`, and
    /// `dom_state`.
    pub(super) fn sync_prop_fields(&mut self) {
        if self.focus != Focus::DesignField(DesignFieldId::PropChildren) {
            let children_text = self
                .design
                .prop_values
                .get("children")
                .map(prop_value_text)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.design.dom_state.live_text.clone());
            self.design.fields.prop_children.set_text(&children_text);
        }
        let count = self.design.component_props.len();
        self.design
            .fields
            .prop_fields
            .resize_with(count, TextField::default);
        for (idx, prop) in self.design.component_props.iter().enumerate() {
            if self.focus == Focus::DesignField(DesignFieldId::Prop(idx)) {
                continue;
            }
            let val_text =
                live_prop_value(prop, &self.design.prop_values, &self.design.dom_state)
                    .unwrap_or_default();
            self.design.fields.prop_fields[idx].set_text(&val_text);
        }
    }

    /// Keeps `FlatLayer::selected` synchronized with `DesignState::selected_ref`.
    pub(crate) fn sync_layer_selection(&mut self) {
        let selected = self.design.selected_ref.as_ref();
        for layer in &mut self.design.layers {
            if let Some(sel) = selected {
                layer.selected = refs_match(&layer.r#ref, sel);
            } else {
                layer.selected = false;
            }
        }
    }

    /// Updates unfocused style fields from `DesignState::computed_styles` (**BF-006** safe).
    pub(crate) fn sync_style_fields_from_computed(&mut self) {
        if matches!(self.focus, Focus::DesignField(id) if id.is_style()) {
            return;
        }
        for (id, css_prop) in DesignFieldId::STYLE_SPECS {
            if self.focus == Focus::DesignField(id) {
                continue;
            }
            let val = self
                .design
                .computed_styles
                .get(css_prop)
                .map(String::as_str)
                .unwrap_or("");
            if let Some(field) = self.design.fields.get_mut(id) {
                field.set_text(val);
            }
        }
    }

    /// Selects layer row `idx`, runs `inspect.at`, and highlights/reveals it in the webview.
    pub(crate) fn select_design_layer(&mut self, idx: usize) {
        let Some(layer) = self.design.layers.get(idx).cloned() else {
            return;
        };
        self.design.selected_ref = Some(layer.r#ref.clone());
        self.design.harness_error = None;
        self.design.last_edit_error = None;
        self.design.inspector_scroll = 0.0;
        self.sync_layer_selection();
        self.request_design_inspect(&layer.r#ref.file, layer.r#ref.line, layer.r#ref.col);
        self.push_design_select_and_reveal(&layer.r#ref);
        self.relayout();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// Navigates `selected_ref` to the `parent`, `prev`, `next`, or `child` target in `inspection`.
    pub(crate) fn navigate_design_inspection(&mut self, dir: NavDir) {
        let Some(ins) = &self.design.inspection else {
            return;
        };
        let target_val = match dir {
            NavDir::Parent => ins.parent.as_ref(),
            NavDir::Prev => ins.prev.as_ref(),
            NavDir::Next => ins.next.as_ref(),
            NavDir::Child => ins.child.as_ref(),
        };
        let Some(target) = target_val else {
            return;
        };
        let Some(line) = target.get("line").and_then(serde_json::Value::as_u64) else {
            return;
        };
        let Some(col) = target.get("col").and_then(serde_json::Value::as_u64) else {
            return;
        };
        let Ok(line) = u32::try_from(line) else {
            return;
        };
        let Ok(col) = u32::try_from(col) else {
            return;
        };

        let target_name = target
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let Some(sel) = &mut self.design.selected_ref else {
            return;
        };
        let changed = sel.line != line || sel.col != col;
        sel.line = line;
        sel.col = col;
        sel.fs = Some(format!("{}:{line}:{col}", sel.file));
        sel.i = None;
        if let Some(name) = target_name {
            sel.tag = name;
        } else if changed {
            sel.tag = self
                .design
                .layers
                .iter()
                .find(|l| l.r#ref.file == sel.file && l.r#ref.line == line && l.r#ref.col == col)
                .map_or_else(|| "element".to_owned(), |l| l.label.clone());
            sel.text.clear();
        }
        let updated_ref = sel.clone();

        self.design.inspector_scroll = 0.0;
        self.design.computed_styles.clear();
        self.sync_style_fields_from_computed();
        self.sync_layer_selection();
        self.request_design_inspect(&updated_ref.file, line, col);
        self.push_design_select_and_reveal(&updated_ref);
        self.request_redraw();
    }

    /// Commits the current text of Design inspector field `id` (`Enter` key).
    pub(crate) fn commit_design_field(&mut self, id: DesignFieldId) {
        match id {
            DesignFieldId::AddClass => {
                let raw = self.design.fields.add_class.text().to_owned();
                let add: Vec<String> = raw.split_whitespace().map(str::to_owned).collect();
                if add.is_empty() {
                    return;
                }
                self.request_design_edit_at_selected(
                    serde_json::json!({ "op": "setClasses", "add": add }),
                    true,
                );
                self.design.fields.add_class.set_text("");
            }
            DesignFieldId::Text => {
                let text = self.design.fields.text.text().to_owned();
                self.request_design_edit_at_selected(
                    serde_json::json!({ "op": "setText", "text": text }),
                    true,
                );
            }
            style_id if style_id.is_style() => {
                let Some(css_prop) = style_id.css_prop() else {
                    return;
                };
                let Some(raw) = self.design.fields.get(style_id).map(TextField::text) else {
                    return;
                };
                let trimmed = raw.trim().to_owned();
                let prop_val = if trimmed.is_empty() {
                    serde_json::Value::Null
                } else {
                    serde_json::Value::String(trimmed)
                };
                let mut props = serde_json::Map::new();
                props.insert(css_prop.to_owned(), prop_val);
                self.request_design_edit_at_selected(
                    serde_json::json!({
                        "op": "patchStyle",
                        "props": props,
                        "mode": "auto",
                    }),
                    true,
                );
            }
            DesignFieldId::Prop(idx) => {
                let Some(prop) = self.design.component_props.get(idx).cloned() else {
                    return;
                };
                let Some(text) = self
                    .design
                    .fields
                    .prop_fields
                    .get(idx)
                    .map(|f| f.text().to_owned())
                else {
                    return;
                };
                let trimmed = text.trim();
                if trimmed.is_empty() && !prop.required {
                    self.design.prop_values.remove(&prop.name);
                } else {
                    let is_snippet = prop.name == "children"
                        || prop
                            .r#type
                            .as_deref()
                            .is_some_and(|t| t.contains("Snippet"));
                    let val = if is_snippet {
                        serde_json::json!({ "$snippet": text })
                    } else if prop.r#type.as_deref().is_some_and(|t| t.trim() == "number") {
                        if let Ok(n) = trimmed.parse::<f64>()
                            && n.is_finite()
                        {
                            serde_json::json!(n)
                        } else {
                            serde_json::Value::String(text)
                        }
                    } else if prop
                        .r#type
                        .as_deref()
                        .is_some_and(|t| t.trim() == "boolean")
                    {
                        match trimmed {
                            "true" => serde_json::Value::Bool(true),
                            "false" => serde_json::Value::Bool(false),
                            _ => serde_json::Value::String(text),
                        }
                    } else {
                        serde_json::Value::String(text)
                    };
                    self.design.prop_values.insert(prop.name, val);
                }
                self.push_design_props();
            }
            DesignFieldId::PropChildren => {
                let text = self.design.fields.prop_children.text().to_owned();
                if text.trim().is_empty() {
                    self.design.prop_values.remove("children");
                } else {
                    self.design
                        .prop_values
                        .insert("children".to_owned(), serde_json::json!({ "$snippet": text }));
                }
                self.push_design_props();
            }
            _ => {}
        }
        self.request_redraw();
    }

    /// Reads the active OKLCH Lab formatted CSS color and applies it to `color` or
    /// `background-color` on the selected element.
    pub(crate) fn apply_oklch_to_design_style(&mut self, field_id: DesignFieldId) {
        let Some(css_prop) = field_id.css_prop() else {
            return;
        };
        let color_str = format_color(
            self.tools.oklch.color,
            FormatId::Oklch,
            self.tools.oklch.format,
        );
        if let Some(field) = self.design.fields.get_mut(field_id) {
            field.set_text(&color_str);
        }
        let mut props = serde_json::Map::new();
        props.insert(css_prop.to_owned(), serde_json::Value::String(color_str));
        self.request_design_edit_at_selected(
            serde_json::json!({
                "op": "patchStyle",
                "props": props,
                "mode": "auto",
            }),
            true,
        );
        self.request_redraw();
    }

    /// Toggles a boolean component prop at `idx` and pushes updated props to the harness.
    pub(crate) fn toggle_design_prop(&mut self, idx: usize) {
        let Some(prop) = self.design.component_props.get(idx).cloned() else {
            return;
        };
        let cur = live_prop_bool(&prop, &self.design.prop_values, &self.design.dom_state);
        let next = !cur;
        self.design
            .prop_values
            .insert(prop.name, serde_json::Value::Bool(next));
        if let Some(field) = self.design.fields.prop_fields.get_mut(idx) {
            field.set_text(if next { "true" } else { "false" });
        }
        self.push_design_props();
        self.request_redraw();
    }

    /// Sets union literal or stylesheet option `opt_idx` for prop `prop_idx` and pushes props to
    /// the harness.
    pub(crate) fn set_design_prop_option(&mut self, prop_idx: usize, opt_idx: usize) {
        let Some(prop) = self.design.component_props.get(prop_idx).cloned() else {
            return;
        };
        let Some(opts) = live_prop_options(&prop, &self.design.dom_state) else {
            return;
        };
        let Some(option) = opts.get(opt_idx).cloned() else {
            return;
        };
        if let Some(field) = self.design.fields.prop_fields.get_mut(prop_idx) {
            field.set_text(&option);
        }
        self.design
            .prop_values
            .insert(prop.name, serde_json::Value::String(option));
        self.push_design_props();
        self.request_redraw();
    }

    /// Dispatches live component prop overrides to the component harness (**BF-005** guarded).
    pub(crate) fn push_design_props(&mut self) {
        if self.design.sub_mode != DesignSubMode::Component || !self.design.harness_live {
            return;
        }
        let Some(file) = self.design.active_component.as_deref() else {
            return;
        };
        #[cfg(target_os = "macos")]
        if let Some(webview) = &self.design.webview {
            let cmd = serde_json::json!({
                "__surface": true,
                "frame": "harness",
                "cmd": "props",
                "file": file,
                "props": self.design.prop_values,
            });
            if let Ok(json) = serde_json::to_string(&cmd) {
                let js = format!("window.__meruHostDispatch && window.__meruHostDispatch({json});");
                webview.eval_js(&js);
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = file;
    }

    /// Dispatches `HostCommand::Init` to the loaded bridge script (**BF-003**).
    pub(crate) fn push_design_init_to_webview(&self, frame: &str, want_tree: bool) {
        #[cfg(target_os = "macos")]
        if let Some(webview) = &self.design.webview {
            let cmd = HostCommand::Init(HostInit {
                frame: frame.to_owned(),
                tool: Some(self.design.tool.to_protocol()),
                zoom: None,
                viewport_height: None,
                paused: None,
                canvas: None,
                want_tree: Some(want_tree),
            })
            .to_surface_value(None);
            if let Ok(json) = serde_json::to_string(&cmd) {
                let js = format!("window.__meruHostDispatch && window.__meruHostDispatch({json});");
                webview.eval_js(&js);
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (frame, want_tree);
    }

    /// Dispatches `HostCommand::Select` and `HostCommand::Reveal` for `r#ref` to the bridge.
    pub(crate) fn push_design_select_and_reveal(&self, r#ref: &ElementRef) {
        #[cfg(target_os = "macos")]
        if let Some(webview) = &self.design.webview {
            let select_cmd = HostCommand::Select {
                r#ref: Some(r#ref.clone()),
                add: None,
            }
            .to_surface_value(None);
            let reveal_cmd = HostCommand::Reveal {
                r#ref: r#ref.clone(),
            }
            .to_surface_value(None);
            if let (Ok(sel_json), Ok(rev_json)) = (
                serde_json::to_string(&select_cmd),
                serde_json::to_string(&reveal_cmd),
            ) {
                let js = format!(
                    "if (window.__meruHostDispatch) {{ window.__meruHostDispatch({sel_json}); window.__meruHostDispatch({rev_json}); }}"
                );
                webview.eval_js(&js);
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = r#ref;
    }

    /// Dispatches a transient `HostCommand::PreviewStyle` for the currently selected element.
    #[allow(dead_code)]
    pub(crate) fn preview_design_style(&self, prop: &str, value: Option<&str>) {
        #[cfg(target_os = "macos")]
        if let (Some(webview), Some(r#ref)) = (&self.design.webview, &self.design.selected_ref) {
            let style = value.map(|v| {
                let mut map = std::collections::BTreeMap::new();
                map.insert(prop.to_owned(), v.to_owned());
                map
            });
            let cmd = HostCommand::PreviewStyle {
                r#ref: r#ref.clone(),
                style,
            }
            .to_surface_value(None);
            if let Ok(json) = serde_json::to_string(&cmd) {
                let js = format!("window.__meruHostDispatch && window.__meruHostDispatch({json});");
                webview.eval_js(&js);
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (prop, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_prop(name: &str, ty: Option<&str>) -> PropInfo {
        PropInfo {
            name: name.to_owned(),
            default: None,
            required: false,
            r#type: ty.map(str::to_owned),
            rest: None,
            extra: serde_json::Map::new(),
        }
    }

    #[test]
    fn is_internal_prop_preserves_on_once_and_filters_callbacks() {
        let on_bool = make_prop("on", Some("boolean"));
        let once_bool = make_prop("once", Some("boolean"));
        let online_bool = make_prop("online", Some("boolean"));
        assert!(!is_internal_prop(&on_bool));
        assert!(!is_internal_prop(&once_bool));
        assert!(!is_internal_prop(&online_bool));

        let onclick = make_prop("onclick", None);
        let on_click_camel = make_prop("onClick", None);
        let custom_cb = make_prop("handler", Some("() => void"));
        assert!(is_internal_prop(&onclick));
        assert!(is_internal_prop(&on_click_camel));
        assert!(is_internal_prop(&custom_cb));
    }
}
