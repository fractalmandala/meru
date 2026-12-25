//! Code out: a design (or one frame) as a Svelte 5 component. Components become snippets whose
//! parameters are the component's props; instances become `{@render Name({ … })}` with their
//! slot content passed as snippets. An instance whose edits props can't express (overrides,
//! viewport placement, edited nested instances, hidden layers, prototypes) is written out as
//! its layers, as the HTML export writes it.
//!
//! One-way, like every export: the stored model stays nodes and rules.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::code::{CANVAS_ATTRIBUTE, Styling, js_string, pascal};
use crate::components::{PropKind, PropValue};
use crate::export::{Placement, VOID, declarations};
use crate::{Component, Document, Instance, Namespace, Node, NodeId, Override, Props};

/// Markup text: Svelte reads `{` and `}` as expressions.
fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '{' => out.push_str("&#123;"),
            '}' => out.push_str("&#125;"),
            _ => out.push(c),
        }
    }
    out
}

/// A quoted attribute value.
fn attr_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '{' => out.push_str("&#123;"),
            '}' => out.push_str("&#125;"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

fn identifier(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

/// An object key: bare when it can be.
fn key(name: &str) -> String {
    if identifier(name) {
        name.to_owned()
    } else {
        js_string(name)
    }
}

fn value(v: &PropValue) -> String {
    match v {
        PropValue::Text(s) => js_string(s),
        PropValue::Bool(b) => b.to_string(),
        PropValue::Number(n) => n.to_string(),
    }
}

/// `<!-- … -->` text, which can't hold `--`.
fn comment(s: &str) -> String {
    s.replace(['\n', '\r'], " ").replace("--", "- -")
}

/// Block-level by default: whitespace between them never shows.
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "dd",
    "details",
    "dialog",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "tbody",
    "thead",
    "tfoot",
    "tr",
    "ul",
];

struct Writer<'d> {
    doc: &'d Document,
    styling: Styling,
    /// Component id → its snippet name.
    names: HashMap<String, String>,
    /// Components to define, found while writing.
    used: BTreeSet<String>,
    index: std::sync::Arc<crate::Index>,
    layout: HashMap<NodeId, Placement>,
    play_ids: bool,
    snippets: usize,
    /// Components some instance passes root styles to, so their snippets take `style`.
    styled: BTreeSet<String>,
}

/// One line of markup: indented on its own line, or inline where whitespace would show.
fn emit(out: &mut String, depth: usize, pretty: bool, s: &str) {
    if pretty {
        out.push_str(&"  ".repeat(depth));
        out.push_str(s);
        out.push('\n');
    } else {
        out.push_str(s);
    }
}

impl<'d> Writer<'d> {
    fn new(doc: &'d Document, styling: Styling) -> Self {
        let mut taken = BTreeSet::new();
        let mut names = HashMap::new();
        for c in doc.components.values() {
            let base = c
                .source()
                .map_or_else(|| pascal(&c.name), |s| pascal(&s.symbol));
            let mut n = base.clone();
            let mut i = 2;
            while !taken.insert(n.clone()) {
                n = format!("{base}{i}");
                i += 1;
            }
            names.insert(c.id.clone(), n);
        }
        Self {
            doc,
            styling,
            names,
            used: BTreeSet::new(),
            index: doc.index(),
            layout: HashMap::new(),
            play_ids: false,
            snippets: 0,
            styled: BTreeSet::new(),
        }
    }

    /// Whether children can go on their own lines without adding visible spaces.
    fn pretty_children(&self, e: &crate::ElementNode, kids: &[NodeId]) -> bool {
        if e.namespace == Namespace::Svg {
            return !matches!(e.tag.as_str(), "text" | "tspan" | "textPath");
        }
        let display = |styles: &Props| {
            styles
                .get("display")
                .map(String::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        if matches!(
            display(&e.styles).as_str(),
            "flex" | "inline-flex" | "grid" | "inline-grid"
        ) {
            return true;
        }
        kids.iter().all(|kid| match self.doc.nodes.get(kid) {
            Some(Node::Element(k)) => {
                let d = display(&k.styles);
                matches!(
                    d.as_str(),
                    "block" | "flex" | "grid" | "table" | "list-item" | "none"
                ) || (d.is_empty() && BLOCKS.contains(&k.tag.as_str()))
                    || matches!(
                        k.styles.get("position").map(String::as_str),
                        Some("absolute" | "fixed")
                    )
            }
            _ => false,
        })
    }

    /// `name="…"` pairs plus expressions, style and class.
    fn attrs(
        &self,
        e: &crate::ElementNode,
        extra: &[(String, String)],
        directives: &[(String, String)],
        style_param: bool,
    ) -> String {
        let mut parts: Vec<String> = Vec::new();
        let mut class = e.attributes.get("class").cloned().unwrap_or_default();
        if self.play_ids {
            parts.push(format!(
                "{}={}",
                crate::interactions::ID_ATTRIBUTE,
                attr_value(&e.id)
            ));
            if let Some(v) = e.attributes.get(crate::interactions::ATTRIBUTE) {
                parts.push(format!(
                    "{}={}",
                    crate::interactions::ATTRIBUTE,
                    attr_value(v)
                ));
            }
        }
        for (k, v) in &e.attributes {
            if k == "class"
                || k == crate::NAME_ATTRIBUTE
                || k == crate::PAGE_ATTRIBUTE
                || k.starts_with("data-sheet")
                || extra.iter().any(|(x, _)| *x == **k)
            {
                continue;
            }
            if k == crate::tailwind::MARK && self.styling == Styling::Tailwind {
                continue;
            }
            parts.push(format!("{k}={}", attr_value(v)));
        }
        for (k, expr) in extra {
            if k != "class" {
                parts.push(format!("{k}={{{expr}}}"));
            }
        }
        let mut inline = String::new();
        if !e.styles.is_empty() {
            match self.styling {
                Styling::Tailwind => {
                    let tw = crate::tailwind::classes(&e.styles);
                    class = [class, tw]
                        .into_iter()
                        .filter(|c| !c.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                }
                Styling::Inline => inline = declarations(&e.styles),
            }
        }
        match (inline.is_empty(), style_param) {
            (false, false) => parts.push(format!("style={}", attr_value(&inline))),
            // An instance's own root styles come last, so they win.
            (false, true) => {
                let quoted = attr_value(&format!("{inline};"));
                parts.push(format!(
                    "style={}{{style ?? ''}}\"",
                    &quoted[..quoted.len() - 1]
                ));
            }
            (true, true) => parts.push("style={style}".into()),
            (true, false) => {}
        }
        for (k, expr) in directives {
            parts.push(format!("style:{k}={{{expr}}}"));
        }
        if let Some((_, expr)) = extra.iter().find(|(k, _)| k == "class") {
            let value = if class.is_empty() {
                expr.clone()
            } else {
                format!(
                    "[{expr}, {}].filter(Boolean).join(\" \")",
                    js_string(&class)
                )
            };
            parts.insert(0, format!("class={{{value}}}"));
        } else if !class.is_empty() {
            parts.insert(0, format!("class={}", attr_value(&class)));
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!(" {}", parts.join(" "))
        }
    }

    fn hides_bound(&self, instance: &Instance) -> bool {
        instance.bindings.keys().any(|id| {
            self.doc.layer_state(id).hidden
                || (*id != instance.root_id
                    && self
                        .doc
                        .instance_rooted_at(id)
                        .is_some_and(|child| self.hides_bound(child)))
        })
    }

    fn nested_edits(&self, instance: &Instance) -> bool {
        !instance.props.is_empty()
            || !instance.overrides.is_empty()
            || self.doc.has_local_slots(instance)
            || instance.bindings.keys().any(|id| {
                *id != instance.root_id
                    && self
                        .doc
                        .instance_rooted_at(id)
                        .is_some_and(|child| self.nested_edits(child))
            })
    }

    /// What an instance adds to its root's styles: its root overrides and page placement.
    /// `None` when that takes more than added declarations (a removed property, an attribute).
    fn root_style(&self, inst: &Instance) -> Option<BTreeMap<String, String>> {
        let mut properties = match inst.overrides.get(&inst.root_id) {
            None => BTreeMap::new(),
            Some(Override::CustomProperties { properties }) => properties.clone(),
            Some(Override::Attributes {
                attributes,
                properties,
            }) if attributes.is_empty() => properties.clone(),
            Some(_) => return None,
        };
        if let Some(placement) = self.layout.get(&inst.root_id) {
            if matches!(placement, Placement::Viewport) {
                // Placement drops these; resetting them is the same as dropping them.
                let root = self.doc.element(&inst.root_id);
                for (key, reset) in [("translate", "none"), ("z-index", "auto")] {
                    if root.is_some_and(|e| e.styles.contains_key(key)) {
                        properties.insert(key.into(), Some(reset.into()));
                    }
                }
            }
            placement.apply_override(&mut properties);
        }
        properties
            .into_iter()
            .map(|(k, v)| v.map(|v| (k, v)))
            .collect()
    }

    /// Whether `inst` comes out as `{@render …}`: everything about it is props, slots and
    /// added root styles.
    fn renders(&self, inst: &Instance) -> bool {
        let Some(component) = self.doc.components.get(&inst.component_id) else {
            return false;
        };
        if self.play_ids {
            return false;
        }
        let resolved = self.doc.resolved_instance(inst).ok();
        let inst = resolved.as_deref().unwrap_or(inst);
        let Some(style) = self.root_style(inst) else {
            return false;
        };
        (style.is_empty() || !component.props.iter().any(|p| p.name == "style"))
            && inst.overrides.keys().all(|id| *id == inst.root_id)
            && !self.hides_bound(inst)
            && !inst.bindings.keys().any(|id| {
                *id != inst.root_id
                    && self
                        .doc
                        .instance_rooted_at(id)
                        .is_some_and(|child| self.nested_edits(child))
            })
    }

    fn snippet_name(&mut self) -> String {
        self.snippets += 1;
        format!("sheetSlot{}", self.snippets)
    }

    /// `{@render Name({ … })}`, its slot content defined just before as snippets.
    fn instance(&mut self, inst: &Instance, depth: usize, pretty: bool, out: &mut String) {
        let Some(component) = self.doc.components.get(&inst.component_id).cloned() else {
            return;
        };
        self.used.insert(component.id.clone());
        let name = self
            .names
            .get(&component.id)
            .cloned()
            .unwrap_or_else(|| "Component".into());
        let resolved = self.doc.resolved_instance(inst).ok();
        let inst = resolved.as_deref().unwrap_or(inst);
        let forward = self
            .doc
            .template_owner(&inst.root_id)
            .and_then(|owner| self.doc.components.get(&owner))
            .and_then(|c| c.program.as_ref()?.parts.get(&inst.root_id))
            .cloned();
        let mut args = Vec::new();
        for p in &component.props {
            if matches!(p.kind, PropKind::Slot { .. }) {
                continue;
            }
            if let Some(expr) = forward.as_ref().and_then(|part| part.forward.get(&p.name)) {
                args.push(format!("{}: {}", key(&p.name), expr.optional_jsx()));
            } else if let Some(v) = inst.props.get(&p.name) {
                args.push(format!("{}: {}", key(&p.name), value(v)));
            }
        }
        for p in &component.props {
            let PropKind::Slot { target } = &p.kind else {
                continue;
            };
            if !inst.populated && self.doc.template_owner(&inst.root_id).is_some() {
                continue;
            }
            let Some(live) = inst
                .bindings
                .iter()
                .find(|(_, t)| *t == target)
                .map(|(l, _)| l.clone())
            else {
                continue;
            };
            let kids = self.index.children(&live).to_vec();
            let mut body = String::new();
            let inner = pretty
                && self
                    .doc
                    .element(&live)
                    .is_none_or(|e| self.pretty_children(e, &kids));
            for kid in &kids {
                self.node(kid, depth + 1, inner, &mut body);
            }
            // An empty slot still replaces the component's fallback content.
            if body.is_empty() && self.index.children(target).is_empty() {
                continue;
            }
            let snippet = self.snippet_name();
            if inner && !body.is_empty() {
                emit(out, depth, pretty, &format!("{{#snippet {snippet}()}}"));
                out.push_str(&body);
                emit(out, depth, pretty, "{/snippet}");
            } else {
                emit(
                    out,
                    depth,
                    pretty,
                    &format!("{{#snippet {snippet}()}}{body}{{/snippet}}"),
                );
            }
            args.push(format!("{}: {snippet}", key(&p.name)));
        }
        if let Some(style) = self.root_style(inst).filter(|s| !s.is_empty()) {
            self.styled.insert(component.id.clone());
            args.push(format!("style: {}", js_string(&declarations(&style))));
        }
        let call = if args.is_empty() {
            format!("{{@render {name}()}}")
        } else {
            format!("{{@render {name}({{ {} }})}}", args.join(", "))
        };
        emit(out, depth, pretty, &call);
    }

    /// A live node (and its subtree) as markup.
    fn node(&mut self, id: &str, depth: usize, pretty: bool, out: &mut String) {
        if self.doc.layer_state(id).hidden {
            return;
        }
        if let Some(inst) = self.doc.instance_rooted_at(id).cloned()
            && self.renders(&inst)
        {
            self.instance(&inst, depth, pretty, out);
            return;
        }
        match self.doc.nodes.get(id) {
            Some(Node::Text(t)) => emit(out, depth, pretty, &text(&t.text)),
            Some(Node::Element(e)) => {
                let mut e = e.clone();
                if let Some(placement) = self.layout.get(id) {
                    placement.apply(&mut e.styles);
                }
                let a = self.attrs(&e, &[], &[], false);
                let kids = self.index.children(id).to_vec();
                if e.namespace == Namespace::Html && VOID.contains(&e.tag.as_str()) {
                    emit(out, depth, pretty, &format!("<{}{a} />", e.tag));
                    return;
                }
                let inner = pretty && self.pretty_children(&e, &kids);
                if kids.is_empty() || !inner {
                    let mut body = String::new();
                    for k in &kids {
                        self.node(k, 0, false, &mut body);
                    }
                    emit(
                        out,
                        depth,
                        pretty,
                        &format!("<{}{a}>{body}</{}>", e.tag, e.tag),
                    );
                    return;
                }
                emit(out, depth, pretty, &format!("<{}{a}>", e.tag));
                for k in &kids {
                    self.node(k, depth + 1, true, out);
                }
                emit(out, depth, pretty, &format!("</{}>", e.tag));
            }
            None => {}
        }
    }

    /// A template node of `c` with its props in place.
    fn template(&mut self, c: &Component, id: &str, depth: usize, pretty: bool, out: &mut String) {
        let is_root = c.template_root_ids.first().is_some_and(|r| r == id);
        if !is_root
            && let Some(inst) = self.doc.instance_rooted_at(id).cloned()
            && self.renders(&inst)
        {
            self.instance(&inst, depth, pretty, out);
            return;
        }
        let part = c.program.as_ref().and_then(|p| p.parts.get(id)).cloned();
        let hidden_by = c
            .props
            .iter()
            .find_map(|p| match &p.kind {
                PropKind::Boolean {
                    target: Some(t), ..
                } if t == id => Some(meru_canvas_jsx::prop_local(&p.name)),
                _ => None,
            })
            .or_else(|| part.as_ref()?.show.as_ref().map(meru_canvas_jsx::Expr::jsx));
        let mut body = String::new();
        let depth_in = if hidden_by.is_some() && pretty {
            depth + 1
        } else {
            depth
        };
        match self.doc.nodes.get(id).cloned() {
            Some(Node::Text(t)) => {
                let bound = c
                    .props
                    .iter()
                    .find_map(|p| match &p.kind {
                        PropKind::Text { target } if target == id => {
                            Some(meru_canvas_jsx::prop_local(&p.name))
                        }
                        _ => None,
                    })
                    .or_else(|| part.as_ref()?.text.as_ref().map(meru_canvas_jsx::Expr::jsx));
                let line = bound.map_or_else(|| text(&t.text), |v| format!("{{{v}}}"));
                emit(&mut body, depth_in, pretty, &line);
            }
            Some(Node::Element(e)) => {
                self.template_element(c, e, is_root, part.as_ref(), depth_in, pretty, &mut body)
            }
            None => return,
        }
        match hidden_by {
            Some(flag) => {
                emit(out, depth, pretty, &format!("{{#if {flag}}}"));
                out.push_str(&body);
                emit(out, depth, pretty, "{/if}");
            }
            None => out.push_str(&body),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn template_element(
        &mut self,
        c: &Component,
        mut e: crate::ElementNode,
        is_root: bool,
        part: Option<&crate::jsx::Part>,
        depth: usize,
        pretty: bool,
        out: &mut String,
    ) {
        let id = e.id.clone();
        let mut extra: Vec<(String, String)> = Vec::new();
        for p in &c.props {
            match &p.kind {
                PropKind::Variant { .. } | PropKind::Boolean { .. } if is_root => {
                    extra.push((
                        crate::components::data_attribute(&p.name),
                        meru_canvas_jsx::prop_local(&p.name),
                    ));
                }
                PropKind::Attribute { target, attribute } if *target == id => {
                    extra.push((attribute.clone(), meru_canvas_jsx::prop_local(&p.name)))
                }
                _ => {}
            }
        }
        let mut directives = Vec::new();
        if let Some(part) = part {
            extra.retain(|(name, _)| !part.attrs.contains_key(name));
            extra.extend(
                part.attrs
                    .iter()
                    .map(|(name, expr)| (name.clone(), expr.optional_jsx())),
            );
            directives.extend(
                part.styles
                    .iter()
                    .map(|(k, v)| (k.clone(), v.optional_jsx())),
            );
            // Directives win over the style attribute; drop the static value they replace.
            e.styles
                .retain(|k, _| !part.styles.contains_key(k.as_str()));
        }
        let a = self.attrs(
            &e,
            &extra,
            &directives,
            is_root && self.styled.contains(&c.id),
        );
        let slot = c.props.iter().find_map(|p| match &p.kind {
            PropKind::Slot { target } if *target == id => {
                Some(meru_canvas_jsx::prop_local(&p.name))
            }
            _ => None,
        });
        let kids = self.index.children(&id).to_vec();
        if e.namespace == Namespace::Html && VOID.contains(&e.tag.as_str()) && slot.is_none() {
            emit(out, depth, pretty, &format!("<{}{a} />", e.tag));
            return;
        }
        let inner = pretty && (slot.is_some() || self.pretty_children(&e, &kids));
        let mut body = String::new();
        let child_depth = if inner { depth + 1 } else { 0 };
        match slot {
            Some(name) if kids.is_empty() => emit(
                &mut body,
                child_depth,
                inner,
                &format!("{{@render {name}?.()}}"),
            ),
            Some(name) => {
                let fallback_pretty = inner && self.pretty_children(&e, &kids);
                let mut fallback = String::new();
                for k in &kids {
                    self.template(c, k, child_depth + 1, fallback_pretty, &mut fallback);
                }
                emit(&mut body, child_depth, inner, &format!("{{#if {name}}}"));
                emit(
                    &mut body,
                    child_depth + 1,
                    inner,
                    &format!("{{@render {name}()}}"),
                );
                emit(&mut body, child_depth, inner, "{:else}");
                if inner && !fallback_pretty {
                    emit(&mut body, child_depth + 1, true, &fallback);
                } else {
                    body.push_str(&fallback);
                }
                emit(&mut body, child_depth, inner, "{/if}");
            }
            None => {
                for k in &kids {
                    self.template(c, k, child_depth, inner, &mut body);
                }
            }
        }
        if inner {
            emit(out, depth, pretty, &format!("<{}{a}>", e.tag));
            out.push_str(&body);
            emit(out, depth, pretty, &format!("</{}>", e.tag));
        } else {
            emit(
                out,
                depth,
                pretty,
                &format!("<{}{a}>{body}</{}>", e.tag, e.tag),
            );
        }
    }

    /// `{#snippet Name({ … } = {})}…{/snippet}` for component `id`.
    fn definition(&mut self, id: &str) -> String {
        let Some(c) = self.doc.components.get(id).cloned() else {
            return String::new();
        };
        let name = self
            .names
            .get(id)
            .cloned()
            .unwrap_or_else(|| "Component".into());
        // Slot snippets are scoped to this body; number them from one in each.
        self.snippets = 0;
        let mut params = Vec::new();
        for p in &c.props {
            let default = match &p.kind {
                PropKind::Text { target } => match self.doc.nodes.get(target) {
                    Some(Node::Text(t)) => Some(js_string(&t.text)),
                    _ => None,
                },
                PropKind::Attribute { target, attribute } => self
                    .doc
                    .element(target)
                    .and_then(|e| e.attributes.get(attribute.as_str()))
                    .map(|s| js_string(s)),
                PropKind::String { default } => Some(js_string(default)),
                PropKind::Number { default, .. } => Some(default.to_string()),
                PropKind::Variant { default, .. } => Some(js_string(default)),
                PropKind::Boolean { default, .. } => Some(default.to_string()),
                PropKind::Slot { .. } => None,
            };
            let local = meru_canvas_jsx::prop_local(&p.name);
            let binding = if local == p.name {
                local
            } else {
                format!("{}: {local}", js_string(&p.name))
            };
            params.push(
                match default.filter(|_| {
                    !c.program
                        .as_ref()
                        .is_some_and(|program| program.optional.contains(&p.name))
                }) {
                    Some(d) => format!("{binding} = {d}"),
                    None => binding,
                },
            );
        }
        if self.styled.contains(id) {
            params.push("style".into());
        }
        let mut body = String::new();
        if let Some(root) = c.template_root_ids.first().cloned() {
            self.template(&c, &root, 1, true, &mut body);
        }
        let desc = c
            .description
            .as_ref()
            .map(|d| format!("<!-- {} -->\n", comment(d)))
            .unwrap_or_default();
        let params = if params.is_empty() {
            String::new()
        } else {
            format!("{{ {} }} = {{}}", params.join(", "))
        };
        format!("{desc}{{#snippet {name}({params})}}\n{body}{{/snippet}}\n")
    }
}

/// A JS string literal safe inside `<script>`.
fn script_string(s: &str) -> String {
    js_string(s).replace("</", "<\\/")
}

impl Document {
    /// The design, or the subtree at `root`, as a Svelte 5 component.
    pub fn to_svelte(&self, root: Option<&str>, styling: Styling) -> Result<String, String> {
        if root.is_some_and(|id| self.hidden_by(id).is_some()) {
            return Err("The selection is hidden. Show it in Layers before exporting.".into());
        }
        let mut roots: Vec<NodeId> = match root {
            Some(r) if self.nodes.contains_key(r) => vec![r.to_owned()],
            Some(r) => {
                return Err(format!(
                    "`{r}` is not in this design. Omit rootId to export Page 1, or pass a frame id. Nothing was exported."
                ));
            }
            None => self.visible_roots(&None),
        };
        roots.retain(|id| !self.layer_state(id).hidden);
        let mut w = Writer::new(self, styling);
        let index = self.index();
        let plays = roots.iter().any(|root| {
            std::iter::once(root.clone())
                .chain(self.descendants(&index, root))
                .any(|id| !self.interactions(&id).is_empty())
        });
        w.layout = self.web_layout(&roots);
        w.play_ids = plays;
        let wrap = plays || roots.len() != 1;
        let mut page = String::new();
        for r in &roots {
            w.node(r, usize::from(wrap), true, &mut page);
        }
        let mut defined = BTreeSet::new();
        let mut defs = Vec::new();
        let styled = w.styled.len();
        while let Some(next) = w.used.iter().find(|c| !defined.contains(*c)).cloned() {
            defined.insert(next.clone());
            defs.push(w.definition(&next));
        }
        // A definition written later passed `style` to one written earlier.
        if w.styled.len() != styled {
            defs = defined.iter().map(|id| w.definition(id)).collect();
        }
        let mut css = self.browser_css(styling == Styling::Tailwind);
        if !w.layout.is_empty() {
            css.insert_str(0, ":where(body){margin:0}");
        }
        // The stylesheet is raw text in HTML: keep an authored closing tag inside it.
        let mut safe = String::with_capacity(css.len());
        let mut last = 0;
        for (at, _) in css.to_ascii_lowercase().match_indices("</style") {
            safe.push_str(&css[last..at]);
            safe.push_str("\\3c ");
            last = at + 1;
        }
        safe.push_str(&css[last..]);
        let has_css = !css.trim().is_empty();

        let mut out = format!("<!-- {} — exported from Meru Canvas. -->\n", comment(&self.name));
        if has_css || plays {
            out.push_str("<script>\n");
            if plays {
                out.push_str("  import { onMount } from \"svelte\";\n\n");
            }
            if has_css {
                out.push_str(&format!("  const css = {};\n", script_string(&safe)));
            }
            if plays {
                out.push('\n');
                for line in crate::interactions::RUNTIME.lines() {
                    out.push_str(if line.is_empty() { "" } else { "  " });
                    out.push_str(line);
                    out.push('\n');
                }
                out.push_str("\n  let prototype = $state();\n");
                out.push_str("  onMount(() => mountSheetPrototype(selector => prototype.querySelectorAll(selector), prototype));\n");
            }
            out.push_str("</script>\n\n");
        }
        if has_css {
            out.push_str(
                "<svelte:head>\n  {@html \"<style>\" + css + \"</style>\"}\n</svelte:head>\n\n",
            );
        }
        for d in defs {
            out.push_str(&d);
            out.push('\n');
        }
        if wrap {
            let props = if plays && roots.len() == 1 {
                "style=\"display:contents\" bind:this={prototype}"
            } else if plays {
                "style=\"position:relative\" bind:this={prototype}"
            } else {
                "style=\"position:relative\""
            };
            out.push_str(&format!("<div {CANVAS_ATTRIBUTE} {props}>\n{page}</div>\n"));
        } else {
            out.push_str(&page);
        }
        Ok(out)
    }
}
